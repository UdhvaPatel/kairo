//! Usage reporting (new_feature.md §9.2, ADR-0022). Counts only: never content, file names,
//! questions or answers.
//!
//! - **Activation:** once per licence key on this computer, Kairo reports that the key is in
//!   use. The report holds a random install id, the key's id, the plan and the app version.
//!   This is how the founder sees how many installations each key has.
//! - **Weekly counts:** only if the user turns on "Share anonymous usage counts" (off by
//!   default). Counters are kept locally per week (Monday to Sunday); a finished week is sent
//!   once. Turning sharing off deletes anything not yet sent.
//!
//! Everything goes through the egress gateway to one compiled-in host
//! (`KAIRO_TELEMETRY_URL`, the Supabase `report` function; `KAIRO_TELEMETRY_KEY`, its public
//! anon key). It is written to the privacy ledger (channel `usage-report`) and blocked by
//! Offline mode. Builds without those settings send nothing at all.

use crate::app::App;
use crate::plan;
use serde_json::{Value, json};

/// Settings keys (in the encrypted database).
const SHARE: &str = "share_usage";
const INSTALL_ID: &str = "install_id";
const ACTIVATED: &str = "activation_reported";
const COUNTS: &str = "usage_counts";
const PENDING: &str = "usage_pending";
/// Finished weeks kept while offline; older ones are dropped.
const MAX_PENDING: usize = 8;

/// The counters a weekly report may contain (the server keeps exactly these).
pub const COUNTERS: &[&str] = &[
    "searches",
    "asks_cloud",
    "asks_local",
    "opens",
    "files_read",
    "ktokens_read",
    "limit_reached",
    "engine_downloads",
];

/// The compiled-in report endpoint and its public key, if this build has them.
pub fn config() -> Option<(&'static str, &'static str)> {
    match (
        option_env!("KAIRO_TELEMETRY_URL"),
        option_env!("KAIRO_TELEMETRY_KEY"),
    ) {
        (Some(u), Some(k)) if u.starts_with("https://") && !k.is_empty() => Some((u, k)),
        _ => None,
    }
}

/// The host of the report endpoint (the gateway's only allowed host for reports).
pub fn host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@') && !host.contains(':')).then(|| host.to_lowercase())
}

/// Monday of the week containing `date` (`YYYY-MM-DD`): the week's key.
pub fn week_of(date: &str) -> Option<String> {
    let d = plan::days_from_date(date)?;
    // 1970-01-01 was a Thursday: day 0 → weekday 3 (Monday = 0).
    let weekday = (d + 3).rem_euclid(7);
    Some(plan::date_from_days(d - weekday))
}

/// One report ready to send, and how to mark it sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub id: String,
    pub body: Value,
}

impl App {
    pub fn share_usage(&self) -> bool {
        self.store.setting(SHARE).ok().flatten().as_deref() == Some("on")
    }

    /// Turn weekly counts on or off. Off deletes counts not yet sent.
    pub fn set_share_usage(&self, on: bool) -> Result<(), String> {
        if on {
            self.store.set_setting(SHARE, "on")
        } else {
            self.store
                .conn()
                .execute(
                    "DELETE FROM settings WHERE key IN (?1, ?2, ?3)",
                    [SHARE, COUNTS, PENDING],
                )
                .map(|_| ())
                .map_err(Into::into)
        }
        .map_err(|e: kairo_store::Error| e.to_string())
    }

    /// A random id for this installation (not derived from anything about the user).
    pub fn install_id(&self) -> Result<String, String> {
        if let Some(id) = self.store.setting(INSTALL_ID).map_err(|e| e.to_string())? {
            return Ok(id);
        }
        let mut b = [0u8; 16];
        getrandom::fill(&mut b).map_err(|e| e.to_string())?;
        let id: String = b.iter().map(|x| format!("{x:02x}")).collect();
        self.store
            .set_setting(INSTALL_ID, &id)
            .map_err(|e| e.to_string())?;
        Ok(id)
    }

    /// The current week's counters: `(week, counts)`. A finished week moves to the pending
    /// list first.
    fn current_counts(&self) -> (String, serde_json::Map<String, Value>) {
        let week = week_of(&self.license_today()).unwrap_or_default();
        let stored: Value = self
            .store
            .setting(COUNTS)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let counts = stored["counts"].as_object().cloned().unwrap_or_default();
        match stored["week"].as_str() {
            Some(w) if w == week => (week, counts),
            // A week later than today (counted while the clock was wrong): dropped, never sent.
            Some(old) if old > week.as_str() => {
                let _ = self
                    .store
                    .set_setting(COUNTS, &json!({ "week": week, "counts": {} }).to_string());
                (week, serde_json::Map::new())
            }
            Some(old) if !counts.is_empty() => {
                // Move the finished week to pending exactly once: the current week starts
                // empty right away, so later calls don't queue the old week again.
                let mut pending = self.pending();
                if !pending.iter().any(|w| w["week"].as_str() == Some(old)) {
                    pending.push(json!({ "week": old, "counts": counts }));
                }
                let skip = pending.len().saturating_sub(MAX_PENDING);
                let pending: Vec<Value> = pending.into_iter().skip(skip).collect();
                let _ = self
                    .store
                    .set_setting(PENDING, &Value::Array(pending).to_string());
                let _ = self
                    .store
                    .set_setting(COUNTS, &json!({ "week": week, "counts": {} }).to_string());
                (week, serde_json::Map::new())
            }
            _ => (week, serde_json::Map::new()),
        }
    }

    fn pending(&self) -> Vec<Value> {
        self.store
            .setting(PENDING)
            .ok()
            .flatten()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
    }

    /// Add `n` to a counter, only while sharing is on (nothing is collected otherwise).
    pub fn count(&self, name: &str, n: u64) {
        if n == 0 || !COUNTERS.contains(&name) || !self.share_usage() {
            return;
        }
        let (week, mut counts) = self.current_counts();
        let old = counts.get(name).and_then(Value::as_u64).unwrap_or(0);
        // "limit_reached" is a yes/no for the week, not a running total.
        let v = if name == "limit_reached" {
            old.max(n.min(1))
        } else {
            old + n
        };
        counts.insert(name.to_string(), json!(v));
        let _ = self.store.set_setting(
            COUNTS,
            &json!({ "week": week, "counts": counts }).to_string(),
        );
    }

    fn report_base(&self, kind: &str) -> Option<serde_json::Map<String, Value>> {
        let crate::license::Check::Active(l) = self.license_status() else {
            return None;
        };
        let mut m = serde_json::Map::new();
        m.insert("kind".into(), json!(kind));
        m.insert("install".into(), json!(self.install_id().ok()?));
        m.insert("licence".into(), json!(l.id));
        m.insert("plan".into(), json!(l.plan));
        m.insert("version".into(), json!(env!("CARGO_PKG_VERSION")));
        Some(m)
    }

    /// What a weekly report from this computer looks like, with this week's counts so far
    /// (shown in Privacy before the user turns sharing on).
    pub fn usage_preview(&self) -> Value {
        let (week, counts) = self.current_counts();
        let mut m = self.report_base("weekly").unwrap_or_default();
        m.insert("week".into(), json!(week));
        let mut c = serde_json::Map::new();
        for k in COUNTERS {
            c.insert((*k).into(), counts.get(*k).cloned().unwrap_or(json!(0)));
        }
        m.insert("counts".into(), Value::Object(c));
        Value::Object(m)
    }

    /// Reports due now: the activation (once per key) and finished weeks (if sharing).
    pub fn due_reports(&self) -> Vec<Report> {
        if config().is_none() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(base) = self.report_base("activation") {
            let lic = base["licence"].as_str().unwrap_or_default().to_string();
            if self.store.setting(ACTIVATED).ok().flatten().as_deref() != Some(lic.as_str()) {
                out.push(Report {
                    id: format!("activation:{lic}"),
                    body: json!({ "payload": base }),
                });
            }
        }
        if self.share_usage() {
            let _ = self.current_counts(); // moves a finished week to pending
            for w in self.pending() {
                let Some(mut base) = self.report_base("weekly") else {
                    break;
                };
                let week = w["week"].as_str().unwrap_or_default().to_string();
                base.insert("week".into(), json!(week));
                base.insert("counts".into(), w["counts"].clone());
                out.push(Report {
                    id: format!("week:{week}"),
                    body: json!({ "payload": base }),
                });
            }
        }
        out
    }

    /// Record that a report arrived.
    pub fn report_sent(&self, id: &str) {
        if let Some(lic) = id.strip_prefix("activation:") {
            let _ = self.store.set_setting(ACTIVATED, lic);
        } else if let Some(week) = id.strip_prefix("week:") {
            let rest: Vec<Value> = self
                .pending()
                .into_iter()
                .filter(|w| w["week"].as_str() != Some(week))
                .collect();
            let _ = self
                .store
                .set_setting(PENDING, &Value::Array(rest).to_string());
        }
    }
}

/// A legacy Supabase key (a JWT: three base64url parts), as opposed to the newer
/// `sb_publishable_…` / `sb_secret_…` keys, which must not be sent as bearer tokens.
pub fn is_jwt(key: &str) -> bool {
    key.starts_with("eyJ") && key.matches('.').count() == 2
}

/// Why a report wasn't delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// The service refused this report as invalid (400/422): sending it again won't help.
    Rejected(String),
    /// Offline, network trouble or a server error: try again at the next pass.
    Later(String),
}

/// Send one report through `gw` (a gateway allowing only the report host).
pub fn send(gw: &kairo_egress::Gateway, r: &Report) -> Result<(), SendError> {
    let (url, key) = config()
        .ok_or_else(|| SendError::Later("usage reporting isn't set up in this build".into()))?;
    let bearer = format!("Bearer {key}");
    // Supabase's newer keys (sb_publishable_…) go on `apikey` only; the legacy anon key is
    // a JWT and is also sent as a bearer token.
    let mut headers = vec![("apikey", key)];
    if is_jwt(key) {
        headers.push(("Authorization", bearer.as_str()));
    }
    let purpose = if r.id.starts_with("activation:") {
        "licence activation (install id, key id, plan, version)"
    } else {
        "weekly usage counts (opted in)"
    };
    gw.post_report(url, &headers, &r.body, purpose)
        .map(|_| ())
        .map_err(|e| match e {
            // The report function's own validation refusal (PostgREST answers 400 or 422).
            // Key, path, rate-limit and timeout problems (401, 403, 404, 408, 429, …) are the
            // service's, not the report's: kept and retried.
            kairo_egress::Error::Status { status, .. } if status == 400 || status == 422 => {
                SendError::Rejected(e.to_string())
            }
            other => SendError::Later(other.to_string()),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_legacy_keys_are_bearer_tokens() {
        assert!(is_jwt("eyJhbGciOiJIUzI1NiJ9.eyJyb2xlIjoiYW5vbiJ9.c2ln"));
        assert!(!is_jwt("sb_publishable_abc123"));
        assert!(!is_jwt("sb_secret_abc123"));
    }

    #[test]
    fn weeks_start_on_monday() {
        assert_eq!(week_of("2026-11-30").unwrap(), "2026-11-30"); // a Monday
        assert_eq!(week_of("2026-12-06").unwrap(), "2026-11-30"); // Sunday
        assert_eq!(week_of("2026-12-07").unwrap(), "2026-12-07");
        assert_eq!(week_of("1970-01-01").unwrap(), "1969-12-29");
    }

    #[test]
    fn report_host_is_parsed_strictly() {
        assert_eq!(
            host("https://abc.supabase.co/rest/v1/rpc/report").as_deref(),
            Some("abc.supabase.co")
        );
        assert_eq!(host("http://abc.supabase.co/x"), None);
        assert_eq!(host("https://user@evil.example/x"), None);
        assert_eq!(host("https://abc.supabase.co:8443/x"), None);
    }

    #[test]
    fn counts_only_while_sharing_and_off_deletes_them() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();
        app.count("searches", 3);
        assert_eq!(
            app.usage_preview()["counts"]["searches"],
            0,
            "off by default"
        );
        app.set_share_usage(true).unwrap();
        app.count("searches", 3);
        app.count("opens", 1);
        app.count("not_a_counter", 9);
        let p = app.usage_preview();
        assert_eq!(p["counts"]["searches"], 3);
        assert_eq!(p["counts"]["opens"], 1);
        assert!(p["counts"].get("not_a_counter").is_none());
        // Nothing but counters, the week and the ids: no paths, names or text.
        let keys: Vec<&String> = p.as_object().unwrap().keys().collect();
        assert!(
            keys.iter().all(|k| [
                "kind", "install", "licence", "plan", "version", "week", "counts"
            ]
            .contains(&k.as_str())),
            "{keys:?}"
        );
        app.set_share_usage(false).unwrap();
        assert_eq!(app.usage_preview()["counts"]["searches"], 0);
    }

    #[test]
    fn a_finished_week_becomes_one_pending_report() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();
        app.set_share_usage(true).unwrap();
        app.store
            .set_setting(COUNTS, r#"{"week":"2000-01-03","counts":{"searches":5}}"#)
            .unwrap();
        app.count("opens", 1); // this week: the old week moves to pending
        let pending = app.pending();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0]["week"], "2000-01-03");
        // Checking again (a report pass, the Privacy page) doesn't queue it twice.
        let _ = app.usage_preview();
        let _ = app.due_reports();
        assert_eq!(app.pending().len(), 1);
        app.report_sent("week:2000-01-03");
        assert!(app.pending().is_empty());
        let _ = app.usage_preview();
        assert!(app.pending().is_empty(), "a sent week never comes back");
        // A week "from the future" (clock was ahead, then fixed) is dropped, not queued.
        app.store
            .set_setting(COUNTS, r#"{"week":"2999-01-07","counts":{"searches":5}}"#)
            .unwrap();
        let _ = app.usage_preview();
        assert!(app.pending().is_empty());
        // The file limit is a yes/no per week.
        app.count("limit_reached", 1);
        app.count("limit_reached", 1);
        assert_eq!(app.usage_preview()["counts"]["limit_reached"], 1);
        // Without an endpoint compiled in, nothing is ever due.
        if config().is_none() {
            assert!(app.due_reports().is_empty());
        }
    }

    #[test]
    fn install_id_is_random_and_stable() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();
        let id = app.install_id().unwrap();
        assert_eq!(id.len(), 32);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(app.install_id().unwrap(), id);
    }
}
