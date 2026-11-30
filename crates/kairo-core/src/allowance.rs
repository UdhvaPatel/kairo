//! The monthly file allowance and plan gates (new_feature.md §3–§4, §7).
//!
//! - A file counts once, in the period its content is first read. Re-reading a changed file,
//!   name-only files, failed files and files indexed before plans existed don't count.
//! - Files over the allowance stay searchable by name ("waiting") and are read in a later
//!   period, newest first.
//! - Removing a file refunds its slot only if it was never *used* (shown in a result, an
//!   answer's sources, or opened). Removal itself is always allowed (README §15.3).

use crate::app::App;
use crate::plan;

/// `skip_reason` of a file waiting for next period's allowance.
pub const WAITING_REASON: &str = "Waiting · over this month's file limit";
/// `skip_reason` of a file whose content is Hindi, Gujarati or another language in those
/// scripts (Devanagari, Gujarati), on a plan without them.
pub const LANG_REASON: &str = "Hindi, Gujarati or other Indian-language text · needs the Plus plan";
/// `skip_reason` of an indexed file some of whose passages were left out for that reason. An
/// upgrade reads exactly these files (and the fully left-out ones) again.
pub const LANG_PARTIAL: &str =
    "Some Hindi, Gujarati or other Indian-language passages are left out · they need the Plus plan";
/// `skip_reason` of a file with no text to read (a scan without OCR, an empty file); it
/// doesn't count toward the allowance.
pub const NO_TEXT_REASON: &str = "No text found (a scan or an empty file)";

pub const NEEDS_PLUS_LANG: &str = "Searching in Hindi, Gujarati and other Indian languages is part of the Plus plan. Search in English, or upgrade in Settings → Plan.";
pub const NEEDS_PLUS_ASK: &str =
    "Asking questions is part of the Plus plan. Upgrade in Settings → Plan.";
pub const NEEDS_PRO_LOCAL: &str = "Answers written on this computer are part of the Pro plan. Use Cloud AI, or upgrade in Settings → Plan.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub limit: u32,
    pub used: u32,
    /// Files waiting for a later period.
    pub waiting: u32,
    pub period_start: String,
    /// First day of the next period (when waiting files are read).
    pub resets: String,
}

impl Usage {
    pub fn remaining(&self) -> u32 {
        self.limit.saturating_sub(self.used)
    }
}

/// A file's charge: the period it counts in, whether it was removed since, and its content
/// hash at the time.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub period: String,
    pub removed: bool,
    pub used: bool,
    pub hash: Option<Vec<u8>>,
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

impl App {
    /// Replace what this installation may do (from the activated licence).
    pub fn set_entitlements(&mut self, e: plan::Entitlements) {
        // Better ranking is applied to answers (answer.rs), never to instant search: the
        // cross-encoder costs ~100 ms per passage and search runs as the user types.
        self.entitlements = e;
    }

    pub fn entitlements(&self) -> &plan::Entitlements {
        &self.entitlements
    }

    /// The current period `(start, next start)` and its limit, if the plan has an allowance.
    pub(crate) fn period_now(&self) -> Option<(String, String, u32)> {
        let limit = self.entitlements.files_per_month?;
        let (start, end) = self.entitlements.period(&self.license_today())?;
        Some((start, end, limit))
    }

    /// Files charged to the period starting `period`, or to a later one: a file read while the
    /// clock was set ahead still counts after it is set back (new_feature.md §10).
    pub(crate) fn period_count(&self, period: &str) -> Result<u32, String> {
        self.store
            .conn()
            .query_row(
                "SELECT count(*) FROM file_usage WHERE period >= ?1",
                [period],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as u32)
            .map_err(|e| e.to_string())
    }

    /// How `doc_id` was charged, if it ever was.
    pub(crate) fn slot(&self, doc_id: &str) -> Result<Option<Slot>, String> {
        use kairo_store::rusqlite::OptionalExtension;
        self.store
            .conn()
            .prepare_cached("SELECT period, removed, hash, used FROM file_usage WHERE doc_id = ?1")
            .and_then(|mut st| {
                st.query_row([doc_id], |r| {
                    Ok(Slot {
                        period: r.get(0)?,
                        removed: r.get::<_, i64>(1)? == 1,
                        hash: r.get(2)?,
                        used: r.get::<_, i64>(3)? == 1,
                    })
                })
                .optional()
            })
            .map_err(|e| e.to_string())
    }

    /// Count `doc_id` in the period starting `period`: a new file, or new content at a path
    /// already charged. An earlier charge of the path keeps counting where it was (it is
    /// retired under a unique id), so replacing a searched file in the same month uses a
    /// second slot.
    pub(crate) fn charge(&self, doc_id: &str, period: &str, hash: &[u8]) -> Result<(), String> {
        let conn = self.store.conn();
        conn.execute(
            "UPDATE file_usage SET doc_id = doc_id || ':replaced:' || lower(hex(randomblob(6))),
                    removed = 1
             WHERE doc_id = ?1",
            [doc_id],
        )
        .and_then(|_| {
            conn.execute(
                "INSERT INTO file_usage (doc_id, period, hash) VALUES (?1, ?2, ?3)",
                kairo_store::rusqlite::params![doc_id, period, hash],
            )
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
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

    /// Removing a document: an unused one gives its slot back; a used one keeps counting.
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
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    /// Mark documents as used: they were shown in results or an answer, or opened.
    pub fn mark_used<'a>(&self, doc_ids: impl IntoIterator<Item = &'a str>) {
        if self.entitlements.files_per_month.is_none() {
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

    /// This period's allowance, or `None` when the plan has no limit.
    pub fn usage(&self) -> Result<Option<Usage>, String> {
        let Some((start, resets, limit)) = self.period_now() else {
            return Ok(None);
        };
        let waiting = self
            .store
            .conn()
            .query_row(
                "SELECT count(*) FROM documents WHERE status = 'name_only' AND skip_reason = ?1",
                [WAITING_REASON],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())? as u32;
        Ok(Some(Usage {
            limit,
            used: self.period_count(&start)?,
            waiting,
            period_start: start,
            resets,
        }))
    }

    /// For the remove-folder dialog: of this period's counted files in `source_id`, how many
    /// were used (they keep counting after removal) and how many weren't (refunded).
    pub fn folder_slots(&self, source_id: &str) -> Result<(u32, u32), String> {
        let Some((start, _, _)) = self.period_now() else {
            return Ok((0, 0));
        };
        self.store
            .conn()
            .query_row(
                "SELECT coalesce(sum(u.used = 1), 0), coalesce(sum(u.used = 0), 0)
                 FROM file_usage u JOIN documents d ON d.id = u.doc_id
                 WHERE d.source_id = ?1 AND u.period = ?2",
                [source_id, start.as_str()],
                |r| Ok((r.get::<_, i64>(0)? as u32, r.get::<_, i64>(1)? as u32)),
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

    fn starter(anchor: &str) -> Entitlements {
        let (f, n) = plan::plan_defaults("starter");
        Entitlements {
            plan: "starter".into(),
            features: f.iter().map(|s| s.to_string()).collect(),
            files_per_month: n,
            anchor: Some(anchor.into()),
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

    #[test]
    fn gates_follow_the_plan() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::open(dir.path()).unwrap();
        assert!(app.check_ask(false).is_ok(), "dev builds are unrestricted");
        app.set_entitlements(starter(&crate::license::today()));
        assert_eq!(app.rerank_top, 0, "instant search never reranks");
        assert_eq!(app.check_ask(true).unwrap_err(), NEEDS_PLUS_ASK);
        assert_eq!(
            app.check_query_language("बजट").unwrap_err(),
            NEEDS_PLUS_LANG
        );
        assert!(app.check_query_language("budget").is_ok());
        let (f, n) = plan::plan_defaults("plus");
        app.set_entitlements(Entitlements {
            plan: "plus".into(),
            features: f.iter().map(|s| s.to_string()).collect(),
            files_per_month: n,
            anchor: None,
        });
        assert_eq!(app.rerank_top, 0, "instant search never reranks");
        assert!(app.entitlements().has(plan::RANKING));
        assert!(app.check_ask(true).is_ok());
        assert_eq!(app.check_ask(false).unwrap_err(), NEEDS_PRO_LOCAL);
        assert!(app.check_query_language("बजट").is_ok());
    }

    #[test]
    fn allowance_waits_refunds_unused_and_keeps_used() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        let mut e = starter(&crate::license::today());
        e.files_per_month = Some(2);
        app.set_entitlements(e);
        write(docs.path(), "old.txt", "oldest notes about the lease", 300);
        write(docs.path(), "mid.txt", "middle notes about the budget", 200);
        write(
            docs.path(),
            "new.txt",
            "newest notes about the invoice",
            100,
        );

        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.waiting), (2, 1), "{rep:?}");
        let u = app.usage().unwrap().unwrap();
        assert_eq!((u.used, u.waiting, u.remaining()), (2, 1, 0));
        // The two newest were read; the oldest waits, searchable by name.
        let src = crate::pipeline::source_id_for(&crate::app::clean_path(docs.path()).unwrap());
        let waiting = app.store.not_fully_indexed(&src, 10).unwrap();
        assert_eq!(waiting.len(), 1);
        assert!(waiting[0].path.ends_with("old.txt"));
        assert_eq!(waiting[0].skip_reason.as_deref(), Some(WAITING_REASON));

        // Re-indexing changes nothing and charges nothing.
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.waiting), (0, 1));
        assert_eq!(app.usage().unwrap().unwrap().used, 2);

        // "new.txt" is used (shown in results); "mid.txt" is not.
        let new_id = app
            .store
            .documents_for_source(&src)
            .unwrap()
            .into_iter()
            .find(|(_, p)| p.ends_with("new.txt"))
            .unwrap()
            .0;
        app.mark_used([new_id.as_str()]);
        // Delete both from disk: the unused one refunds its slot, the used one doesn't.
        std::fs::remove_file(docs.path().join("new.txt")).unwrap();
        std::fs::remove_file(docs.path().join("mid.txt")).unwrap();
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            rep.parsed, 1,
            "the refunded slot reads the waiting file: {rep:?}"
        );
        let u = app.usage().unwrap().unwrap();
        assert_eq!((u.used, u.waiting), (2, 0), "used file still counts");

        // Removing the folder: nothing used → slot refunded; the used one stays counted.
        assert_eq!(app.folder_slots(&src).unwrap(), (0, 1));
        app.remove_source(&src).unwrap();
        assert_eq!(app.usage().unwrap().unwrap().used, 1);
    }

    #[test]
    fn starter_leaves_hindi_and_gujarati_out_and_upgrade_reads_them() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(starter(&crate::license::today()));
        write(
            docs.path(),
            "hi.txt",
            "बैठक में बजट पर चर्चा हुई और निर्णय लिया गया।",
            10,
        );
        write(
            docs.path(),
            "en.txt",
            "The budget meeting decided the plan.",
            10,
        );
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.language_locked, 1, "{rep:?}");
        let u = app.usage().unwrap().unwrap();
        assert_eq!(u.used, 1, "the Hindi-only file doesn't count");
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            rep.parsed, 0,
            "a locked file isn't re-read every time: {rep:?}"
        );

        let (f, n) = plan::plan_defaults("plus");
        app.set_entitlements(Entitlements {
            plan: "plus".into(),
            features: f.iter().map(|s| s.to_string()).collect(),
            files_per_month: n,
            anchor: Some(crate::license::today()),
        });
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.language_locked, 0);
        assert!(rep.parsed >= 1, "upgrade re-reads the folder: {rep:?}");
        let hits = app
            .search_mode("बजट", 5, crate::search::Mode::Keyword)
            .unwrap();
        assert!(hits.iter().any(|h| h.path.ends_with("hi.txt")));
    }

    const LEASE: &str = "The tenant shall pay rent of fifty thousand rupees on the first day of every month to the landlord at the registered office, and the lease runs for three years from signing.";
    const INVOICE: &str = "Invoice number forty two for consulting services delivered in October, payable within thirty days by bank transfer to the account given below, including goods and services tax.";

    fn doc_id(app: &App, docs: &std::path::Path, name: &str) -> String {
        let src = crate::pipeline::source_id_for(&crate::app::clean_path(docs).unwrap());
        app.store
            .documents_for_source(&src)
            .unwrap()
            .into_iter()
            .find(|(_, p)| p.ends_with(name))
            .unwrap()
            .0
    }

    fn age_charges(app: &App) {
        app.store
            .conn()
            .execute("UPDATE file_usage SET period = '2000-01-01'", [])
            .unwrap();
    }

    #[test]
    fn charges_under_a_clock_set_ahead_still_count() {
        let data = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(starter(&crate::license::today()));
        app.charge("doc-future", "2099-01-01", b"h").unwrap();
        assert_eq!(app.usage().unwrap().unwrap().used, 1);
    }

    #[test]
    fn new_content_at_an_old_path_counts_again_but_edits_dont() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(starter(&crate::license::today()));
        write(docs.path(), "a.txt", LEASE, 300);
        write(docs.path(), "b.txt", LEASE, 300);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(app.usage().unwrap().unwrap().used, 2);
        age_charges(&app); // both were read in an earlier period
        // a.txt: a small edit. b.txt: overwritten with a different document.
        write(
            docs.path(),
            "a.txt",
            &format!("{LEASE} Signed in Pune."),
            10,
        );
        write(docs.path(), "b.txt", INVOICE, 10);
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.parsed, 2, "{rep:?}");
        assert_eq!(
            app.usage().unwrap().unwrap().used,
            1,
            "only the replaced file counts"
        );
    }

    #[test]
    fn removed_files_added_back_count_only_if_different() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(starter(&crate::license::today()));
        write(docs.path(), "same.txt", LEASE, 300);
        write(docs.path(), "swap.txt", LEASE, 300);
        app.index_folder(docs.path(), 1).unwrap();
        let ids = [
            doc_id(&app, docs.path(), "same.txt"),
            doc_id(&app, docs.path(), "swap.txt"),
        ];
        app.mark_used(ids.iter().map(String::as_str)); // used: removal keeps them counted
        age_charges(&app);
        let src = crate::pipeline::source_id_for(&crate::app::clean_path(docs.path()).unwrap());
        app.remove_source(&src).unwrap();
        assert_eq!(
            app.usage().unwrap().unwrap().used,
            0,
            "charged in an earlier period"
        );
        write(docs.path(), "swap.txt", INVOICE, 10);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            app.usage().unwrap().unwrap().used,
            1,
            "the swapped file counts, the same one doesn't"
        );
    }

    #[test]
    fn a_removed_folder_added_back_with_no_slots_left_is_read_again() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        let mut e = starter(&crate::license::today());
        e.files_per_month = Some(2);
        app.set_entitlements(e);
        write(docs.path(), "a.txt", LEASE, 300);
        write(docs.path(), "b.txt", INVOICE, 200);
        app.index_folder(docs.path(), 1).unwrap();
        let ids = [
            doc_id(&app, docs.path(), "a.txt"),
            doc_id(&app, docs.path(), "b.txt"),
        ];
        app.mark_used(ids.iter().map(String::as_str));
        let src = crate::pipeline::source_id_for(&crate::app::clean_path(docs.path()).unwrap());
        app.remove_source(&src).unwrap();
        assert_eq!(
            app.usage().unwrap().unwrap().used,
            2,
            "used files still count"
        );
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            (rep.parsed, rep.waiting),
            (2, 0),
            "the same files read again: {rep:?}"
        );
        assert_eq!(
            app.usage().unwrap().unwrap().used,
            2,
            "and not counted twice"
        );
    }

    #[test]
    fn replacing_a_searched_file_in_the_same_month_counts_but_unsearched_edits_dont() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(starter(&crate::license::today()));
        write(docs.path(), "searched.txt", LEASE, 300);
        write(docs.path(), "fresh.txt", LEASE, 300);
        app.index_folder(docs.path(), 1).unwrap();
        app.mark_used([doc_id(&app, docs.path(), "searched.txt").as_str()]);
        write(docs.path(), "searched.txt", INVOICE, 10);
        write(docs.path(), "fresh.txt", INVOICE, 10);
        app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(
            app.usage().unwrap().unwrap().used,
            3,
            "the searched file's replacement takes a second slot; the unsearched one doesn't"
        );
    }

    #[test]
    fn failed_and_empty_files_take_no_slots() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        let mut e = starter(&crate::license::today());
        e.files_per_month = Some(1);
        app.set_entitlements(e);
        write(docs.path(), "broken.docx", "not really a docx", 10);
        write(docs.path(), "empty.txt", "", 20);
        write(docs.path(), "old.txt", LEASE, 300);
        // Each unreadable or empty file is tried once with a slot and doesn't count; then the
        // waiting file is read. A failed file never holds the slot again.
        for _ in 0..3 {
            app.index_folder(docs.path(), 1).unwrap();
        }
        let u = app.usage().unwrap().unwrap();
        assert_eq!((u.used, u.waiting), (1, 0));
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.waiting), (0, 0), "{rep:?}");
    }

    #[test]
    fn upgrade_rereads_only_files_with_passages_left_out() {
        let data = tempfile::tempdir().unwrap();
        let docs = tempfile::tempdir().unwrap();
        let mut app = App::open(data.path()).unwrap();
        app.set_entitlements(starter(&crate::license::today()));
        let mixed = format!(
            "{LEASE}\n\n{}",
            "बैठक में बजट पर चर्चा हुई और निर्णय लिया गया। ".repeat(40)
        );
        write(docs.path(), "mixed.txt", &mixed, 10);
        write(docs.path(), "en.txt", INVOICE, 10);
        app.index_folder(docs.path(), 1).unwrap();
        let (f, n) = plan::plan_defaults("plus");
        app.set_entitlements(Entitlements {
            plan: "plus".into(),
            features: f.iter().map(|s| s.to_string()).collect(),
            files_per_month: n,
            anchor: Some(crate::license::today()),
        });
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!((rep.parsed, rep.unchanged), (1, 1), "{rep:?}");
        let rep = app.index_folder(docs.path(), 1).unwrap();
        assert_eq!(rep.parsed, 0, "once: {rep:?}");
    }
}
