//! Commands the webview may call (each allowed by name in `capabilities/default.json`).
//! Everything heavy runs on a blocking thread; results are plain data, never file contents
//! as HTML (answers excepted: those are checked and rendered by the core).

use crate::{Core, Shared};
use kairo_core::answer::{self, Backend, Prepared};
use kairo_core::pipeline::{IndexReport, Progress};
use kairo_core::search::Matched;
use kairo_core::{render, view};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const MAX_QUERY_CHARS: usize = 500;
const LANGUAGE_SEARCH_MIGRATION: &str = "language_search_migration_v1";
/// How long instant search waits for the core before reporting "busy" (indexing).
const SEARCH_WAIT: Duration = Duration::from_millis(400);
/// Chunks embedded per step; searches can run between steps.
const EMBED_STEP: usize = 128;
/// File types "Open" hands to the default app. Name-only entries (programs, scripts,
/// shortcuts, …) are never opened from Kairo, only shown in their folder.
const OPENABLE: &[&str] = &[
    "pdf", "docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf", "txt", "md", "markdown", "csv",
    "tsv", "json", "log", "eml",
];

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    // Every error leaves in plain words (no engine names, paths or commands; friendly.rs).
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| format!("internal error: {e}"))
        .and_then(|r| r)
        .map_err(|e| kairo_core::friendly::friendly(&e))
}

fn check_query(q: &str) -> Result<String, String> {
    let q = q.trim();
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err(format!(
            "Please keep it under {MAX_QUERY_CHARS} characters."
        ));
    }
    Ok(q.to_string())
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

// ---------------------------------------------------------------- status

#[derive(Debug, Clone, Serialize)]
pub struct Folder {
    id: String,
    path: String,
    documents: u64,
    indexed: u64,
    name_only: u64,
    errors: u64,
    /// Read, with a note (no text found, or passages left out for the plan).
    partial: u64,
    /// This period's tokens charged for files in the folder: by used files (they keep
    /// counting after removal) and by unused ones (removing gives them back).
    used_tokens: u64,
    refundable_tokens: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageOut {
    limit_tokens: u64,
    used_tokens: u64,
    /// Share of the limit used, 0–100 (100 at or past the limit).
    percent: u32,
    /// What's left, as pages of text (display only).
    remaining_pages: u64,
    waiting: u32,
    changed: u32,
    too_big: u32,
    resets: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    version: String,
    data_dir: String,
    documents: u64,
    chunks: u64,
    vectors: usize,
    pending_vectors: usize,
    folders: Vec<Folder>,
    /// Folders containing passages skipped by an earlier language plan gate.
    language_reindex_folders: Vec<String>,
    indexing: bool,
    database_encrypted: bool,
    local_ai: Option<String>,
    /// The chosen cloud provider has a key.
    cloud_key: bool,
    /// Name of the chosen cloud provider.
    cloud_provider: String,
    offline: bool,
    /// The plan id, its display name and the features it includes (plan.rs ids).
    plan: String,
    plan_name: String,
    features: Vec<String>,
    /// This period's file allowance; `None` when the plan has no limit.
    usage: Option<UsageOut>,
    /// Debug builds only: open this tab at start (`KAIRO_DEV_TAB`), for screenshots in
    /// development without driving the UI.
    dev_tab: Option<String>,
    /// Debug builds only: type this query at start (`KAIRO_DEV_QUERY`); a trailing `??`
    /// asks it instead, `!!` also opens the first result. Same purpose as `dev_tab`.
    dev_query: Option<String>,
}

fn read_status(s: &Shared) -> Result<Status, String> {
    let busy = s.indexing.load(Ordering::SeqCst);
    // With a cached status, answer fast; at start-up (model warm-up holds the core ~1 s) wait.
    let has_cache = s.last_status.lock().is_ok_and(|c| c.is_some());
    let wait = Duration::from_millis(if has_cache { 300 } else { 5000 });
    let Some(app) = s.lock_within(wait)? else {
        let cached = s.last_status.lock().ok().and_then(|c| c.clone());
        return cached
            .map(|mut c| {
                c.indexing = busy;
                c
            })
            .ok_or_else(|| "Kairo is busy indexing; try again in a moment".to_string());
    };
    let (documents, chunks) = app.store.counts().map_err(|e| e.to_string())?;
    let folders = app
        .store
        .sources()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|f| {
            let (used_tokens, refundable_tokens) = app.folder_tokens(&f.id).unwrap_or((0, 0));
            Folder {
                id: f.id,
                path: f.path,
                documents: f.documents,
                indexed: f.indexed,
                name_only: f.name_only,
                errors: f.errors,
                partial: f.partial,
                used_tokens,
                refundable_tokens,
            }
        })
        .collect();
    let language_reindex_folders =
        if app.store.setting(LANGUAGE_SEARCH_MIGRATION).ok().flatten() == Some("complete".into()) {
            Vec::new()
        } else {
            let mut stmt = app
                .store
                .conn()
                .prepare("SELECT DISTINCT source_id FROM documents WHERE skip_reason IN (?1, ?2)")
                .map_err(|e| e.to_string())?;
            let folders = stmt
                .query_map(
                    kairo_store::rusqlite::params![
                        kairo_core::allowance::LANG_REASON,
                        kairo_core::allowance::LANG_PARTIAL
                    ],
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?
                .collect::<kairo_store::rusqlite::Result<Vec<String>>>()
                .map_err(|e| e.to_string())?;
            if folders.is_empty() {
                app.store
                    .set_setting(LANGUAGE_SEARCH_MIGRATION, "complete")
                    .map_err(|e| e.to_string())?;
            }
            folders
        };
    let ent = app.entitlements().clone();
    let st = Status {
        version: env!("CARGO_PKG_VERSION").to_string(),
        data_dir: s.data_dir.display().to_string(),
        documents,
        chunks,
        vectors: app.vectors.len(),
        pending_vectors: app.pending_vectors().unwrap_or(0),
        folders,
        language_reindex_folders,
        indexing: busy,
        database_encrypted: kairo_store::encryption_available(),
        local_ai: answer::local_ai_status().err(),
        cloud_key: app.cloud_ready(),
        cloud_provider: app.cloud_provider().name.to_string(),
        offline: app.offline().unwrap_or(true),
        plan_name: kairo_core::plan::plan_name(&ent.plan).to_string(),
        plan: ent.plan,
        features: ent.features.into_iter().collect(),
        usage: app.usage().ok().flatten().map(|u| UsageOut {
            percent: u.percent(),
            remaining_pages: u.remaining() / kairo_core::plan::PAGE_TOKENS,
            limit_tokens: u.limit,
            used_tokens: u.used,
            waiting: u.waiting,
            changed: u.changed,
            too_big: u.too_big,
            resets: u.resets,
        }),
        dev_tab: if cfg!(debug_assertions) {
            std::env::var("KAIRO_DEV_TAB").ok()
        } else {
            None
        },
        dev_query: if cfg!(debug_assertions) {
            std::env::var("KAIRO_DEV_QUERY").ok()
        } else {
            None
        },
    };
    drop(app);
    if let Ok(mut c) = s.last_status.lock() {
        *c = Some(st.clone());
    }
    Ok(st)
}

#[tauri::command]
pub async fn status(core: State<'_, Core>) -> Result<Status, String> {
    let s = core.get()?;
    blocking(move || read_status(&s)).await
}

// ---------------------------------------------------------------- instant search

#[derive(Debug, Serialize)]
pub struct Hit {
    doc_id: String,
    chunk_id: String,
    title: String,
    path: String,
    matched: &'static str,
    kind: &'static str,
    header: String,
    snippet: String,
    copies: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct SearchOut {
    hits: Vec<Hit>,
    busy: bool,
    ms: u64,
    /// Set when meaning-based search failed and keyword results are shown instead.
    note: Option<String>,
}

#[tauri::command]
pub async fn search(core: State<'_, Core>, query: String) -> Result<SearchOut, String> {
    let s = core.get()?;
    require_license(&s)?;
    let q = check_query(&query)?;
    blocking(move || {
        let t0 = Instant::now();
        if q.is_empty() {
            return Ok(SearchOut {
                hits: vec![],
                busy: false,
                ms: 0,
                note: None,
            });
        }
        let Some(app) = s.lock_within(SEARCH_WAIT)? else {
            return Ok(SearchOut {
                hits: vec![],
                busy: true,
                ms: 0,
                note: None,
            });
        };
        let mode = app.default_mode();
        let (results, note) = match app.search_mode(&q, 10, mode) {
            Ok(r) => (r, None),
            Err(e) => {
                let r = app.search_mode(&q, 10, kairo_core::search::Mode::Keyword)?;
                (r, Some(kairo_core::friendly::friendly(&e)))
            }
        };
        count_search(&s, &app, &q);
        // Files shown in results count as used (allowance.rs).
        app.mark_used(results.iter().flat_map(|r| {
            std::iter::once(r.doc_id.as_str()).chain(r.duplicates.iter().map(|d| d.doc_id.as_str()))
        }));
        let hits = results
            .into_iter()
            .map(|r| Hit {
                title: file_name(&r.path),
                path: app.relative_path(&r.path),
                kind: match r.matched {
                    Matched::WordsAndMeaning => "both",
                    Matched::Words => "words",
                    Matched::Meaning => "meaning",
                    Matched::Weak => "weak",
                },
                matched: r.matched.label(),
                copies: r
                    .duplicates
                    .iter()
                    .map(|d| app.relative_path(&d.path))
                    .collect(),
                doc_id: r.doc_id,
                chunk_id: r.chunk_id,
                header: render::location(&r.header),
                snippet: r.snippet,
            })
            .collect();
        Ok(SearchOut {
            hits,
            busy: false,
            ms: t0.elapsed().as_millis() as u64,
            note,
        })
    })
    .await
}

/// One search for usage counts: typing "no", "notice", "notice period" counts once.
fn count_search(s: &Shared, app: &kairo_core::App, q: &str) {
    let Ok(mut last) = s.last_counted_query.lock() else {
        return;
    };
    let refinement = !last.is_empty() && (q.starts_with(last.as_str()) || last.starts_with(q));
    if !refinement {
        app.count("searches", 1);
    }
    *last = q.to_string();
}

// ---------------------------------------------------------------- answers

#[derive(Debug, Serialize)]
pub struct SourceOut {
    n: usize,
    chunk_id: String,
    title: String,
    path: String,
    header: String,
}

#[derive(Debug, Serialize)]
pub struct AnswerOut {
    /// Checked answer rendered by the core's allowlist renderer (render.rs).
    html: String,
    abstained: bool,
    confidence: Option<&'static str>,
    as_of: Option<String>,
    engine: String,
    detail: String,
    retrieve_ms: u64,
    generate_ms: u64,
    sources: Vec<SourceOut>,
}

#[derive(Debug, Clone, Serialize)]
struct AskProgress {
    stage: &'static str,
    /// Tokens written so far (the text itself is never sent before it is checked).
    tokens: usize,
}

fn answer_out(app: &kairo_core::App, ans: &answer::Answer) -> AnswerOut {
    app.mark_used(ans.sources.iter().map(|s| s.doc_id.as_str()));
    AnswerOut {
        html: render::answer_html(ans, |p| app.relative_path(p)),
        abstained: ans.abstained,
        confidence: ans.confidence.map(|c| c.label()),
        as_of: ans.as_of.clone(),
        engine: ans.engine.clone(),
        detail: ans.detail.clone(),
        retrieve_ms: ans.retrieve_ms,
        generate_ms: ans.generate_ms,
        sources: ans
            .sources
            .iter()
            .map(|s| SourceOut {
                n: s.n,
                chunk_id: s.chunk_id.clone(),
                title: file_name(&s.path),
                path: app.relative_path(&s.path),
                header: render::location(&s.header),
            })
            .collect(),
    }
}

struct AskGuard(Arc<Shared>);
impl Drop for AskGuard {
    fn drop(&mut self) {
        self.0.last_answer.store(unix_now(), Ordering::SeqCst);
        self.0.asking.store(false, Ordering::SeqCst);
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Seconds without a question before the ranking engine leaves memory.
const RANKER_IDLE_SECS: u64 = 180;

/// Free the answer-ranking engine after a few idle minutes (it is only used for answers).
pub fn unload_idle_ranker(s: &Shared) {
    if s.asking.load(Ordering::SeqCst)
        || unix_now().saturating_sub(s.last_answer.load(Ordering::SeqCst)) < RANKER_IDLE_SECS
    {
        return;
    }
    if let Ok(Some(mut app)) = s.lock_within(Duration::from_millis(200))
        && app.reranker_loaded()
    {
        app.unload_reranker();
    }
}

#[tauri::command]
pub async fn ask(
    core: State<'_, Core>,
    handle: AppHandle,
    question: String,
    cloud: bool,
) -> Result<AnswerOut, String> {
    let s = core.get()?;
    require_license(&s)?;
    let q = check_query(&question)?;
    if q.is_empty() {
        return Err("Type a question first.".into());
    }
    if s.asking.swap(true, Ordering::SeqCst) {
        return Err("Kairo is still answering the previous question.".into());
    }
    s.stop_ask.store(false, Ordering::SeqCst);
    blocking(move || {
        let _guard = AskGuard(s.clone());
        // The plan decides whether this computer or Cloud AI may answer.
        s.lock()?.check_ask(cloud)?;
        let emit = |stage: &'static str, tokens: usize| {
            let _ = handle.emit("ask-progress", AskProgress { stage, tokens });
        };
        emit("searching", 0);
        let backend = if cloud {
            Backend::Cloud
        } else {
            Backend::Local
        };
        // 1. Retrieve (holds the core ~100 ms).
        let prepared = s.lock()?.prepare_answer(&q, backend)?;
        let job = match prepared {
            Prepared::Done(ans) => {
                let app = s.lock()?;
                app.count(if cloud { "asks_cloud" } else { "asks_local" }, 1);
                return Ok(answer_out(&app, &ans));
            }
            Prepared::Generate(job) => job,
        };
        // 2. Generate without holding the core: search keeps working meanwhile.
        emit("writing", 0);
        let mut tokens = 0usize;
        let stop = || s.stop_ask.load(Ordering::SeqCst);
        let generated = job.generate_until(
            &mut |_| {
                tokens += 1;
                if tokens % 8 == 0 {
                    emit("writing", tokens);
                }
            },
            &stop,
        )?;
        if stop() {
            return Err(answer::STOPPED.into());
        }
        // 3. Verify and render (holds the core ~1 ms).
        emit("checking", tokens);
        let app = s.lock()?;
        let ans = app.finish(generated);
        app.count(if cloud { "asks_cloud" } else { "asks_local" }, 1);
        Ok(answer_out(&app, &ans))
    })
    .await
}

/// Stop the answer being written: a local model stops at its next token; a cloud reply
/// already requested is discarded when it arrives.
#[tauri::command]
pub async fn stop_answer(core: State<'_, Core>) -> Result<bool, String> {
    let s = core.get()?;
    let was = s.asking.load(Ordering::SeqCst);
    if was {
        s.stop_ask.store(true, Ordering::SeqCst);
    }
    Ok(was)
}

// ---------------------------------------------------------------- licence (ADR-0019)

#[derive(Debug, Serialize)]
pub struct LicenseOut {
    /// active | expired | invalid | missing | unconfigured
    state: &'static str,
    /// available | active | ended | none
    trial_state: &'static str,
    id: String,
    licensee: String,
    plan: String,
    plan_name: String,
    features: Vec<String>,
    /// New files per period; `None` = unlimited.
    /// Tokens per period (`None` = unlimited) and the same as people read it.
    tokens_per_month: Option<u64>,
    pages: String,
    expires: Option<String>,
    message: Option<String>,
}

fn license_out(c: &kairo_core::license::Check) -> LicenseOut {
    use kairo_core::license::Check;
    let blank = |state, message: Option<String>| LicenseOut {
        state,
        trial_state: if state == "missing" {
            "available"
        } else {
            "none"
        },
        id: String::new(),
        licensee: String::new(),
        plan: String::new(),
        plan_name: String::new(),
        features: Vec::new(),
        tokens_per_month: None,
        pages: String::new(),
        expires: None,
        message,
    };
    match c {
        Check::Active(l) | Check::Expired(l) => LicenseOut {
            state: if c.is_active() { "active" } else { "expired" },
            trial_state: match l.id.as_str() {
                "local-trial" => "active",
                "local-starter" => "ended",
                _ => "none",
            },
            id: l.id.clone(),
            licensee: l.licensee.clone(),
            plan: l.plan.clone(),
            plan_name: kairo_core::plan::plan_name(&l.plan).to_string(),
            features: l.features.clone(),
            tokens_per_month: l.tokens_per_month,
            pages: kairo_core::plan::pages_label(l.tokens_per_month),
            expires: l.expires.clone(),
            message: None,
        },
        Check::Invalid(why) => blank("invalid", Some(why.clone())),
        Check::Missing => blank("missing", None),
        Check::Unconfigured => blank(
            "unconfigured",
            Some("This build of Kairo can't check licence keys. Install an official build.".into()),
        ),
    }
}

/// Core features refuse to run without an active licence (the UI is locked too; this is the
/// guarantee).
pub fn require_license(s: &Shared) -> Result<(), String> {
    if !s.licensed.load(Ordering::SeqCst) {
        return Err(kairo_core::license::NOT_ACTIVATED.into());
    }
    // A key that expires while Kairo stays open stops working at once.
    let expires = s.license_expires.lock().ok().and_then(|g| g.clone());
    // Same rule as at launch: the date never goes back, even if the clock is set back now.
    let now = kairo_core::license::today();
    let floor = s
        .license_floor
        .lock()
        .map(|f| f.clone())
        .unwrap_or_default();
    let date = if floor > now { floor } else { now };
    if expires.is_some_and(|e| e < date) {
        s.licensed.store(false, Ordering::SeqCst);
        return Err("Your Kairo licence has expired. Enter a new key to continue.".into());
    }
    Ok(())
}

fn remember_license(
    s: &Shared,
    app: &mut kairo_core::App,
    c: &kairo_core::license::Check,
    floor: String,
) {
    s.licensed.store(c.is_active(), Ordering::SeqCst);
    // What the core allows follows the licence (plan features, file allowance).
    app.set_entitlements(match c {
        kairo_core::license::Check::Active(l) => kairo_core::plan::Entitlements::from_license(l),
        _ => kairo_core::plan::Entitlements::locked(),
    });
    if let Ok(mut c) = s.last_status.lock() {
        *c = None;
    }
    if let Ok(mut f) = s.license_floor.lock() {
        *f = floor;
    }
    if let (Ok(mut slot), kairo_core::license::Check::Active(l)) = (s.license_expires.lock(), c) {
        *slot = l.expires.clone();
    }
}

fn lock_for_license(s: &Shared) -> Result<std::sync::MutexGuard<'_, kairo_core::App>, String> {
    s.lock_within(Duration::from_secs(5))?
        .ok_or_else(|| "Kairo is busy indexing; try again in a moment".to_string())
}

#[tauri::command]
pub async fn license_status(core: State<'_, Core>) -> Result<LicenseOut, String> {
    let s = core.get()?;
    blocking(move || {
        let mut app = lock_for_license(&s)?;
        let check = app.license_status();
        let floor = app.license_today();
        remember_license(&s, &mut app, &check, floor);
        Ok(license_out(&check))
    })
    .await
}

#[tauri::command]
pub async fn activate_license(core: State<'_, Core>, key: String) -> Result<LicenseOut, String> {
    let s = core.get()?;
    blocking(move || {
        let mut app = lock_for_license(&s)?;
        let check = app.activate_license(&key)?;
        let floor = app.license_today();
        remember_license(&s, &mut app, &check, floor);
        drop(app);
        // Report the activation now rather than at the next scheduled pass.
        let reporter = s.clone();
        std::thread::spawn(move || crate::privacy::send_reports(&reporter));
        Ok(license_out(&check))
    })
    .await
}

#[tauri::command]
pub async fn start_trial(core: State<'_, Core>) -> Result<LicenseOut, String> {
    let s = core.get()?;
    blocking(move || {
        let mut app = lock_for_license(&s)?;
        let check = app.start_trial()?;
        let floor = app.license_today();
        remember_license(&s, &mut app, &check, floor);
        Ok(license_out(&check))
    })
    .await
}

#[tauri::command]
pub async fn remove_license(core: State<'_, Core>) -> Result<LicenseOut, String> {
    let s = core.get()?;
    blocking(move || {
        let mut app = lock_for_license(&s)?;
        app.remove_license()?;
        let check = app.license_status();
        let floor = app.license_today();
        remember_license(&s, &mut app, &check, floor);
        Ok(license_out(&check))
    })
    .await
}

// ---------------------------------------------------------------- viewer

#[derive(Debug, Serialize)]
pub struct SpanOut {
    t: String,
    m: bool,
}

#[derive(Debug, Serialize)]
pub struct PassageOut {
    chunk_id: String,
    page: Option<u32>,
    header: String,
    spans: Vec<SpanOut>,
    target: bool,
}

#[derive(Debug, Serialize)]
pub struct ViewOut {
    doc_id: String,
    title: String,
    path: String,
    status: String,
    skip_reason: Option<String>,
    modified: String,
    passages: Vec<PassageOut>,
    masked: usize,
    truncated: bool,
    openable: bool,
}

fn openable(path: &str, status: &str) -> bool {
    status == "indexed"
        && Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| OPENABLE.contains(&e.to_ascii_lowercase().as_str()))
}

#[tauri::command]
pub async fn open_passage(
    core: State<'_, Core>,
    chunk_id: String,
    query: String,
) -> Result<ViewOut, String> {
    let s = core.get()?;
    require_license(&s)?;
    let q = check_query(&query)?;
    blocking(move || {
        let app = s
            .lock_within(Duration::from_secs(3))?
            .ok_or("Kairo is busy indexing; try again in a moment")?;
        let v: view::DocView = app.view_chunk(&chunk_id, &q)?;
        app.mark_used([v.doc_id.as_str()]);
        app.count("opens", 1);
        Ok(ViewOut {
            openable: openable(&v.path, &v.status),
            path: app.relative_path(&v.path),
            doc_id: v.doc_id,
            title: v.title,
            skip_reason: if v.status == "error" {
                v.skip_reason
                    .as_deref()
                    .map(kairo_core::friendly::read_failure)
            } else {
                v.skip_reason
            },
            status: v.status,
            modified: v.modified,
            masked: v.masked,
            truncated: v.truncated,
            passages: v
                .passages
                .into_iter()
                .map(|p| PassageOut {
                    chunk_id: p.chunk_id,
                    page: p.page,
                    header: render::location(&p.header),
                    target: p.target,
                    spans: p
                        .spans
                        .into_iter()
                        .map(|x| SpanOut {
                            t: x.text,
                            m: x.mark,
                        })
                        .collect(),
                })
                .collect(),
        })
    })
    .await
}

/// The path of an indexed document, looked up by id (the webview never supplies paths).
fn document_path(s: &Shared, doc_id: &str) -> Result<(PathBuf, String), String> {
    let app = s
        .lock_within(Duration::from_secs(3))?
        .ok_or("Kairo is busy indexing; try again in a moment")?;
    let info = app
        .store
        .document_info(doc_id)
        .map_err(|e| e.to_string())?
        .ok_or("this document is no longer in the index")?;
    let path = PathBuf::from(&info.path);
    if !path.is_file() {
        return Err("the file has moved or been deleted since it was indexed".into());
    }
    Ok((path, info.status))
}

#[tauri::command]
pub async fn open_file(
    core: State<'_, Core>,
    handle: AppHandle,
    doc_id: String,
) -> Result<(), String> {
    let s = core.get()?;
    require_license(&s)?;
    blocking(move || {
        let (path, status) = document_path(&s, &doc_id)?;
        let p = path.to_string_lossy().to_string();
        if !openable(&p, &status) {
            return Err("Kairo only opens document files; use \"Show in folder\".".into());
        }
        handle
            .opener()
            .open_path(p, None::<&str>)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
pub async fn show_in_folder(
    core: State<'_, Core>,
    handle: AppHandle,
    doc_id: String,
) -> Result<(), String> {
    let s = core.get()?;
    require_license(&s)?;
    blocking(move || {
        let (path, _) = document_path(&s, &doc_id)?;
        handle
            .opener()
            .reveal_item_in_dir(path)
            .map_err(|e| e.to_string())
    })
    .await
}

// ---------------------------------------------------------------- folders & indexing

#[derive(Debug, Clone, Serialize)]
struct ReportOut {
    files_seen: usize,
    parsed: usize,
    unchanged: usize,
    name_only: usize,
    failed: usize,
    deleted: usize,
    chunks: usize,
    secret_chunks: usize,
    secs: f64,
    skipped: Vec<(String, usize)>,
    name_only_reasons: Vec<(String, usize)>,
    /// Files waiting for next period's allowance; files left out for their language.
    waiting: usize,
    language_locked: usize,
    /// Tokens this run charged; files whose update waits; files larger than the whole limit.
    tokens_read: u64,
    changed_waiting: usize,
    too_big: usize,
    /// First failures (relative path, reason); the full list is in `not_indexed`.
    failures: Vec<(String, String)>,
}

impl From<&IndexReport> for ReportOut {
    fn from(r: &IndexReport) -> Self {
        Self {
            files_seen: r.files_seen,
            parsed: r.parsed,
            unchanged: r.unchanged,
            name_only: r.name_only,
            failed: r.rejected.len(),
            deleted: r.deleted,
            chunks: r.chunks_written,
            secret_chunks: r.secret_chunks,
            secs: r.secs,
            skipped: r.skipped.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            name_only_reasons: r
                .name_only_reasons
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            waiting: r.waiting,
            language_locked: r.language_locked,
            tokens_read: r.tokens_read,
            changed_waiting: r.changed_waiting,
            too_big: r.too_big,
            failures: r
                .rejected
                .iter()
                .take(20)
                .map(|(path, why)| (path.clone(), kairo_core::friendly::read_failure(why)))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct IndexEvent {
    folder: String,
    /// The folder's id (matches `status().folders[].id`), when its path could be resolved.
    folder_id: Option<String>,
    /// discovering | parsing | embedding | done | error
    phase: &'static str,
    done: usize,
    total: usize,
    message: Option<String>,
    report: Option<ReportOut>,
}

/// Index `folder` on a background thread, reporting progress as `index-progress` events.
fn start_indexing(handle: AppHandle, s: Arc<Shared>, folder: PathBuf) -> Result<(), String> {
    if s.indexing.swap(true, Ordering::SeqCst) {
        return Err("Kairo is already indexing a folder.".into());
    }
    std::thread::spawn(move || {
        let name = folder.display().to_string();
        let folder_id = kairo_core::app::clean_path(&folder)
            .ok()
            .map(|p| kairo_core::pipeline::source_id_for(&p));
        let emit = |phase, done, total, message: Option<String>, report: Option<ReportOut>| {
            let _ = handle.emit(
                "index-progress",
                IndexEvent {
                    folder: name.clone(),
                    folder_id: folder_id.clone(),
                    phase,
                    done,
                    total,
                    message,
                    report,
                },
            );
        };
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .min(4);
        let run = || -> Result<(), String> {
            emit("discovering", 0, 0, None, None);
            let mut last = Instant::now();
            let rep = s
                .lock()?
                .index_folder_with(&folder, workers, &mut |p| match p {
                    Progress::Discovered { to_parse, .. } => {
                        emit("parsing", 0, to_parse, None, None)
                    }
                    Progress::Parsed { done, total } => {
                        if done == total || last.elapsed() >= Duration::from_millis(150) {
                            last = Instant::now();
                            emit("parsing", done, total, None, None);
                        }
                    }
                    Progress::Embedded { .. } => {}
                })?;
            let report = ReportOut::from(&rep);
            {
                let app = s.lock()?;
                app.count("files_read", rep.new_files as u64);
                app.count("ktokens_read", rep.tokens_read.div_ceil(1000));
                app.count(
                    "limit_reached",
                    u64::from(rep.waiting + rep.changed_waiting > 0 || app.at_limit()),
                );
            }
            // Deep lane in small steps, so instant search can run in between.
            let todo = s.lock()?.pending_vector_ids()?;
            let total = todo.len();
            let mut done = 0usize;
            let mut warning = None;
            emit("embedding", done, total, None, Some(report.clone()));
            for batch in todo.chunks(EMBED_STEP) {
                let batch_start = done;
                match s.lock()?.embed_chunks_with_ids(batch, &mut |p| {
                    if let Progress::Embedded { done: embedded, .. } = p {
                        emit(
                            "embedding",
                            batch_start + embedded,
                            total,
                            None,
                            Some(report.clone()),
                        );
                    }
                }) {
                    Ok(r) if r.embedded == 0 => break,
                    Ok(r) => done += r.embedded,
                    Err(e) => {
                        warning = Some(kairo_core::friendly::friendly(&format!("embeddings: {e}")));
                        break;
                    }
                }
            }
            emit("done", done, total, warning, Some(report));
            Ok(())
        };
        if let Err(e) = run() {
            emit(
                "error",
                0,
                0,
                Some(kairo_core::friendly::friendly(&e)),
                None,
            );
        }
        s.indexing.store(false, Ordering::SeqCst);
    });
    Ok(())
}

/// Native folder picker (runs in Rust; the webview has no dialog permission), then indexing.
#[tauri::command]
pub async fn add_folder(
    core: State<'_, Core>,
    handle: AppHandle,
) -> Result<Option<String>, String> {
    let s = core.get()?;
    require_license(&s)?;
    blocking(move || {
        // At the monthly limit nothing new is read: refuse before the picker opens.
        {
            let app = s
                .lock_within(Duration::from_secs(3))?
                .ok_or("Kairo is busy; try again in a moment")?;
            if app.at_limit() {
                let resets = app
                    .usage()
                    .ok()
                    .flatten()
                    .map(|u| u.resets)
                    .unwrap_or_default();
                return Err(kairo_core::friendly::at_limit_add(&resets));
            }
        }
        let picked = handle
            .dialog()
            .file()
            .set_title("Choose a folder for Kairo to index")
            .blocking_pick_folder();
        let Some(picked) = picked else {
            return Ok(None);
        };
        let path = picked.into_path().map_err(|e| e.to_string())?;
        start_indexing(handle, s, path.clone())?;
        Ok(Some(path.display().to_string()))
    })
    .await
}

/// Re-index a folder Kairo already knows, by id.
#[tauri::command]
pub async fn reindex(
    core: State<'_, Core>,
    handle: AppHandle,
    folder_id: String,
) -> Result<(), String> {
    let s = core.get()?;
    require_license(&s)?;
    blocking(move || {
        let path = s
            .lock_within(Duration::from_secs(3))?
            .ok_or("Kairo is busy; try again in a moment")?
            .store
            .source_path(&folder_id)
            .map_err(|e| e.to_string())?
            .ok_or("unknown folder")?;
        start_indexing(handle, s, PathBuf::from(path))
    })
    .await
}

/// Stop searching a folder: everything Kairo indexed from it is deleted (complete deletion);
/// the files themselves are untouched. Returns how many documents were removed.
#[tauri::command]
pub async fn remove_folder(core: State<'_, Core>, folder_id: String) -> Result<usize, String> {
    let s = core.get()?;
    require_license(&s)?;
    blocking(move || {
        if s.indexing.load(Ordering::SeqCst) {
            return Err("Wait for indexing to finish, then remove the folder.".into());
        }
        let n = s
            .lock_within(Duration::from_secs(5))?
            .ok_or("Kairo is busy; try again in a moment")?
            .remove_source(&folder_id)?;
        if let Ok(mut c) = s.last_status.lock() {
            *c = None;
        }
        Ok(n)
    })
    .await
}

#[derive(Debug, Serialize)]
pub struct NotIndexed {
    path: String,
    status: String,
    reason: String,
}

/// Files in a folder that are searchable by name only or failed, with the reason.
#[tauri::command]
pub async fn not_indexed(
    core: State<'_, Core>,
    folder_id: String,
) -> Result<Vec<NotIndexed>, String> {
    let s = core.get()?;
    require_license(&s)?;
    blocking(move || {
        let app = s
            .lock_within(Duration::from_secs(3))?
            .ok_or("Kairo is busy indexing; try again in a moment")?;
        Ok(app
            .store
            .not_fully_indexed(&folder_id, 500)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|d| NotIndexed {
                path: app.relative_path(&d.path),
                reason: if d.status == "error" {
                    kairo_core::friendly::read_failure(d.skip_reason.as_deref().unwrap_or_default())
                } else {
                    d.skip_reason.unwrap_or_default()
                },
                status: d.status,
            })
            .collect())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_document_files_open() {
        assert!(openable(r"C:\d\Offer Letter.PDF", "indexed"));
        assert!(openable(r"C:\d\notes.md", "indexed"));
        for bad in [
            r"C:\d\setup.exe",
            r"C:\d\run.bat",
            r"C:\d\link.lnk",
            r"C:\d\page.html",
            r"C:\d\macro.docm",
            r"C:\d\noext",
        ] {
            assert!(!openable(bad, "indexed"), "{bad}");
        }
        assert!(
            !openable(r"C:\d\report.pdf", "name_only"),
            "name-only entries never open"
        );
        assert!(!openable(r"C:\d\report.pdf", "error"));
    }

    #[test]
    fn long_queries_are_refused() {
        assert_eq!(check_query("  hi  ").unwrap(), "hi");
        assert!(check_query(&"x".repeat(MAX_QUERY_CHARS + 1)).is_err());
    }
}
