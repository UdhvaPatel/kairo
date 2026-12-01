//! The monthly limit and plan gates (new_feature.md §3–§4, §7; ADR-0023).
//!
//! The limit counts **tokens of text Kairo reads**: the passages it stores for a file, after
//! the plan's language filter (file names are free).
//! - A new file costs its tokens once, in the period its content is first read.
//! - An edit costs only growth beyond the file's largest charged size; a file charged this
//!   period and never searched is simply re-measured. A different document saved over a
//!   searched file (or one charged in an earlier period) counts as new.
//! - Name-only, failed and no-text files cost nothing. A removed file that was never *used*
//!   (shown in a result or an answer's sources, or opened) gives its tokens back; a used one
//!   keeps counting. Removal itself is always allowed (README §15.3).
//! - Below 90 % files are read newest first. From 90 % the smallest go first, and one file may
//!   take usage past 100 % (up to 110 %). Then nothing new or changed is read until the period
//!   resets: new files stay searchable by name ("waiting"), changed files keep the version
//!   Kairo read, and search keeps working on everything already read.

use crate::app::App;
use crate::plan;

/// `skip_reason` of a file waiting for the next period (it doesn't fit what's left).
pub const WAITING_REASON: &str = "Waiting · more than what's left of this month's limit";
/// `skip_reason` of an indexed file whose new version waits for the next period; the version
/// Kairo read stays searchable.
pub const CHANGED_REASON: &str =
    "Changed since Kairo read it · the update is read when this month's limit resets";
/// `skip_reason` of a file larger than the plan's whole monthly limit (searchable by name).
pub const TOO_BIG_REASON: &str = "Larger than this plan's whole monthly limit · searchable by name";
/// `skip_reason` of a file whose content is Hindi, Gujarati or another language in those
/// scripts (Devanagari, Gujarati), on a plan without them.
pub const LANG_REASON: &str = "Hindi, Gujarati or other Indian-language text · needs the Plus plan";
/// `skip_reason` of an indexed file some of whose passages were left out for that reason. An
/// upgrade reads exactly these files (and the fully left-out ones) again.
pub const LANG_PARTIAL: &str =
    "Some Hindi, Gujarati or other Indian-language passages are left out · they need the Plus plan";
/// `skip_reason` of a file with no text to read (a scan without OCR, an empty file); it
/// doesn't count toward the limit.
pub const NO_TEXT_REASON: &str = "No text found (a scan or an empty file)";

/// From this share of the limit, the smallest files are read first and one may cross 100 %.
pub const GRACE_FROM_PCT: u64 = 90;
/// The file that crosses 100 % may end at most this far past the limit.
pub const OVERDRAFT_PCT: u64 = 10;

pub const NEEDS_PLUS_LANG: &str = "Searching in Hindi, Gujarati and other Indian languages is part of the Plus plan. Search in English, or upgrade in Settings → Plan.";
pub const NEEDS_PLUS_ASK: &str =
    "Asking questions is part of the Plus plan. Upgrade in Settings → Plan.";
pub const NEEDS_PRO_LOCAL: &str = "Answers written on this computer are part of the Pro plan. Use Cloud AI, or upgrade in Settings → Plan.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    /// Tokens per period.
    pub limit: u64,
    /// Tokens used this period (can exceed `limit` by the one crossing file).
    pub used: u64,
    /// New files waiting for a later period.
    pub waiting: u32,
    /// Changed files whose update waits (the read version stays searchable).
    pub changed: u32,
    /// Files larger than the whole monthly limit.
    pub too_big: u32,
    pub period_start: String,
    /// First day of the next period.
    pub resets: String,
}

impl Usage {
    pub fn remaining(&self) -> u64 {
        self.limit.saturating_sub(self.used)
    }

    pub fn at_limit(&self) -> bool {
        self.used >= self.limit
    }

    /// Share of the limit used, 0–100 (shown to people; 100 at or past the limit, at least 1
    /// once anything counts).
    pub fn percent(&self) -> u32 {
        if self.at_limit() {
            return 100;
        }
        let p = (self.used * 100 / self.limit) as u32;
        if self.used > 0 { p.max(1) } else { 0 }
    }
}

/// A file's charge: the period it counts in, whether it was removed or used since, its
/// content hash, what it charges and its largest charged size.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub period: String,
    pub removed: bool,
    pub used: bool,
    pub hash: Option<Vec<u8>>,
    pub tokens: u64,
    pub doc_tokens: u64,
}

/// New text covers less than half of what the file held before: a different document at the
/// same path, not an edit (word-shingle containment, as for duplicate results).
pub(crate) fn is_new_content(old: &str, new: &str) -> bool {
    let new_sh = crate::search::shingles(new);
    if new_sh.is_empty() {
        return false;
    }
    let old_sh = crate::search::shingles(old);
    let kept = new_sh.iter().filter(|s| old_sh.contains(s)).count();
    kept * 2 < new_sh.len()
}

/// A rough token count from a file's size, for ordering files before they are read. Never
/// used for charging (that uses the passages actually stored).
pub(crate) fn estimate(kind: kairo_parse::Kind, size: u64) -> u64 {
    use kairo_parse::Kind;
    match kind {
        Kind::Text => size / 4,
        Kind::Docx | Kind::Pptx => size / 3,
        Kind::Xlsx => size / 2,
        Kind::Pdf => size / 12,
    }
}

/// How the indexing pipeline reads files against the limit in one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Below 90 %: newest first; nothing may cross 100 %.
    Newest,
    /// From 90 % (or after a file didn't fit): smallest first; one file may cross 100 %.
    Smallest,
    /// At the limit: nothing new or changed is read this run.
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Read,
    Wait,
    TooBig,
}

/// The limit's state during one indexing run (pure, so it can be tested on its own).
#[derive(Debug, Clone)]
pub(crate) struct Budget {
    pub limit: u64,
    pub used: u64,
    pub mode: Mode,
}

impl Budget {
    pub fn new(limit: u64, used: u64) -> Self {
        let mut b = Self {
            limit,
            used,
            mode: Mode::Newest,
        };
        b.mode = if used >= limit {
            Mode::Closed
        } else if b.stretch() {
            Mode::Smallest
        } else {
            Mode::Newest
        };
        b
    }

    /// In the last stretch (from 90 %).
    fn stretch(&self) -> bool {
        u128::from(self.used) * 100 >= u128::from(self.limit) * u128::from(GRACE_FROM_PCT)
    }

    /// Whether a file costing `cost` tokens may be read now.
    pub fn decide(&mut self, cost: u64) -> Verdict {
        if cost == 0 {
            return Verdict::Read; // same content, no text, or a file that shrank
        }
        if self.limit == 0 {
            self.mode = Mode::Closed; // no licence: everything waits (never "too big")
            return Verdict::Wait;
        }
        if cost > self.limit {
            return Verdict::TooBig; // could never fit in any period
        }
        if self.mode == Mode::Closed {
            return Verdict::Wait;
        }
        let cap = self.cap();
        let after = self.used.saturating_add(cost);
        if after <= self.limit || (self.stretch() && after <= cap) {
            self.used = after;
            self.mode = if self.used >= self.limit {
                Mode::Closed
            } else if self.stretch() {
                Mode::Smallest
            } else {
                self.mode
            };
            return Verdict::Read;
        }
        // Doesn't fit: try the smallest files next. Whether anything smaller could still fit
        // is the caller's call (it knows what is queued): see `close`.
        self.mode = Mode::Smallest;
        Verdict::Wait
    }

    /// What may still be read now: up to the limit, or (from 90 %) up to the 110 % cap.
    pub fn room(&self) -> u64 {
        if self.stretch() {
            self.cap().saturating_sub(self.used)
        } else {
            self.limit.saturating_sub(self.used)
        }
    }

    /// The most that could ever be read this run (the 110 % cap).
    pub fn room_max(&self) -> u64 {
        self.cap().saturating_sub(self.used)
    }

    fn cap(&self) -> u64 {
        self.limit.saturating_add(self.limit * OVERDRAFT_PCT / 100)
    }
}

impl App {
    /// Replace what this installation may do (from the activated licence).
    pub fn set_entitlements(&mut self, e: plan::Entitlements) {
        // Better answer ranking applies to answers (answer.rs), never to instant search: the
        // cross-encoder costs ~140 ms per passage and search runs as the user types.
        self.entitlements = e;
    }

    pub fn entitlements(&self) -> &plan::Entitlements {
        &self.entitlements
    }

    /// The current period `(start, next start)` and its limit in tokens, if the plan has one.
    pub(crate) fn period_now(&self) -> Option<(String, String, u64)> {
        let limit = self.entitlements.tokens_per_month?;
        let (start, end) = self.entitlements.period(&self.license_today())?;
        Some((start, end, limit))
    }

    /// Tokens charged to the period starting `period`, or to a later one: text read while the
    /// clock was set ahead still counts after it is set back (new_feature.md §10).
    pub(crate) fn period_tokens(&self, period: &str) -> Result<u64, String> {
        self.store
            .conn()
            .query_row(
                "SELECT coalesce(sum(tokens), 0) FROM file_usage WHERE period >= ?1",
                [period],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n.max(0) as u64)
            .map_err(|e| e.to_string())
    }

    /// Whether this period's limit is reached (Add folder is refused; nothing new is read).
    pub fn at_limit(&self) -> bool {
        match self.period_now() {
            Some((start, _, limit)) => self.period_tokens(&start).is_ok_and(|u| u >= limit),
            None => false,
        }
    }

    /// How `doc_id` was charged, if it ever was.
    pub(crate) fn slot(&self, doc_id: &str) -> Result<Option<Slot>, String> {
        use kairo_store::rusqlite::OptionalExtension;
        self.store
            .conn()
            .prepare_cached(
                "SELECT period, removed, hash, used, tokens, doc_tokens FROM file_usage WHERE doc_id = ?1",
            )
            .and_then(|mut st| {
                st.query_row([doc_id], |r| {
                    Ok(Slot {
                        period: r.get(0)?,
                        removed: r.get::<_, i64>(1)? == 1,
                        hash: r.get(2)?,
                        used: r.get::<_, i64>(3)? == 1,
                        tokens: r.get::<_, i64>(4)?.max(0) as u64,
                        doc_tokens: r.get::<_, i64>(5)?.max(0) as u64,
                    })
                })
                .optional()
            })
            .map_err(|e| e.to_string())
    }

    /// Keep an existing charge counting where it is, under a unique id (it no longer belongs
    /// to the file: a new charge replaces it).
    fn retire(&self, doc_id: &str) -> Result<(), String> {
        self.store
            .conn()
            .execute(
                "UPDATE file_usage SET doc_id = doc_id || ':replaced:' || lower(hex(randomblob(6))),
                        removed = 1
                 WHERE doc_id = ?1",
                [doc_id],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Charge a file's full size to the period starting `period` (a new file, or a different
    /// document at a path already charged; the old charge keeps counting where it was).
    pub(crate) fn charge_new(
        &self,
        doc_id: &str,
        period: &str,
        hash: &[u8],
        tokens: u64,
    ) -> Result<(), String> {
        self.retire(doc_id)?;
        self.store
            .conn()
            .execute(
                "INSERT INTO file_usage (doc_id, period, hash, tokens, doc_tokens)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                kairo_store::rusqlite::params![doc_id, period, hash, tokens as i64],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// A file charged this period and never searched was edited: it is re-measured. The row
    /// then charges `row_tokens` (its size beyond what earlier periods already paid) and the
    /// file's size becomes `doc_tokens`.
    pub(crate) fn adjust(
        &self,
        doc_id: &str,
        row_tokens: u64,
        doc_tokens: u64,
        hash: &[u8],
    ) -> Result<(), String> {
        self.store
            .conn()
            .execute(
                "UPDATE file_usage SET tokens = ?2, doc_tokens = ?3, hash = ?4 WHERE doc_id = ?1",
                kairo_store::rusqlite::params![doc_id, row_tokens as i64, doc_tokens as i64, hash],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// An edited file grew by `delta` tokens beyond its largest charged size (now `peak`):
    /// only the growth counts, in the period starting `period`.
    pub(crate) fn grow(
        &self,
        doc_id: &str,
        period: &str,
        delta: u64,
        peak: u64,
        hash: &[u8],
    ) -> Result<(), String> {
        let conn = self.store.conn();
        let r = match self.slot(doc_id)? {
            Some(sl) if sl.period.as_str() >= period => conn.execute(
                "UPDATE file_usage SET tokens = tokens + ?2, doc_tokens = ?3, hash = ?4 WHERE doc_id = ?1",
                kairo_store::rusqlite::params![doc_id, delta as i64, peak as i64, hash],
            ),
            Some(_) if delta == 0 => conn.execute(
                "UPDATE file_usage SET doc_tokens = ?2, hash = ?3 WHERE doc_id = ?1",
                kairo_store::rusqlite::params![doc_id, peak as i64, hash],
            ),
            existing => {
                if existing.is_some() {
                    self.retire(doc_id)?;
                }
                // The file was searched, charged in an earlier period or indexed before
                // plans: its growth row is marked used, so later edits keep the "growth only /
                // a different document counts as new" rules (never re-measured as unsearched).
                conn.execute(
                    "INSERT INTO file_usage (doc_id, period, hash, tokens, doc_tokens, used)
                     VALUES (?1, ?2, ?3, ?4, ?5, 1)",
                    kairo_store::rusqlite::params![
                        doc_id,
                        period,
                        hash,
                        delta as i64,
                        peak as i64
                    ],
                )
            }
        };
        r.map(|_| ()).map_err(|e| e.to_string())
    }

    /// The same file, added back after removal: counted where it was, not again.
    pub(crate) fn restore_slot(&self, doc_id: &str) -> Result<(), String> {
        self.store
            .conn()
            .execute(
                "UPDATE file_usage SET removed = 0 WHERE doc_id = ?1",
                [doc_id],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Removing a document: an unused one gives its tokens back; a used one keeps counting.
    pub(crate) fn release_slot(&self, doc_id: &str) -> Result<(), String> {
        let conn = self.store.conn();
        conn.execute(
            "DELETE FROM file_usage WHERE doc_id = ?1 AND used = 0",
            [doc_id],
        )
        .and_then(|_| {
            conn.execute(
                "UPDATE file_usage SET removed = 1 WHERE doc_id = ?1",
                [doc_id],
            )
        })
        .and_then(|_| conn.execute("DELETE FROM token_measure WHERE doc_id = ?1", [doc_id]))
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// The measured cost of a file not yet read (it waited, or is too big), if its size and
    /// date haven't changed since.
    pub(crate) fn measured(&self, doc_id: &str, size: u64, mtime_ms: i64) -> Option<u64> {
        use kairo_store::rusqlite::OptionalExtension;
        self.store
            .conn()
            .prepare_cached(
                "SELECT tokens FROM token_measure WHERE doc_id = ?1 AND size = ?2 AND mtime_ms = ?3",
            )
            .and_then(|mut st| {
                st.query_row(
                    kairo_store::rusqlite::params![doc_id, size as i64, mtime_ms],
                    |r| r.get::<_, i64>(0),
                )
                .optional()
            })
            .ok()
            .flatten()
            .map(|t| t.max(0) as u64)
    }

    pub(crate) fn set_measure(
        &self,
        doc_id: &str,
        size: u64,
        mtime_ms: i64,
        tokens: u64,
    ) -> Result<(), String> {
        self.store
            .conn()
            .execute(
                "INSERT INTO token_measure (doc_id, size, mtime_ms, tokens) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(doc_id) DO UPDATE SET size = ?2, mtime_ms = ?3, tokens = ?4",
                kairo_store::rusqlite::params![doc_id, size as i64, mtime_ms, tokens as i64],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub(crate) fn forget_measure(&self, doc_id: &str) -> Result<(), String> {
        self.store
            .conn()
            .execute("DELETE FROM token_measure WHERE doc_id = ?1", [doc_id])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The tokens Kairo holds for a document now (its passages; the file name is free).
    pub(crate) fn held_tokens(&self, doc_id: &str) -> Result<u64, String> {
        self.store
            .conn()
            .query_row(
                "SELECT coalesce(sum(token_count), 0) FROM chunks WHERE document_id = ?1",
                [doc_id],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n.max(0) as u64)
            .map_err(|e| e.to_string())
    }

    /// Mark documents as used: they were shown in results or an answer, or opened.
    pub fn mark_used<'a>(&self, doc_ids: impl IntoIterator<Item = &'a str>) {
        if self.entitlements.tokens_per_month.is_none() {
            return;
        }
        let Ok(mut st) = self
            .store
            .conn()
            .prepare_cached("UPDATE file_usage SET used = 1 WHERE doc_id = ?1 AND used = 0")
        else {
            return;
        };
        for id in doc_ids {
            let _ = st.execute([id]);
        }
    }

    fn count_reason(&self, status: &str, reason: &str) -> Result<u32, String> {
        self.store
            .conn()
            .query_row(
                "SELECT count(*) FROM documents WHERE status = ?1 AND skip_reason = ?2",
                [status, reason],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as u32)
            .map_err(|e| e.to_string())
    }

    /// This period's usage, or `None` when the plan has no limit.
    pub fn usage(&self) -> Result<Option<Usage>, String> {
        let Some((start, resets, limit)) = self.period_now() else {
            return Ok(None);
        };
        Ok(Some(Usage {
            limit,
            used: self.period_tokens(&start)?,
            waiting: self.count_reason("name_only", WAITING_REASON)?,
            changed: self.count_reason("indexed", CHANGED_REASON)?,
            too_big: self.count_reason("name_only", TOO_BIG_REASON)?
                + self.count_reason("indexed", TOO_BIG_REASON)?,
            period_start: start,
            resets,
        }))
    }

    /// For the remove-folder dialog: of this period's tokens charged for files in
    /// `source_id`, how many belong to used files (they keep counting after removal) and how
    /// many to unused ones (given back).
    pub fn folder_tokens(&self, source_id: &str) -> Result<(u64, u64), String> {
        let Some((start, _, _)) = self.period_now() else {
            return Ok((0, 0));
        };
        self.store
            .conn()
            .query_row(
                "SELECT coalesce(sum(CASE WHEN u.used = 1 THEN u.tokens ELSE 0 END), 0),
                        coalesce(sum(CASE WHEN u.used = 0 THEN u.tokens ELSE 0 END), 0)
                 FROM file_usage u JOIN documents d ON d.id = u.doc_id
                 WHERE d.source_id = ?1 AND u.period >= ?2",
                [source_id, start.as_str()],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?.max(0) as u64,
                        r.get::<_, i64>(1)?.max(0) as u64,
                    ))
                },
            )
            .map_err(|e| e.to_string())
    }

    /// Refuse a Hindi/Gujarati query on a plan without those languages.
    pub fn check_query_language(&self, query: &str) -> Result<(), String> {
        if !self.entitlements.has(plan::MULTILINGUAL) && plan::has_indic(query) {
            return Err(NEEDS_PLUS_LANG.into());
        }
        Ok(())
    }

    /// Whether this plan may ask, and with which engine.
    pub fn check_ask(&self, cloud: bool) -> Result<(), String> {
        let e = &self.entitlements;
        if cloud && e.has(plan::ASK_CLOUD) || !cloud && e.has(plan::LOCAL_AI) {
            return Ok(());
        }
        if !cloud && e.has(plan::ASK_CLOUD) {
            return Err(NEEDS_PRO_LOCAL.into());
        }
        Err(NEEDS_PLUS_ASK.into())
    }

    /// Passages this plan may not show (Hindi/Gujarati without the Plus plan).
    pub(crate) fn hidden_by_plan(&self, text: &str) -> bool {
        !self.entitlements.has(plan::MULTILINGUAL) && plan::is_mostly_indic(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Entitlements;

    fn ent(plan_id: &str, limit: Option<u64>) -> Entitlements {
        let (f, _) = plan::plan_defaults(plan_id);
        Entitlements {
            plan: plan_id.into(),
            features: f.iter().map(|s| s.to_string()).collect(),
            tokens_per_month: limit,
            anchor: Some(crate::license::today()),
        }
    }

    fn write(dir: &std::path::Path, name: &str, text: &str, age_s: u64) {
        let p = dir.join(name);
        std::fs::write(&p, text).unwrap();
        let t = std::time::SystemTime::now() - std::time::Duration::from_secs(age_s);
        std::fs::File::options()
            .write(true)
            .open(&p)
            .unwrap()
            .set_modified(t)
            .unwrap();
    }

    /// `n` distinct words (no shared shingles between different seeds).
    fn words(seed: &str, n: usize) -> String {
        let w: Vec<String> = (0..n).map(|i| format!("{seed}{i:03}")).collect();
        format!("{}.", w.join(" "))
    }

    fn src(docs: &std::path::Path) -> String {
        crate::pipeline::source_id_for(&crate::app::clean_path(docs).unwrap())
    }

    fn doc_id(app: &App, docs: &std::path::Path, name: &str) -> String {
        app.store
            .documents_for_source(&src(docs))
            .unwrap()
            .into_iter()
            .find(|(_, p)| p.ends_with(name))
            .unwrap()
            .0
    }

    fn state(app: &App, docs: &std::path::Path, name: &str) -> (String, Option<String>) {
        let s = app
            .store
            .document_state(&doc_id(app, docs, name))
            .unwrap()
            .unwrap();
        (s.status, s.skip_reason)
    }

    fn used(app: &App) -> u64 {
        app.usage().unwrap().unwrap().used
    }

    fn seed_usage(app: &App, tokens: u64) {
        let (start, _, _) = app.period_now().unwrap();
        app.store
            .conn()
            .execute(
                "INSERT INTO file_usage (doc_id, period, used, tokens, doc_tokens) VALUES ('seed', ?1, 1, ?2, ?2)",
                kairo_store::rusqlite::params![start, tokens as i64],
            )
            .unwrap();
    }

    fn age_charges(app: &App) {
        app.store
            .conn()
            .execute("UPDATE file_usage SET period = '2000-01-01'", [])
            .unwrap();
    }

    /// What each text costs, measured by indexing it with no limit.
    fn costs(texts: &[&str]) -> Vec<u64> {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        for (i, t) in texts.iter().enumerate() {
            write(docs.path(), &format!("f{i}.txt"), t, 10);
        }
        app.index_folder(docs.path(), 1).unwrap();
        (0..texts.len())
            .map(|i| {
                app.held_tokens(&doc_id(&app, docs.path(), &format!("f{i}.txt")))
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn budget_reads_waits_and_lets_one_file_cross() {
        let mut b = Budget::new(1000, 0);
        assert_eq!(b.mode, Mode::Newest);
        assert_eq!(b.decide(400), Verdict::Read);
        assert_eq!(b.used, 400);
        // Below 90 % nothing may cross 100 %.
        let mut b = Budget::new(1000, 800);
        assert_eq!((b.room(), b.room_max()), (200, 300));
        assert_eq!(b.decide(250), Verdict::Wait);
        assert_eq!(b.mode, Mode::Smallest, "a miss switches to smallest first");
        assert_eq!(b.decide(300), Verdict::Wait);
        assert_eq!(
            b.mode,
            Mode::Smallest,
            "the caller closes when nothing queued fits"
        );
        assert_eq!(b.decide(150), Verdict::Read, "a smaller file still fits");
        // Reaching 90 % switches to smallest first.
        let mut b = Budget::new(1000, 850);
        assert_eq!(b.decide(60), Verdict::Read);
        assert_eq!(b.mode, Mode::Smallest);
        // From 90 %, one file may cross (up to 110 %); then nothing more.
        let mut b = Budget::new(1000, 950);
        assert_eq!(b.mode, Mode::Smallest);
        assert_eq!(b.decide(80), Verdict::Read);
        assert_eq!((b.used, b.mode), (1030, Mode::Closed));
        assert_eq!(b.decide(1), Verdict::Wait);
        assert_eq!(b.decide(0), Verdict::Read, "same content is always free");
        // ...but not beyond the 110 % cap.
        let mut b = Budget::new(1000, 950);
        assert_eq!(b.room(), 150);
        assert_eq!(b.decide(200), Verdict::Wait);
        // Larger than the whole limit; and no licence at all.
        let mut b = Budget::new(1000, 0);
        assert_eq!(b.decide(1001), Verdict::TooBig);
        assert_eq!(b.mode, Mode::Newest);
        let mut b = Budget::new(0, 0);
        assert_eq!(b.decide(5), Verdict::Wait);
    }

    #[test]
    fn usage_percent_is_shown_from_0_to_100() {
        let u = |used| Usage {
            limit: 1000,
            used,
            waiting: 0,
            changed: 0,
            too_big: 0,
            period_start: String::new(),
            resets: String::new(),
        };
        assert_eq!(u(0).percent(), 0);
        assert_eq!(u(1).percent(), 1);
        assert_eq!(u(999).percent(), 99);
        assert_eq!(u(1000).percent(), 100);
        assert_eq!(u(1100).percent(), 100);
        assert!(u(1000).at_limit() && !u(999).at_limit());
    }

    #[test]
    fn gates_follow_the_plan() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::open(dir.path()).unwrap();
        assert!(app.check_ask(false).is_ok(), "dev builds are unrestricted");
        app.set_entitlements(ent("starter", Some(300_000)));
        assert_eq!(app.rerank_top, 0, "instant search never reranks");
        assert_eq!(app.check_ask(true).unwrap_err(), NEEDS_PLUS_ASK);
        assert_eq!(
            app.check_query_language("बजट").unwrap_err(),
            NEEDS_PLUS_LANG
        );
        assert!(app.check_query_language("budget").is_ok());
        app.set_entitlements(ent("plus", Some(1_200_000)));
        assert!(app.entitlements().has(plan::RANKING));
        assert!(app.check_ask(true).is_ok());
        assert_eq!(app.check_ask(false).unwrap_err(), NEEDS_PRO_LOCAL);
        assert!(app.check_query_language("बजट").is_ok());
    }

    #[test]
    fn last_stretch_reads_smallest_first_and_lets_one_file_cross() {
        // Ten files of growing size; the bigger ones are newer (newest-first would pick them).
        let texts: Vec<String> = (1..=10)
            .map(|i| words(&format!("s{i:02}x"), 25 * i))
            .collect();
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        let c = costs(&refs);
        let s8: u64 = c[..8].iter().sum();
        let limit = 10 * s8 + 5 * c[8];
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(limit)));
        seed_usage(&app, (9 * limit).div_ceil(10)); // 90 %
        for (i, t) in texts.iter().enumerate() {
            write(docs.path(), &format!("f{i}.txt"), t, 1000 - 10 * i as u64);
        }
        app.index_folder(docs.path(), 1).unwrap();
        for i in 0..9 {
            assert_eq!(
                state(&app, docs.path(), &format!("f{i}.txt")).0,
                "indexed",
                "file {i}"
            );
        }
        assert_eq!(
            state(&app, docs.path(), "f9.txt"),
            ("name_only".into(), Some(WAITING_REASON.into())),
            "the largest waits"
        );
        let u = app.usage().unwrap().unwrap();
        assert!(
            u.used > limit && u.used <= limit + limit / 10,
            "{} of {limit}",
            u.used
        );
        assert_eq!((u.percent(), u.waiting), (100, 1));
        assert!(app.at_limit());
    }

    #[test]
    fn below_ninety_reads_newest_first_refunds_unused_and_keeps_used() {
        let c = costs(&[&words("old", 60)])[0];
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(2 * c + c / 2)));
        write(docs.path(), "old.txt", &words("old", 60), 300);
        write(docs.path(), "mid.txt", &words("mid", 60), 200);
        write(docs.path(), "new.txt", &words("new", 60), 100);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.waiting), (2, 1), "{rep:?}");
        assert_eq!(
            state(&app, docs.path(), "old.txt").1.as_deref(),
            Some(WAITING_REASON)
        );
        assert_eq!(used(&app), 2 * c);
        // "mid" was searched; both are deleted from disk: only the unsearched one refunds.
        app.mark_used([doc_id(&app, docs.path(), "mid.txt").as_str()]);
        std::fs::remove_file(docs.path().join("new.txt")).unwrap();
        std::fs::remove_file(docs.path().join("mid.txt")).unwrap();
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(state(&app, docs.path(), "old.txt").0, "indexed");
        assert_eq!(used(&app), 2 * c, "mid keeps counting, old now counts");
        assert_eq!(app.folder_tokens(&src(docs.path())).unwrap(), (0, c));
        app.remove_source(&src(docs.path())).unwrap();
        assert_eq!(used(&app), c);
    }

    #[test]
    fn a_file_larger_than_the_whole_limit_is_searchable_by_name_and_free() {
        let c = costs(&[&words("big", 120)])[0];
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(c - 1)));
        write(docs.path(), "big.txt", &words("big", 120), 10);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.too_big, 1, "{rep:?}");
        assert_eq!(
            state(&app, docs.path(), "big.txt"),
            ("name_only".into(), Some(TOO_BIG_REASON.into()))
        );
        assert_eq!(used(&app), 0);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            (rep.parsed, rep.worker_spawns),
            (0, 0),
            "not read again: {rep:?}"
        );
        app.set_entitlements(ent("starter", Some(2 * c)));
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            state(&app, docs.path(), "big.txt").0,
            "indexed",
            "a higher limit reads it"
        );
        assert_eq!(used(&app), c);
    }

    #[test]
    fn a_waiting_file_that_cannot_fit_is_not_read_again() {
        let text = words("huge", 200);
        let c = costs(&[&text])[0];
        let limit = c * 5; // the file is 20 % of the limit
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(limit)));
        seed_usage(&app, limit * 95 / 100); // 95 %: at most 15 % more may be read
        write(docs.path(), "huge.txt", &text, 10);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.waiting, 1, "{rep:?}");
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            (rep.waiting, rep.worker_spawns),
            (1, 0),
            "measured, not parsed again: {rep:?}"
        );
    }

    #[test]
    fn at_the_limit_new_files_wait_without_being_read() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(1000)));
        seed_usage(&app, 1000);
        write(docs.path(), "new.txt", &words("new", 30), 10);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.waiting, rep.worker_spawns), (1, 0), "{rep:?}");
        assert_eq!(
            state(&app, docs.path(), "new.txt").1.as_deref(),
            Some(WAITING_REASON)
        );
        assert_eq!(used(&app), 1000);
    }

    #[test]
    fn at_the_limit_a_changed_file_keeps_the_version_kairo_read() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        write(docs.path(), "a.txt", &words("lease", 40), 300);
        app.index_folder(docs.path(), 1).unwrap();
        let before = used(&app);
        seed_usage(&app, 300_000 - before);
        write(docs.path(), "a.txt", &words("invoice", 40), 100);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            state(&app, docs.path(), "a.txt"),
            ("indexed".into(), Some(CHANGED_REASON.into()))
        );
        fn hits(app: &App, q: &str) -> usize {
            app.search_mode(q, 5, crate::search::Mode::Keyword)
                .unwrap()
                .len()
        }
        assert_eq!(
            (hits(&app, "lease007"), hits(&app, "invoice007")),
            (1, 0),
            "old version searchable"
        );
        assert_eq!(used(&app), 300_000, "nothing charged");
        // A new period: the update is read and the note goes away.
        age_charges(&app);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(state(&app, docs.path(), "a.txt"), ("indexed".into(), None));
        assert_eq!((hits(&app, "lease007"), hits(&app, "invoice007")), (0, 1));
    }

    #[test]
    fn edits_charge_only_growth_and_unsearched_edits_are_remeasured() {
        let short = words("note", 100);
        let long = format!("{short} {}", words("more", 20));
        let c = costs(&[&short, &long]);
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        write(docs.path(), "a.txt", &short, 500);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(used(&app), c[0]);
        age_charges(&app); // read in an earlier period
        write(docs.path(), "a.txt", &long, 400);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(used(&app), c[1] - c[0], "only the added text counts");
        // Back to the short version and up again costs nothing more (its largest size).
        write(docs.path(), "a.txt", &short, 300);
        app.index_folder(docs.path(), 1).unwrap();
        write(docs.path(), "a.txt", &long, 200);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(used(&app), c[1] - c[0]);
        // A different document saved over it still counts in full (even unsearched).
        let other = words("other", 120);
        let c_other = costs(&[&other])[0];
        write(docs.path(), "a.txt", &other, 100);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(used(&app), (c[1] - c[0]) + c_other);
    }

    #[test]
    fn a_different_document_over_a_searched_file_counts_again_an_unsearched_one_is_remeasured() {
        let lease = words("lease", 50);
        let invoice = words("invoice", 70);
        let c = costs(&[&lease, &invoice]);
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        write(docs.path(), "searched.txt", &lease, 300);
        write(docs.path(), "fresh.txt", &lease, 300);
        app.index_folder(docs.path(), 1).unwrap();
        app.mark_used([doc_id(&app, docs.path(), "searched.txt").as_str()]);
        write(docs.path(), "searched.txt", &invoice, 10);
        write(docs.path(), "fresh.txt", &invoice, 10);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(used(&app), (c[0] + c[1]) + c[1]);
    }

    #[test]
    fn a_removed_folder_added_back_at_the_limit_is_read_again_free() {
        let (a, b) = (words("alpha", 40), words("beta", 50));
        let c = costs(&[&a, &b]);
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(c[0] + c[1])));
        write(docs.path(), "a.txt", &a, 300);
        write(docs.path(), "b.txt", &b, 200);
        app.index_folder(docs.path(), 1).unwrap();
        let ids = [
            doc_id(&app, docs.path(), "a.txt"),
            doc_id(&app, docs.path(), "b.txt"),
        ];
        app.mark_used(ids.iter().map(String::as_str));
        app.remove_source(&src(docs.path())).unwrap();
        assert!(app.at_limit(), "used files keep counting");
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.waiting), (2, 0), "{rep:?}");
        assert_eq!(used(&app), c[0] + c[1], "not counted twice");
    }

    #[test]
    fn failed_and_empty_files_take_no_tokens() {
        let c = costs(&[&words("lease", 40)])[0];
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        write(docs.path(), "broken.docx", "not really a docx", 10);
        write(docs.path(), "empty.txt", "", 20);
        write(docs.path(), "a.txt", &words("lease", 40), 300);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(used(&app), c);
        assert_eq!(
            state(&app, docs.path(), "empty.txt").1.as_deref(),
            Some(NO_TEXT_REASON)
        );
        assert_eq!(state(&app, docs.path(), "broken.docx").0, "error");
    }

    #[test]
    fn charges_under_a_clock_set_ahead_still_count() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::open(dir.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        app.charge_new("doc-future", "2099-01-01", b"h", 123)
            .unwrap();
        assert_eq!(used(&app), 123);
    }

    #[test]
    fn starter_leaves_hindi_and_gujarati_out_at_no_cost_and_upgrade_reads_them() {
        let en = "The budget meeting decided the plan.";
        let c = costs(&[en])[0];
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        write(
            docs.path(),
            "hi.txt",
            "बैठक में बजट पर चर्चा हुई और निर्णय लिया गया।",
            10,
        );
        write(docs.path(), "en.txt", en, 10);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.language_locked, 1, "{rep:?}");
        assert_eq!(used(&app), c, "the Hindi-only file costs nothing");
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            rep.parsed, 0,
            "a locked file isn't re-read every time: {rep:?}"
        );
        app.set_entitlements(ent("plus", Some(1_200_000)));
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.language_locked, 0);
        assert!(rep.parsed >= 1, "upgrade re-reads it: {rep:?}");
        let hits = app
            .search_mode("बजट", 5, crate::search::Mode::Keyword)
            .unwrap();
        assert!(hits.iter().any(|h| h.path.ends_with("hi.txt")));
    }

    #[test]
    fn upgrade_rereads_only_files_with_passages_left_out() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(ent("starter", Some(300_000)));
        let mixed = format!(
            "{}\n\n{}",
            words("lease", 60),
            "बैठक में बजट पर चर्चा हुई और निर्णय लिया गया। ".repeat(40)
        );
        write(docs.path(), "mixed.txt", &mixed, 10);
        write(docs.path(), "en.txt", &words("invoice", 60), 10);
        app.index_folder(docs.path(), 1).unwrap();
        app.set_entitlements(ent("plus", Some(1_200_000)));
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.unchanged), (1, 1), "{rep:?}");
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.parsed, 0, "once: {rep:?}");
    }
}
