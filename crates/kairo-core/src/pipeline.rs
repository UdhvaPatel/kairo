//! Indexing pipeline: discover → change check → sandboxed parse (worker pool) → chunk →
//! secret scan → store + keyword index (the instant lane). [`App::embed_pending`] is the deep
//! lane: it embeds chunks that have no vector yet. Deleted files are removed everywhere
//! (lineage cascade in the store, delete + purge in the index, delete + compaction of vectors).

use crate::app::{App, clean_path, short_id};
use kairo_chunk::{ChunkerConfig, chunk};
use kairo_ingest::Decision;
use kairo_ingest::filters::Filters;
use kairo_ingest::placeholder::{OpenError, open_for_read};
use kairo_ingest::walk::{FileEntry, walk};
use kairo_parse::broker::{Broker, BrokerConfig, ParseError};
use kairo_parse::{Kind, ParsedDoc};
use kairo_secrets::{Sensitivity, mask};
use kairo_store::{NewChunk, NewDocument};
use std::collections::VecDeque;
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

const WORKSPACE: &str = "default";
const COMMIT_EVERY: usize = 200;
/// Chunks per embedding round and per vector commit.
const EMBED_ROUND: usize = 64;
const EMBED_COMMIT_EVERY: usize = 512;

#[derive(Debug, Default)]
pub struct EmbedReport {
    pub embedded: usize,
    pub secs: f64,
}

/// Progress of an indexing run, reported to the desktop app (and printed by the CLI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// Discovery finished: files found, and how many of them need (re)parsing.
    Discovered { files: usize, to_parse: usize },
    /// Files parsed so far (successfully or not) out of `total`.
    Parsed { done: usize, total: usize },
    /// Chunks embedded so far (deep lane) out of `total`.
    Embedded { done: usize, total: usize },
}

#[derive(Debug, Default)]
pub struct IndexReport {
    pub files_seen: usize,
    pub parsed: usize,
    pub unchanged: usize,
    pub name_only: usize,
    pub rejected: Vec<(String, String)>,
    /// Files skipped entirely, by reason (system files, build folders, cloud placeholders, …).
    pub skipped: BTreeMap<String, usize>,
    /// Files searchable by name only, by reason (too large, unsupported type, …).
    pub name_only_reasons: BTreeMap<String, usize>,
    pub deleted: usize,
    pub chunks_written: usize,
    pub secret_chunks: usize,
    pub worker_spawns: u32,
    pub secs: f64,
    /// Files over this period's allowance: searchable by name, read in a later period.
    pub waiting: usize,
    /// Kept for report compatibility; language search is available on every plan.
    pub language_locked: usize,
    /// Files whose content Kairo read for the first time (not re-reads of changed files).
    pub new_files: usize,
    /// Tokens this run charged to the monthly limit.
    pub tokens_read: u64,
    /// Changed files whose update waits for the next period (the read version stays).
    pub changed_waiting: usize,
    /// Files larger than the plan's whole monthly limit (searchable by name).
    pub too_big: usize,
}

struct Job {
    doc_id: String,
    path: PathBuf,
    rel: String,
    kind: Kind,
    size: u64,
    mtime_ms: i64,
    prev_hash: Option<Vec<u8>>,
    /// Already recorded as waiting with these size and date (no need to rewrite it).
    was_waiting: bool,
    /// A file that failed before and hasn't changed: tried last.
    retry_error: bool,
    /// Not indexed before this run (a new file, or one that waited, failed or was locked).
    fresh: bool,
    /// A removed file added back: free if its content is what was charged (`slot.hash`).
    readd: bool,
    /// Indexed before this run (a changed file).
    indexed: bool,
    /// A changed file that counts as new if it is now a different document (charged in an
    /// earlier period, or searched).
    recheck: bool,
    /// How the file was charged before, if it was.
    slot: Option<crate::allowance::Slot>,
    /// Tokens Kairo holds for it now (a changed file indexed before plans existed).
    old_tokens: u64,
    /// Cost for ordering: exact when `measured` (the file waited before), else estimated.
    est: u64,
    measured: bool,
}

enum Outcome {
    Parsed(ParsedDoc, Vec<u8>),
    SameContent,
    Failed(String),
    /// The monthly limit was reached while it waited: not parsed (new content waits).
    Deferred,
}

/// What reading a file does to the monthly limit.
enum Charge {
    None,
    Restore,
    New,
    Adjust { row: u64, size: u64 },
    Grow { delta: u64, peak: u64 },
}

fn worker_exe() -> Result<PathBuf, String> {
    let name = if cfg!(windows) {
        "kairo-parse-worker.exe"
    } else {
        "kairo-parse-worker"
    };
    if let Some(p) = std::env::var_os("KAIRO_PARSE_WORKER").map(PathBuf::from) {
        return if p.is_file() {
            Ok(p)
        } else {
            Err(format!("KAIRO_PARSE_WORKER not found: {}", p.display()))
        };
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // Next to kairo-core in production; cargo test binaries live a few levels deeper
    // (target/<profile>/deps or target/<profile>/build/<pkg>/<hash>/out), so walk up.
    exe.ancestors()
        .skip(1)
        .take(6)
        .map(|dir| dir.join(name))
        .find(|c| c.is_file())
        .ok_or_else(|| {
            format!(
                "parse worker {name} not found near {} (build with: cargo build --workspace)",
                exe.display()
            )
        })
}

fn read_and_parse(broker: &mut Broker, job: &Job, max: u64, closed: &AtomicBool) -> Outcome {
    let f = match open_for_read(&job.path) {
        Ok(f) => f,
        Err(OpenError::CloudPlaceholder) => {
            return Outcome::Failed("online-only cloud file".into());
        }
        Err(OpenError::Io(e)) => return Outcome::Failed(e.to_string()),
    };
    let mut bytes = Vec::new();
    if let Err(e) = f.take(max + 1).read_to_end(&mut bytes) {
        return Outcome::Failed(e.to_string());
    }
    if bytes.len() as u64 > max {
        return Outcome::Failed("larger than size limit".into());
    }
    let hash = blake3::hash(&bytes).as_bytes().to_vec();
    if job.prev_hash.as_deref() == Some(hash.as_slice()) {
        return Outcome::SameContent;
    }
    // At the limit, only content that is already paid for is read (a file added back unchanged).
    let paid = job.readd
        && job
            .slot
            .as_ref()
            .and_then(|s| s.hash.as_deref())
            .is_some_and(|h| h == hash.as_slice());
    if closed.load(Ordering::SeqCst) && !paid {
        return Outcome::Deferred;
    }
    match broker.parse_bytes(job.kind as u8, &bytes) {
        Ok(doc) => Outcome::Parsed(doc, hash),
        Err(ParseError::Rejected(why)) => Outcome::Failed(why),
        Err(e) => Outcome::Failed(e.to_string()),
    }
}

fn sensitivity_label(s: Sensitivity) -> &'static str {
    match s {
        Sensitivity::Secret => "secret",
        Sensitivity::Personal => "personal",
        Sensitivity::Normal => "normal",
    }
}

/// A searchable "file name" chunk so every document is findable by name (instant lane).
fn name_chunk(doc_id: &str, title: &str, rel: &str) -> NewChunk {
    let words = rel.replace(['\\', '/', '_', '-', '.'], " ");
    NewChunk {
        id: format!("{doc_id}:name"),
        ord: u32::MAX,
        text: words,
        context_header: format!("[{title}]"),
        page: None,
        section: Some("(file name)".into()),
        token_count: 0,
        sensitivity: "normal".into(),
    }
}

/// Order files to read against the limit: below 90 %, changed and added-back files first
/// (keeping what is indexed fresh), then the newest; from 90 %, the smallest first. Files that
/// failed before always go last.
fn job_key(j: &Job, mode: crate::allowance::Mode) -> (bool, u64, std::cmp::Reverse<i64>, String) {
    let first = match mode {
        crate::allowance::Mode::Newest => u64::from(!(j.indexed || j.readd)),
        _ => j.est,
    };
    (
        j.retry_error,
        first,
        std::cmp::Reverse(j.mtime_ms),
        j.rel.clone(),
    )
}

fn sort_jobs(jobs: &mut [Job], mode: crate::allowance::Mode) {
    jobs.sort_by_cached_key(|j| job_key(j, mode));
}

fn sort_deque(q: &mut VecDeque<Job>, mode: crate::allowance::Mode) {
    q.make_contiguous().sort_by_cached_key(|j| job_key(j, mode));
}

/// What reading `job` (now `tokens` long) costs against the period starting `start`, and how
/// to record it (allowance.rs rules).
fn cost_of(
    job: &Job,
    start: &str,
    tokens: u64,
    has_text: bool,
    replaced: bool,
    hash: &[u8],
) -> (u64, Charge) {
    if !has_text {
        return (0, Charge::None);
    }
    let slot = job.slot.as_ref();
    if job.readd && slot.and_then(|s| s.hash.as_deref()) == Some(hash) {
        return (0, Charge::Restore); // the same file added back: already counted
    }
    if job.fresh || job.readd || replaced || !job.indexed {
        return (tokens, Charge::New);
    }
    match slot {
        // Charged this period and never searched: re-measured (what earlier periods paid
        // for stays paid).
        Some(sl) if sl.period.as_str() >= start && !sl.used => {
            let base = sl.doc_tokens.saturating_sub(sl.tokens);
            let row = tokens.saturating_sub(base);
            (
                row.saturating_sub(sl.tokens),
                Charge::Adjust {
                    row,
                    size: base.max(tokens),
                },
            )
        }
        // Searched, or charged in an earlier period: only growth beyond its largest size.
        Some(sl) => {
            let delta = tokens.saturating_sub(sl.doc_tokens);
            (
                delta,
                Charge::Grow {
                    delta,
                    peak: sl.doc_tokens.max(tokens),
                },
            )
        }
        // Indexed before plans existed: growth beyond what Kairo held.
        None => {
            let delta = tokens.saturating_sub(job.old_tokens);
            (
                delta,
                Charge::Grow {
                    delta,
                    peak: job.old_tokens.max(tokens),
                },
            )
        }
    }
}

impl App {
    /// A file that doesn't fit this period: a new one stays searchable by name, a changed one
    /// keeps the version Kairo read (with a note), one that failed before keeps its error.
    fn defer(
        &mut self,
        job: &Job,
        measured: Option<u64>,
        source_id: &str,
        rep: &mut IndexReport,
    ) -> Result<(), String> {
        if let Some(t) = measured {
            self.set_measure(&job.doc_id, job.size, job.mtime_ms, t)?;
        }
        if job.indexed {
            rep.changed_waiting += 1;
            return self.set_reason(&job.doc_id, crate::allowance::CHANGED_REASON);
        }
        if job.retry_error {
            return Ok(());
        }
        rep.waiting += 1;
        if job.was_waiting {
            return Ok(());
        }
        let title = job
            .path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let doc = NewDocument {
            id: job.doc_id.clone(),
            source_id: source_id.to_string(),
            path: job.path.to_string_lossy().to_string(),
            title: title.clone(),
            mime: None,
            size: job.size,
            mtime_ms: job.mtime_ms,
            content_hash: None,
            status: "name_only".into(),
            skip_reason: Some(crate::allowance::WAITING_REASON.into()),
        };
        self.write_doc(&doc, &[name_chunk(&job.doc_id, &title, &job.rel)])
    }

    /// Note on a document without touching its content (the read version stays searchable).
    fn set_reason(&self, doc_id: &str, reason: &str) -> Result<(), String> {
        self.store
            .conn()
            .execute(
                "UPDATE documents SET skip_reason = ?2 WHERE id = ?1",
                [doc_id, reason],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn apply_charge(
        &self,
        doc_id: &str,
        start: &str,
        hash: &[u8],
        tokens: u64,
        charge: Charge,
    ) -> Result<(), String> {
        match charge {
            Charge::None => Ok(()),
            Charge::Restore => self.restore_slot(doc_id),
            Charge::New => self.charge_new(doc_id, start, hash, tokens),
            Charge::Adjust { row, size } => self.adjust(doc_id, row, size, hash),
            Charge::Grow { delta, peak } => self.grow(doc_id, start, delta, peak, hash),
        }
    }
}

/// The id Kairo gives a folder (from its canonical path), as used by the store and the UI.
pub fn source_id_for(canonical_root: &Path) -> String {
    short_id("src", &canonical_root.to_string_lossy().to_lowercase())
}

impl App {
    fn write_doc(&mut self, doc: &NewDocument, chunks: &[NewChunk]) -> Result<(), String> {
        self.store
            .replace_document(doc, chunks)
            .map_err(|e| e.to_string())?;
        self.index
            .delete_document(&doc.id)
            .map_err(|e| e.to_string())?;
        // Old vectors go now; new chunks are embedded by the deep lane.
        self.vectors.delete_document(&doc.id);
        for c in chunks {
            let text = format!("{}\n{}", c.context_header, c.text);
            self.index
                .add_chunk(&c.id, &doc.id, &text)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn index_folder(&mut self, root: &Path, workers: usize) -> Result<IndexReport, String> {
        self.index_folder_with(root, workers, &mut |p| {
            if let Progress::Parsed { done, total } = p {
                if done % COMMIT_EVERY == 0 {
                    eprintln!("  … {done}/{total} parsed");
                }
            }
        })
    }

    /// [`App::index_folder`] with a progress callback (the desktop app shows a progress bar).
    pub fn index_folder_with(
        &mut self,
        root: &Path,
        workers: usize,
        on_progress: &mut dyn FnMut(Progress),
    ) -> Result<IndexReport, String> {
        let t0 = Instant::now();
        let root = clean_path(root)?;
        let root_s = root.to_string_lossy().to_string();
        let source_id = source_id_for(&root);
        self.store
            .ensure_source(WORKSPACE, &source_id, &root_s)
            .map_err(|e| e.to_string())?;

        let filters = Filters::builtin().map_err(|e| e.to_string())?;
        let max_file = filters.max_file_size;
        let walked = walk(&root, &filters, kairo_ingest::walk::default_threads());
        let mut existing: HashMap<String, String> = self
            .store
            .documents_for_source(&source_id)
            .map_err(|e| e.to_string())?
            .into_iter()
            .collect();
        let mut rep = IndexReport {
            files_seen: walked.files.len(),
            skipped: walked
                .skipped
                .iter()
                .map(|(r, n)| (r.describe().to_string(), *n))
                .collect(),
            ..Default::default()
        };
        // OCR stays opt-in. Only pass its path into the parser sandbox after every managed
        // asset has passed the same pinned-hash checks used for Kairo's other local models.
        let ocr_model_dir = kairo_embed::find_model_dir("kairo-screen-text")
            .ok()
            .filter(|dir| {
                ["det.onnx", "rec.onnx", "ppocrv6_dict.txt"]
                    .iter()
                    .all(|rel| {
                        kairo_embed::verify_model_file("kairo-screen-text", dir, rel).is_ok()
                    })
            });
        let mut jobs: Vec<Job> = Vec::new();
        let mut since_commit = 0usize;
        // Language coverage is universal. The old reason strings below exist only to migrate
        // files that an earlier version left partially or fully unread.
        let period = self.period_now();

        for FileEntry {
            path,
            size,
            mtime_ms,
            decision,
            ..
        } in walked.files
        {
            let rel = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let doc_id = short_id("doc", &format!("{source_id}/{}", rel.to_lowercase()));
            existing.remove(&doc_id);
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let state = self
                .store
                .document_state(&doc_id)
                .map_err(|e| e.to_string())?;
            // Files left partly read by the retired language plan gate must be re-read once.
            let reread_lang = state.as_ref().is_some_and(|s| {
                s.status == "indexed"
                    && s.skip_reason.as_deref() == Some(crate::allowance::LANG_PARTIAL)
            });
            let unchanged_meta = !reread_lang
                && state
                    .as_ref()
                    .is_some_and(|s| s.size == size && s.mtime_ms == mtime_ms);
            let has_reason = |r: &str| {
                state
                    .as_ref()
                    .is_some_and(|s| s.status == "name_only" && s.skip_reason.as_deref() == Some(r))
            };
            let kind = path
                .extension()
                .and_then(|e| e.to_str())
                .and_then(Kind::from_extension);

            let name_only_reason = match (decision, kind) {
                (Decision::NameOnly(r), _) => Some(r.describe().to_string()),
                (Decision::Index, None) => Some("unsupported file type (name only)".to_string()),
                (Decision::Index, Some(Kind::Image | Kind::Video)) if ocr_model_dir.is_none() => {
                    Some("screenshots and videos need the local text recognition engine from Settings → Engines".to_string())
                }
                (Decision::Index, Some(_)) => None,
                (Decision::Skip(_), _) => continue,
            };
            if let Some(reason) = name_only_reason {
                rep.name_only += 1;
                *rep.name_only_reasons.entry(reason.clone()).or_default() += 1;
                if unchanged_meta && state.as_ref().is_some_and(|s| s.status == "name_only") {
                    continue;
                }
                let doc = NewDocument {
                    id: doc_id.clone(),
                    source_id: source_id.clone(),
                    path: path.to_string_lossy().to_string(),
                    title: title.clone(),
                    mime: None,
                    size,
                    mtime_ms,
                    content_hash: None,
                    status: "name_only".into(),
                    skip_reason: Some(reason),
                };
                self.write_doc(&doc, &[name_chunk(&doc_id, &title, &rel)])?;
                since_commit += 1;
                continue;
            }
            if unchanged_meta && state.as_ref().is_some_and(|s| s.status == "indexed") {
                rep.unchanged += 1;
                continue;
            }
            let Some(kind) = kind else { continue };
            let slot = match &period {
                Some(_) => self.slot(&doc_id)?,
                None => None,
            };
            let indexed = state.as_ref().is_some_and(|s| s.status == "indexed");
            let waiting = has_reason(crate::allowance::WAITING_REASON);
            let readd = period.is_some()
                && !indexed
                && !waiting
                && slot.as_ref().is_some_and(|sl| sl.removed);
            let recheck = indexed
                && !reread_lang
                && period.as_ref().is_some_and(|(start, _, _)| {
                    slot.as_ref().is_none_or(|sl| sl.period < *start || sl.used)
                });
            let old_tokens = if indexed && period.is_some() {
                self.held_tokens(&doc_id)?
            } else {
                0
            };
            // Cost for ordering: measured exactly if the file waited before, else estimated.
            let base = slot
                .as_ref()
                .map_or(old_tokens, |sl| sl.doc_tokens.max(old_tokens));
            let measured = self.measured(&doc_id, size, mtime_ms);
            let full = measured.unwrap_or_else(|| crate::allowance::estimate(kind, size));
            let est = if indexed {
                full.saturating_sub(base)
            } else {
                full
            };
            // Known to be larger than the whole limit: not read again until the limit changes.
            if let (Some(m), Some((_, _, limit))) = (measured, &period) {
                let cost = if indexed { m.saturating_sub(base) } else { m };
                if cost > *limit {
                    rep.too_big += 1;
                    continue;
                }
            }
            let retry_error = unchanged_meta && state.as_ref().is_some_and(|s| s.status == "error");
            jobs.push(Job {
                doc_id,
                path,
                rel,
                kind,
                size,
                mtime_ms,
                prev_hash: if reread_lang {
                    None
                } else {
                    state.and_then(|s| s.hash)
                },
                was_waiting: unchanged_meta && waiting,
                retry_error,
                fresh: !indexed && !readd,
                readd,
                indexed,
                recheck,
                slot,
                old_tokens,
                est,
                measured: measured.is_some(),
            });
        }

        // Files that disappeared since the last run (first: an unused one gives its tokens back).
        for (doc_id, _path) in std::mem::take(&mut existing) {
            self.forget_document(&doc_id)?;
            rep.deleted += 1;
        }

        // The monthly limit for this run. At the limit, new files wait without being read;
        // changed and added-back files are still hashed (unchanged content is free).
        let mut budget = match &period {
            Some((start, _, limit)) => Some(crate::allowance::Budget::new(
                *limit,
                self.period_tokens(start)?,
            )),
            None => None,
        };
        let is_closed = |b: &Option<crate::allowance::Budget>| {
            b.as_ref()
                .is_some_and(|b| b.mode == crate::allowance::Mode::Closed)
        };
        if is_closed(&budget) {
            let (keep, wait): (Vec<Job>, Vec<Job>) =
                jobs.into_iter().partition(|j| j.indexed || j.readd);
            jobs = keep;
            for j in wait {
                self.defer(&j, None, &source_id, &mut rep)?;
                since_commit += 1;
            }
        }
        // Files measured before that can't fit even with the 110 % cap aren't parsed again.
        if let Some(b) = &budget
            && b.mode != crate::allowance::Mode::Closed
        {
            let room = b.room_max();
            let (keep, wait): (Vec<Job>, Vec<Job>) =
                jobs.into_iter().partition(|j| !j.measured || j.est <= room);
            jobs = keep;
            for j in wait {
                self.defer(&j, None, &source_id, &mut rep)?;
                since_commit += 1;
            }
        }
        if let Some(b) = &budget {
            sort_jobs(&mut jobs, b.mode);
        }

        // Parse in a pool of sandboxed workers; this thread is the single writer and decides,
        // with each file's real token count, whether it is read.
        let worker = worker_exe()?;
        // No sandboxed workers at all when nothing needs parsing.
        let n_workers = if jobs.is_empty() {
            0
        } else {
            workers.clamp(1, 8).min(jobs.len())
        };
        let worker_ocr_model_dir = jobs
            .iter()
            .any(|job| matches!(job.kind, Kind::Image | Kind::Video))
            .then(|| ocr_model_dir.clone())
            .flatten();
        let total = jobs.len();
        let queue: Arc<Mutex<VecDeque<Job>>> = Arc::new(Mutex::new(jobs.into()));
        let closed = Arc::new(AtomicBool::new(is_closed(&budget)));
        let (out_tx, out_rx) = mpsc::channel::<(Job, Outcome)>();
        let mut handles = Vec::new();
        for _ in 0..n_workers {
            let (q, tx, exe, cl, ocr_model_dir) = (
                queue.clone(),
                out_tx.clone(),
                worker.clone(),
                closed.clone(),
                worker_ocr_model_dir.clone(),
            );
            handles.push(std::thread::spawn(move || -> Result<u32, String> {
                let cfg = BrokerConfig::new(exe).with_ocr_model_dir(ocr_model_dir);
                let mut broker = Broker::new(cfg).map_err(|e| format!("sandbox: {e}"))?;
                loop {
                    let next = q
                        .lock()
                        .map_err(|_| "queue poisoned".to_string())?
                        .pop_front();
                    let Some(job) = next else { break };
                    let outcome = read_and_parse(&mut broker, &job, max_file, &cl);
                    if tx.send((job, outcome)).is_err() {
                        break;
                    }
                }
                Ok(broker.spawns)
            }));
        }
        drop(out_tx);
        on_progress(Progress::Discovered {
            files: rep.files_seen,
            to_parse: total,
        });

        let cfg = ChunkerConfig::default();
        for (i, (job, outcome)) in out_rx.into_iter().enumerate() {
            on_progress(Progress::Parsed { done: i + 1, total });
            let title = job
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let mut doc = NewDocument {
                id: job.doc_id.clone(),
                source_id: source_id.clone(),
                path: job.path.to_string_lossy().to_string(),
                title: title.clone(),
                mime: None,
                size: job.size,
                mtime_ms: job.mtime_ms,
                content_hash: None,
                status: "indexed".into(),
                skip_reason: None,
            };
            match outcome {
                Outcome::SameContent => {
                    // Content identical; only metadata changed (a waiting update is cleared).
                    self.store
                        .conn()
                        .execute(
                            "UPDATE documents SET size = ?1, mtime_ms = ?2,
                                skip_reason = CASE WHEN skip_reason IN (?4, ?5) THEN NULL ELSE skip_reason END
                             WHERE id = ?3",
                            kairo_store::rusqlite::params![
                                job.size as i64,
                                job.mtime_ms,
                                &job.doc_id,
                                crate::allowance::CHANGED_REASON,
                                crate::allowance::TOO_BIG_REASON
                            ],
                        )
                        .map_err(|e| e.to_string())?;
                    rep.unchanged += 1;
                    continue;
                }
                Outcome::Deferred => {
                    self.defer(&job, None, &source_id, &mut rep)?;
                }
                Outcome::Failed(why) => {
                    doc.status = "error".into();
                    doc.skip_reason = Some(why.clone());
                    rep.rejected.push((job.rel.clone(), why));
                    self.write_doc(&doc, &[name_chunk(&job.doc_id, &title, &job.rel)])?;
                }
                Outcome::Parsed(parsed, hash) => {
                    doc.content_hash = Some(hash);
                    let mut chunks: Vec<NewChunk> = chunk(&parsed, &title, &cfg)
                        .into_iter()
                        .map(|c| {
                            let sens = self.scanner.max_sensitivity(&c.text);
                            if sens == Sensitivity::Secret {
                                rep.secret_chunks += 1;
                            }
                            NewChunk {
                                id: format!("{}:{}", job.doc_id, c.ord),
                                ord: c.ord,
                                token_count: c.token_estimate,
                                text: c.text,
                                context_header: c.context_header,
                                page: c.page,
                                section: c.section,
                                sensitivity: sensitivity_label(sens).into(),
                            }
                        })
                        .collect();
                    {
                        let has_text = !chunks.is_empty();
                        let tokens: u64 = chunks.iter().map(|c| u64::from(c.token_count)).sum();
                        let hash = doc.content_hash.clone().unwrap_or_default();
                        // A changed file whose text is now a different document counts as new.
                        let replaced = has_text
                            && job.recheck
                            && crate::allowance::is_new_content(
                                &self.document_text(&job.doc_id)?,
                                &chunks
                                    .iter()
                                    .map(|c| c.text.as_str())
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            );
                        let (cost, charge) = match &period {
                            None => (0, Charge::None),
                            Some((start, _, _)) => {
                                cost_of(&job, start, tokens, has_text, replaced, &hash)
                            }
                        };
                        let verdict = match budget.as_mut() {
                            None => crate::allowance::Verdict::Read,
                            Some(b) => {
                                let before_mode = b.mode;
                                let v = b.decide(cost);
                                // A miss in smallest-first order: if nothing still queued could
                                // fit what's left, stop workers from starting new files. Files
                                // already being read are still decided on their real cost (the
                                // budget stays open; results arrive out of order).
                                if v == crate::allowance::Verdict::Wait
                                    && b.mode == crate::allowance::Mode::Smallest
                                {
                                    let room = b.room();
                                    let fits =
                                        queue.lock().is_ok_and(|q| q.iter().any(|j| j.est <= room));
                                    if !fits {
                                        closed.store(true, Ordering::SeqCst);
                                    }
                                }
                                if b.mode != before_mode {
                                    if b.mode == crate::allowance::Mode::Closed {
                                        closed.store(true, Ordering::SeqCst);
                                    } else if let Ok(mut q) = queue.lock() {
                                        sort_deque(&mut q, b.mode);
                                    }
                                }
                                v
                            }
                        };
                        match verdict {
                            crate::allowance::Verdict::Wait => {
                                self.defer(&job, Some(tokens), &source_id, &mut rep)?;
                            }
                            crate::allowance::Verdict::TooBig => {
                                self.set_measure(&job.doc_id, job.size, job.mtime_ms, tokens)?;
                                rep.too_big += 1;
                                if job.indexed {
                                    self.set_reason(&job.doc_id, crate::allowance::TOO_BIG_REASON)?;
                                } else {
                                    let mut d = doc.clone();
                                    d.content_hash = None;
                                    d.status = "name_only".into();
                                    d.skip_reason = Some(crate::allowance::TOO_BIG_REASON.into());
                                    self.write_doc(
                                        &d,
                                        &[name_chunk(&job.doc_id, &title, &job.rel)],
                                    )?;
                                }
                            }
                            crate::allowance::Verdict::Read => {
                                rep.chunks_written += chunks.len();
                                if !has_text {
                                    // Nothing to read (a scan without OCR, an empty file): free.
                                    doc.skip_reason = Some(crate::allowance::NO_TEXT_REASON.into());
                                }
                                chunks.push(name_chunk(&job.doc_id, &title, &job.rel));
                                self.write_doc(&doc, &chunks)?;
                                if has_text && (job.fresh || replaced) {
                                    rep.new_files += 1;
                                }
                                if let Some((start, _, _)) = &period {
                                    self.apply_charge(&job.doc_id, start, &hash, tokens, charge)?;
                                    self.forget_measure(&job.doc_id)?;
                                    rep.tokens_read += cost;
                                }
                                rep.parsed += 1;
                            }
                        }
                    }
                }
            }
            since_commit += 1;
            if since_commit >= COMMIT_EVERY {
                self.index.commit().map_err(|e| e.to_string())?;
                since_commit = 0;
            }
        }
        for h in handles {
            match h.join() {
                Ok(Ok(spawns)) => rep.worker_spawns += spawns,
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err("parse worker thread panicked".into()),
            }
        }

        self.commit_deletions(rep.deleted)?;
        rep.secs = t0.elapsed().as_secs_f64();
        Ok(rep)
    }

    /// The text Kairo holds for a document (its passages, file name excluded).
    fn document_text(&self, doc_id: &str) -> Result<String, String> {
        let mut st = self
            .store
            .conn()
            .prepare("SELECT text FROM chunks WHERE document_id = ?1 AND id NOT LIKE '%:name' ORDER BY ord")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([doc_id], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        let mut out = String::new();
        for r in rows {
            out.push_str(&r.map_err(|e| e.to_string())?);
            out.push('\n');
        }
        Ok(out)
    }

    /// Remove one document everywhere: store rows (lineage cascade), its file-name chunk,
    /// keyword-index entries and vectors. Call [`App::commit_deletions`] afterwards.
    fn forget_document(&mut self, doc_id: &str) -> Result<(), String> {
        self.release_slot(doc_id)?;
        self.store
            .delete_document(doc_id)
            .map_err(|e| e.to_string())?;
        self.store
            .conn()
            .execute(
                "DELETE FROM chunks WHERE id = ?1",
                [format!("{doc_id}:name")],
            )
            .map_err(|e| e.to_string())?;
        self.index
            .delete_document(doc_id)
            .map_err(|e| e.to_string())?;
        self.vectors.delete_document(doc_id);
        Ok(())
    }

    /// Commit index and vector changes; after deletions, purge and compact so deleted text
    /// and vectors leave nothing on disk.
    fn commit_deletions(&mut self, deleted: usize) -> Result<(), String> {
        self.index.commit().map_err(|e| e.to_string())?;
        self.vectors.commit().map_err(|e| e.to_string())?;
        let tombstones = self.index.deleted_docs().map_err(|e| e.to_string())? as u64;
        if deleted > 0 || tombstones > (self.index.num_chunks() / 10).max(1000) {
            self.index.purge().map_err(|e| e.to_string())?;
        }
        if deleted > 0 || self.vectors.dead() > (self.vectors.len() / 10).max(1000) {
            self.vectors.compact().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Stop searching a folder: remove every document Kairo indexed from it (complete
    /// deletion, README §15.3) and forget the folder. The files themselves are untouched.
    /// Returns how many documents were removed.
    pub fn remove_source(&mut self, source_id: &str) -> Result<usize, String> {
        self.store
            .source_path(source_id)
            .map_err(|e| e.to_string())?
            .ok_or("unknown folder")?;
        let docs = self
            .store
            .documents_for_source(source_id)
            .map_err(|e| e.to_string())?;
        for (doc_id, _) in &docs {
            self.forget_document(doc_id)?;
        }
        self.commit_deletions(docs.len().max(1))?;
        self.store
            .delete_source(source_id)
            .map_err(|e| e.to_string())?;
        Ok(docs.len())
    }
}

impl App {
    /// Chunk ids that still need a vector from the current model (file-name chunks excluded).
    fn chunks_needing_vectors(&self) -> Result<Vec<String>, String> {
        let mut st = self
            .store
            .conn()
            .prepare("SELECT id, embedding_model_id FROM chunks WHERE id NOT LIKE '%:name' ORDER BY rowid")
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            let (id, model) = row.map_err(|e| e.to_string())?;
            // Also re-embed if the vector is missing (e.g. a crash between the two commits).
            if model.as_deref() != Some(kairo_embed::MODEL_ID) || !self.vectors.contains(&id) {
                out.push(id);
            }
        }
        Ok(out)
    }

    fn mark_embedded(&self, ids: &[String]) -> Result<(), String> {
        let tx = self
            .store
            .conn()
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        {
            let mut st = tx
                .prepare("UPDATE chunks SET embedding_model_id = ?1 WHERE id = ?2")
                .map_err(|e| e.to_string())?;
            for id in ids {
                st.execute((kairo_embed::MODEL_ID, id))
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// Deep lane: embed every chunk without a current vector. Vectors are committed before the
    /// store marks chunks as embedded, so a crash can only cause re-embedding, never a gap.
    /// Secret chunks are embedded with secrets masked, so no vector encodes a secret.
    pub fn embed_pending(&mut self, progress: bool) -> Result<EmbedReport, String> {
        let t0 = Instant::now();
        self.embed_pending_with(usize::MAX, &mut |p| {
            if let (true, Progress::Embedded { done, total }) = (progress, p) {
                eprintln!(
                    "  … {done}/{total} chunks embedded ({:.1}/s)",
                    done as f64 / t0.elapsed().as_secs_f64().max(1e-9)
                );
            }
        })
    }

    /// Chunks that still need a vector (deep lane backlog).
    pub fn pending_vectors(&self) -> Result<usize, String> {
        Ok(self.pending_vector_ids()?.len())
    }

    /// Snapshot the deep-lane backlog so callers can process it in small batches without
    /// rescanning every chunk after each batch.
    pub fn pending_vector_ids(&self) -> Result<Vec<String>, String> {
        self.chunks_needing_vectors()
    }

    /// [`App::embed_pending`] for at most `max` chunks, with a progress callback (after each
    /// vector commit). The desktop app embeds in small steps so searches can run in between.
    pub fn embed_pending_with(
        &mut self,
        max: usize,
        on_progress: &mut dyn FnMut(Progress),
    ) -> Result<EmbedReport, String> {
        let t0 = Instant::now();
        let mut todo = self.pending_vector_ids()?;
        todo.truncate(max);
        if todo.is_empty() {
            return Ok(EmbedReport::default());
        }
        let total = todo.len();
        let mut reported = 0;
        let mut report = self.embed_chunks_with_ids(&todo, &mut |p| {
            if let Progress::Embedded { done, .. } = p {
                if done == total || done - reported >= EMBED_COMMIT_EVERY {
                    reported = done;
                    on_progress(Progress::Embedded { done, total });
                }
            }
        })?;
        report.secs = t0.elapsed().as_secs_f64();
        Ok(report)
    }

    /// Embed a previously captured backlog slice. The indexer uses this to keep the shared
    /// app lock short without repeating a full backlog scan for every slice.
    pub fn embed_chunks_with_ids(
        &mut self,
        todo: &[String],
        on_progress: &mut dyn FnMut(Progress),
    ) -> Result<EmbedReport, String> {
        let t0 = Instant::now();
        let mut rep = EmbedReport::default();
        if todo.is_empty() {
            return Ok(rep);
        }
        let mut uncommitted: Vec<String> = Vec::new();
        for (index, round) in todo.chunks(EMBED_ROUND).enumerate() {
            let details = self.store.chunk_details(round).map_err(|e| e.to_string())?;
            let texts: Vec<String> = details
                .iter()
                .map(|d| {
                    let body = if d.sensitivity == "secret" {
                        mask(&d.text, &self.scanner.scan(&d.text), Sensitivity::Secret)
                    } else {
                        d.text.clone()
                    };
                    format!("{}\n{body}", d.context_header)
                })
                .collect();
            let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
            let vecs = self
                .embedder()?
                .embed_passages(&refs)
                .map_err(|e| e.to_string())?;
            for (d, v) in details.iter().zip(vecs) {
                self.vectors
                    .add(&d.chunk_id, &d.doc_id, &v)
                    .map_err(|e| e.to_string())?;
                uncommitted.push(d.chunk_id.clone());
            }
            rep.embedded += details.len();
            if uncommitted.len() >= EMBED_COMMIT_EVERY {
                self.vectors.commit().map_err(|e| e.to_string())?;
                self.mark_embedded(&uncommitted)?;
                uncommitted.clear();
            }
            if (index + 1) * EMBED_ROUND < todo.len() {
                on_progress(Progress::Embedded {
                    done: rep.embedded,
                    total: todo.len(),
                });
            }
        }
        self.vectors.commit().map_err(|e| e.to_string())?;
        self.mark_embedded(&uncommitted)?;
        on_progress(Progress::Embedded {
            done: rep.embedded,
            total: todo.len(),
        });
        rep.secs = t0.elapsed().as_secs_f64();
        Ok(rep)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use kairo_parse::formats::fixtures;

    const FAKE_KEY: &str = "nvapi-FAKE0TEST0KEY0DO0NOT0USE0000000000";

    #[test]
    fn index_search_update_delete_end_to_end() {
        if worker_exe().is_err() {
            eprintln!("SKIPPED: {:?}", worker_exe().err());
            return;
        }
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let d = docs.path();
        std::fs::write(
            d.join("acme.txt"),
            "Acme agreement: the notice period is 60 days.",
        )
        .unwrap();
        std::fs::write(
            d.join("memo.docx"),
            fixtures::docx(&[("Zanzibar shipment memo UNIQUEWORD", None)]),
        )
        .unwrap();
        std::fs::write(
            d.join("deploy.txt"),
            format!("Deploy notes. NVIDIA_API_KEY={FAKE_KEY}"),
        )
        .unwrap();
        std::fs::write(d.join(".env"), "SECRET=1").unwrap();

        let mut app = App::open(data.path()).unwrap();
        let r = app.index_folder(d, 2).unwrap();
        assert_eq!(r.parsed, 3, "{r:?}");
        assert_eq!(r.secret_chunks, 1);
        // Deep lane (skipped when the model is not downloaded, e.g. on CI without models).
        let have_model = kairo_embed::find_model_dir(kairo_embed::MODEL_DIR_NAME).is_ok();
        if have_model {
            let e = app.embed_pending(false).unwrap();
            assert_eq!(e.embedded, 3);
            assert_eq!(app.embed_pending(false).unwrap().embedded, 0, "idempotent");
            // Meaning-based: no keyword overlap with "notice period".
            let v = app
                .search_mode(
                    "how many days warning before ending the deal",
                    1,
                    crate::search::Mode::Vector,
                )
                .unwrap();
            assert!(v[0].path.ends_with("acme.txt"), "{v:?}");
            assert_eq!(app.default_mode(), crate::search::Mode::Hybrid);
        } else {
            eprintln!("NOTE: embedding model not found; vector checks skipped");
        }

        let hits = app.search("acme notice period", 3).unwrap();
        assert!(hits[0].path.ends_with("acme.txt"));
        assert!(hits[0].snippet.contains("60 days"));
        let secret = app.search("NVIDIA API key deploy", 1).unwrap();
        assert!(
            !secret[0].snippet.contains(FAKE_KEY),
            "secret must be masked: {}",
            secret[0].snippet
        );
        assert!(
            app.search("SECRET", 5)
                .unwrap()
                .iter()
                .all(|h| !h.path.ends_with(".env")),
            ".env never indexed"
        );

        // Unchanged files are skipped.
        let r = app.index_folder(d, 2).unwrap();
        assert_eq!((r.parsed, r.unchanged), (0, 3));

        // Edited file is re-parsed and the old text disappears.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            d.join("acme.txt"),
            "Acme agreement: the notice period is 90 days.",
        )
        .unwrap();
        let r = app.index_folder(d, 2).unwrap();
        assert_eq!(r.parsed, 1);
        if have_model {
            assert_eq!(app.vectors.len(), 2, "edited doc's old vector removed");
            assert_eq!(app.embed_pending(false).unwrap().embedded, 1);
        }
        assert!(
            app.search("acme notice", 1).unwrap()[0]
                .snippet
                .contains("90 days")
        );
        assert_eq!(app.store.rows_containing("60 days").unwrap(), 0);

        // Deleted file vanishes from store and index.
        std::fs::remove_file(d.join("memo.docx")).unwrap();
        let r = app.index_folder(d, 2).unwrap();
        assert_eq!(r.deleted, 1);
        // Vector search always returns nearest neighbours, so check the file itself is gone.
        assert!(
            app.search("UNIQUEWORD Zanzibar", 5)
                .unwrap()
                .iter()
                .all(|h| !h.path.ends_with("memo.docx"))
        );
        assert_eq!(app.store.rows_containing("UNIQUEWORD").unwrap(), 0);
        assert_eq!(
            app.index.deleted_docs().unwrap(),
            0,
            "purged after deletion"
        );
        if have_model {
            assert_eq!(app.vectors.len(), 2);
            assert_eq!(app.vectors.dead(), 0, "vectors compacted after deletion");
        }

        // Removing the folder deletes everything indexed from it, but not the files.
        let sources = app.store.sources().unwrap();
        assert_eq!(sources.len(), 1);
        let removed = app.remove_source(&sources[0].id).unwrap();
        assert_eq!(
            removed, 2,
            "acme.txt and the secret file; memo.docx was deleted above"
        );
        assert!(app.store.sources().unwrap().is_empty());
        assert_eq!(app.store.counts().unwrap(), (0, 0));
        assert_eq!(app.store.rows_containing("90 days").unwrap(), 0);
        assert!(app.search("acme notice", 5).unwrap().is_empty());
        assert_eq!(app.index.num_chunks(), 0);
        assert_eq!(app.index.deleted_docs().unwrap(), 0, "purged");
        assert_eq!(app.vectors.len(), 0);
        assert!(
            d.join("acme.txt").exists(),
            "the user's files are never touched"
        );
        assert!(app.remove_source(&sources[0].id).is_err(), "already gone");
    }
}
