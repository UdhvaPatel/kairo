//! `kairo-license dashboard`: the founder's view (new_feature.md §9, ADR-0022).
//!
//! Joins the local ledger (who has which key) with the usage service (installations and
//! opt-in weekly counts) and writes one private HTML page, by default next to the ledger in
//! %USERPROFILE%\.kairo. Nothing is uploaded anywhere.
//!
//! Usage data needs `KAIRO_SUPABASE_URL` (https://<project>.supabase.co) and
//! `KAIRO_SUPABASE_SERVICE_KEY` (the project's service-role key: secret, read from the
//! environment only, never stored). Without them the page shows the ledger alone.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// One issued key, from the ledger.
#[derive(Debug, Clone)]
pub struct Key {
    pub id: String,
    pub licensee: String,
    pub plan: String,
    pub expires: Option<String>,
    pub revoked: bool,
}

/// An installation that reported its activation.
#[derive(Debug, Clone)]
pub struct Install {
    pub install_id: String,
    pub licence_id: String,
    pub version: String,
    /// `YYYY-MM-DD` (the date part of the service's timestamp).
    pub last_seen: String,
}

/// Installations and their weekly counts, from the usage service.
pub type Usage = (Vec<Install>, Vec<Week>);

/// One opted-in weekly report.
#[derive(Debug, Clone)]
pub struct Week {
    pub install_id: String,
    /// The key the week was reported under (weeks before an upgrade stay with the old key).
    pub licence_id: String,
    pub week: String,
    pub counts: BTreeMap<String, u64>,
}

pub const COUNTER_LABELS: &[(&str, &str)] = &[
    ("searches", "Searches"),
    ("asks_cloud", "Questions (Cloud AI)"),
    ("asks_local", "Questions (on this computer)"),
    ("opens", "Files opened in the viewer"),
    ("files_read", "New files read"),
    ("ktokens_read", "Text read (thousand tokens)"),
    ("limit_reached", "Weeks at the monthly limit"),
    ("engine_downloads", "Engine downloads"),
];

fn days(date: &str) -> i64 {
    kairo_core::plan::days_from_date(date).unwrap_or(0)
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Parse the service's rows (PostgREST JSON arrays).
pub fn parse_installs(v: &Value) -> Vec<Install> {
    v.as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| Install {
                    install_id: r["install_id"].as_str().unwrap_or_default().into(),
                    licence_id: r["licence_id"].as_str().unwrap_or_default().into(),
                    version: r["version"].as_str().unwrap_or_default().into(),
                    last_seen: r["last_seen"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(10)
                        .collect(),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_weeks(v: &Value) -> Vec<Week> {
    v.as_array()
        .map(|rows| {
            rows.iter()
                .map(|r| Week {
                    install_id: r["install_id"].as_str().unwrap_or_default().into(),
                    licence_id: r["licence_id"].as_str().unwrap_or_default().into(),
                    week: r["week"].as_str().unwrap_or_default().into(),
                    counts: r["counts"]
                        .as_object()
                        .map(|m| {
                            m.iter()
                                .filter_map(|(k, v)| v.as_u64().map(|n| (k.clone(), n)))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Read installations and the last eight weeks of counts from the usage service.
pub fn fetch(today: &str) -> Result<Option<Usage>, String> {
    let (Ok(base), Ok(key)) = (
        std::env::var("KAIRO_SUPABASE_URL"),
        std::env::var("KAIRO_SUPABASE_SERVICE_KEY"),
    ) else {
        return Ok(None);
    };
    // The project URL; tolerate the report URL (.../rest/v1/rpc/report) pasted here too.
    let base = base.trim();
    let base = base
        .split("/rest/")
        .next()
        .unwrap_or(base)
        .trim_end_matches('/');
    if key.trim().is_empty() {
        return Ok(None);
    }
    if !base.starts_with("https://") {
        return Err("KAIRO_SUPABASE_URL must start with https://".into());
    }
    let get = |path: &str| -> Result<Value, String> {
        let mut req = ureq::get(&format!("{base}/rest/v1/{path}"))
            .header("apikey", key.trim())
            .header("Accept", "application/json");
        // Newer keys (sb_secret_…) go on `apikey` only; a legacy service_role JWT also as bearer.
        if kairo_core::telemetry::is_jwt(key.trim()) {
            req = req.header("Authorization", &format!("Bearer {}", key.trim()));
        }
        let mut resp = req.call().map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403) => "the usage service refused the key (401). Set \
                KAIRO_SUPABASE_SERVICE_KEY to the project's secret key (sb_secret_...), not the \
                publishable key or a password"
                .to_string(),
            e => format!("usage service: {e}"),
        })?;
        let text = resp
            .body_mut()
            .with_config()
            .limit(32 << 20)
            .read_to_string()
            .map_err(|e| format!("usage service: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("usage service: {e}"))
    };
    // The service returns at most 1,000 rows per request: read page by page.
    const PAGE: usize = 1000;
    let all = |path: &str| -> Result<Value, String> {
        let mut rows = Vec::new();
        loop {
            let page = get(&format!("{path}&limit={PAGE}&offset={}", rows.len()))?;
            let got = page.as_array().cloned().unwrap_or_default();
            let n = got.len();
            rows.extend(got);
            if n < PAGE {
                return Ok(Value::Array(rows));
            }
        }
    };
    let since = kairo_core::plan::date_from_days(days(today) - 7 * 8);
    let installs = parse_installs(&all(
        "installs?select=install_id,licence_id,version,last_seen&order=install_id",
    )?);
    let weeks = parse_weeks(&all(&format!(
        "usage_weekly?select=install_id,licence_id,week,counts&week=gte.{since}&order=install_id,week"
    ))?);
    Ok(Some((installs, weeks)))
}

/// Short text summary for the terminal.
pub fn summary(keys: &[Key], usage: Option<&Usage>, today: &str) -> String {
    let active = keys
        .iter()
        .filter(|k| !k.revoked && k.expires.as_deref().is_none_or(|e| e >= today))
        .count();
    let mut s = format!("{} keys issued, {active} active\n", keys.len());
    match usage {
        Some((installs, weeks)) => {
            let t = days(today);
            let a7 = installs
                .iter()
                .filter(|i| t - days(&i.last_seen) <= 7)
                .count();
            let a30 = installs
                .iter()
                .filter(|i| t - days(&i.last_seen) <= 30)
                .count();
            let sharing: std::collections::HashSet<&str> =
                weeks.iter().map(|w| w.install_id.as_str()).collect();
            s.push_str(&format!(
                "{} installations ({a7} seen in 7 days, {a30} in 30), {} share weekly counts\n",
                installs.len(),
                sharing.len()
            ));
        }
        None => s.push_str(
            "usage service not connected (set KAIRO_SUPABASE_URL and KAIRO_SUPABASE_SERVICE_KEY)\n",
        ),
    }
    s
}

/// The dashboard page: self-contained HTML, no external resources.
pub fn html(keys: &[Key], usage: Option<&Usage>, today: &str) -> String {
    let t = days(today);
    let empty = (Vec::new(), Vec::new());
    let (installs, weeks) = usage.unwrap_or(&empty);
    let by_lic: HashMap<&str, Vec<&Install>> = installs.iter().fold(HashMap::new(), |mut m, i| {
        m.entry(i.licence_id.as_str()).or_default().push(i);
        m
    });
    let lic_of: HashMap<&str, &str> = installs
        .iter()
        .map(|i| (i.install_id.as_str(), i.licence_id.as_str()))
        .collect();
    // Last four weeks' totals, per licence and overall.
    let four = kairo_core::plan::date_from_days(t - 28);
    let mut per_lic: HashMap<&str, BTreeMap<String, u64>> = HashMap::new();
    let mut total: BTreeMap<String, u64> = BTreeMap::new();
    for w in weeks.iter().filter(|w| w.week >= four) {
        let lic = if w.licence_id.is_empty() {
            lic_of.get(w.install_id.as_str()).copied().unwrap_or("?")
        } else {
            w.licence_id.as_str()
        };
        let e = per_lic.entry(lic).or_default();
        for (k, n) in &w.counts {
            *e.entry(k.clone()).or_default() += n;
            *total.entry(k.clone()).or_default() += n;
        }
    }

    let active_key = |k: &Key| !k.revoked && k.expires.as_deref().is_none_or(|e| e >= today);
    let a7 = installs
        .iter()
        .filter(|i| t - days(&i.last_seen) <= 7)
        .count();
    let a30 = installs
        .iter()
        .filter(|i| t - days(&i.last_seen) <= 30)
        .count();
    let sharing = weeks
        .iter()
        .map(|w| w.install_id.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len();

    let mut h = String::new();
    h.push_str(r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Kairo · founder dashboard</title><style>
:root{--bg:#f7f5f0;--card:#fffefb;--ink:#111113;--muted:#66676c;--line:rgba(20,20,22,.1);--amber:#f2b33d;--amber-ink:#8a5a00;--warn:#b5541b;color-scheme:light dark}
@media (prefers-color-scheme:dark){:root{--bg:#111113;--card:#19191d;--ink:#edebe6;--muted:#8a8882;--line:rgba(255,255,255,.09);--amber-ink:#f2b33d;--warn:#e08a52}}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--ink);font:14px/1.5 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
main{max-width:1120px;margin:0 auto;padding:40px 28px 80px}h1{font:400 34px/1.1 "Sitka Display",Georgia,serif;margin:0 0 6px}h2{font:400 22px/1.2 "Sitka Display",Georgia,serif;margin:36px 0 12px}
.sub{color:var(--muted);margin:0 0 26px}.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:12px}
.tile{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:16px 18px}.tile b{display:block;font:400 32px/1.1 "Sitka Display",Georgia,serif;font-variant-numeric:tabular-nums}.tile span{color:var(--muted);font-size:12.5px}
table{width:100%;border-collapse:collapse;background:var(--card);border:1px solid var(--line);border-radius:14px;overflow:hidden}th,td{text-align:left;padding:9px 12px;border-bottom:1px solid var(--line);font-variant-numeric:tabular-nums}th{font-size:11px;letter-spacing:.08em;text-transform:uppercase;color:var(--muted);font-weight:600}tr:last-child td{border-bottom:0}
td.n,th.n{text-align:right}.tag{font-size:11px;font-weight:600;padding:2px 7px;border-radius:99px;background:rgba(242,179,61,.18);color:var(--amber-ink)}.warn{color:var(--warn)}.muted{color:var(--muted)}
.bar{display:flex;align-items:center;gap:10px}.bar i{display:block;height:8px;border-radius:99px;background:var(--amber);min-width:2px}.note{color:var(--muted);font-size:12.5px;margin-top:10px}
</style></head><body><main>"#);
    h.push_str(&format!(
        "<h1>Kairo</h1><p class=\"sub\">Founder dashboard · {} · private: generated on this computer from your ledger{}</p>",
        esc(today),
        if usage.is_some() {
            " and the usage service"
        } else {
            " only (usage service not connected)"
        }
    ));
    h.push_str("<div class=\"tiles\">");
    let tile = |h: &mut String, n: usize, label: &str| {
        h.push_str(&format!(
            "<div class=\"tile\"><b>{n}</b><span>{}</span></div>",
            esc(label)
        ))
    };
    tile(&mut h, keys.len(), "keys issued");
    tile(
        &mut h,
        keys.iter().filter(|k| active_key(k)).count(),
        "active keys",
    );
    if usage.is_some() {
        tile(&mut h, installs.len(), "installations");
        tile(&mut h, a7, "used in the last 7 days");
        tile(&mut h, a30, "used in the last 30 days");
        tile(&mut h, sharing, "share weekly counts");
    }
    h.push_str("</div>");

    // Keys by plan.
    let mut plans: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    for k in keys {
        let e = plans.entry(k.plan.as_str()).or_default();
        e.0 += 1;
        if active_key(k) {
            e.1 += 1;
        }
        if k.revoked {
            e.2 += 1;
        }
    }
    h.push_str("<h2>Keys by plan</h2><table><tr><th>Plan</th><th class=\"n\">Issued</th><th class=\"n\">Active</th><th class=\"n\">Revoked</th></tr>");
    for (p, (n, a, r)) in &plans {
        h.push_str(&format!(
            "<tr><td>{}</td><td class=\"n\">{n}</td><td class=\"n\">{a}</td><td class=\"n\">{r}</td></tr>",
            esc(kairo_core::plan::plan_name(p))
        ));
    }
    h.push_str("</table>");

    // Feature usage (opted-in installations).
    if usage.is_some() {
        h.push_str("<h2>Which features are used</h2><table><tr><th>Last 4 weeks, installations that share counts</th><th class=\"n\">Total</th></tr>");
        let max = total.values().copied().max().unwrap_or(0).max(1);
        for (k, label) in COUNTER_LABELS {
            let n = total.get(*k).copied().unwrap_or(0);
            let pct = (n * 100 / max).max(1);
            h.push_str(&format!(
                "<tr><td><div class=\"bar\"><i style=\"width:{pct}%\"></i>{}</div></td><td class=\"n\">{n}</td></tr>",
                esc(label)
            ));
        }
        h.push_str("</table><p class=\"note\">Only installations whose users turned on \"Share anonymous usage counts\". Counts, never content.</p>");
    }

    // Every key: who, plan, installations, last seen, usage.
    h.push_str("<h2>Every key</h2><table><tr><th>Issued to</th><th>Plan</th><th>Key</th><th>Expires</th><th class=\"n\">Installs</th><th>Last seen</th><th class=\"n\">Searches</th><th class=\"n\">Questions</th><th>Note</th></tr>");
    for k in keys {
        let ins = by_lic.get(k.id.as_str()).cloned().unwrap_or_default();
        let last = ins.iter().map(|i| i.last_seen.as_str()).max().unwrap_or("");
        let u = per_lic.get(k.id.as_str());
        let get = |c: &str| u.and_then(|m| m.get(c)).copied().unwrap_or(0);
        let mut notes = Vec::new();
        if k.revoked {
            notes.push("<span class=\"warn\">revoked</span>".to_string());
        } else if let Some(e) = &k.expires {
            let left = days(e) - t;
            if left < 0 {
                notes.push("<span class=\"muted\">expired</span>".to_string());
            } else if left <= 14 {
                notes.push(format!(
                    "<span class=\"warn\">expires in {left} days</span>"
                ));
            }
        }
        if get("limit_reached") > 0 {
            notes.push("<span class=\"tag\">at monthly limit · upgrade candidate</span>".into());
        }
        if ins.len() > 2 {
            notes.push(format!(
                "<span class=\"warn\">{} computers</span>",
                ins.len()
            ));
        }
        h.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td class=\"muted\">{}</td><td>{}</td><td class=\"n\">{}</td><td>{}</td><td class=\"n\">{}</td><td class=\"n\">{}</td><td>{}</td></tr>",
            esc(if k.licensee.is_empty() { "—" } else { &k.licensee }),
            esc(kairo_core::plan::plan_name(&k.plan)),
            esc(&k.id),
            esc(k.expires.as_deref().unwrap_or("never")),
            ins.len(),
            esc(if last.is_empty() { "—" } else { last }),
            get("searches"),
            get("asks_cloud") + get("asks_local"),
            notes.join(" ")
        ));
    }
    h.push_str("</table>");

    // Reports for keys that aren't in this ledger (another ledger, or forged reports).
    let known: std::collections::HashSet<&str> = keys.iter().map(|k| k.id.as_str()).collect();
    let unknown = installs
        .iter()
        .filter(|i| !known.contains(i.licence_id.as_str()))
        .count();
    if unknown > 0 {
        h.push_str(&format!(
            "<p class=\"note warn\">{unknown} installation(s) reported key ids that aren't in this ledger (keys issued elsewhere, or made-up reports). They are counted in the tiles above.</p>"
        ));
    }
    let versions: BTreeMap<&str, usize> = installs.iter().fold(BTreeMap::new(), |mut m, i| {
        *m.entry(i.version.as_str()).or_default() += 1;
        m
    });
    if !versions.is_empty() {
        let v: Vec<String> = versions
            .iter()
            .map(|(v, n)| format!("{} ({n})", esc(v)))
            .collect();
        h.push_str(&format!(
            "<p class=\"note\">App versions in use: {}.</p>",
            v.join(", ")
        ));
    }
    h.push_str("</main></body></html>\n");
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: &str, who: &str, plan: &str, expires: Option<&str>) -> Key {
        Key {
            id: id.into(),
            licensee: who.into(),
            plan: plan.into(),
            expires: expires.map(Into::into),
            revoked: false,
        }
    }

    #[test]
    fn joins_ledger_installs_and_counts() {
        let keys = vec![
            key(
                "lic_000000000001",
                "Priya <Shah>",
                "plus",
                Some("2026-12-05"),
            ),
            key("lic_000000000002", "Arjun", "starter", None),
        ];
        let installs = parse_installs(&serde_json::json!([
            {"install_id":"a","licence_id":"lic_000000000001","plan":"plus","version":"0.1.0","last_seen":"2026-11-29T10:00:00Z"},
            {"install_id":"b","licence_id":"lic_00000000000f","plan":"pro","version":"0.1.0","last_seen":"2026-10-01T10:00:00Z"}
        ]));
        let weeks = parse_weeks(&serde_json::json!([
            {"install_id":"a","licence_id":"lic_000000000001","week":"2026-11-23","counts":{"searches":40,"asks_cloud":3,"limit_reached":1}},
            {"install_id":"a","licence_id":"lic_000000000002","week":"2026-11-16","counts":{"searches":7}}
        ]));
        let usage = (installs, weeks);
        let page = html(&keys, Some(&usage), "2026-11-30");
        assert!(page.contains("Priya &lt;Shah&gt;"), "names are escaped");
        assert!(page.contains("expires in 5 days"));
        assert!(page.contains("upgrade candidate"));
        assert!(page.contains(">40<"));
        assert!(
            page.contains(">7<"),
            "weeks stay with the key they were reported under"
        );
        assert!(page.contains("1 installation(s) reported key ids that aren't in this ledger"));
        assert!(!page.contains("http"), "no external resources");
        let s = summary(&keys, Some(&usage), "2026-11-30");
        assert!(s.contains("2 keys issued, 2 active"));
        assert!(s.contains("2 installations (1 seen in 7 days, 1 in 30), 1 share weekly counts"));
    }

    #[test]
    fn works_without_the_usage_service() {
        let keys = vec![key("lic_000000000001", "", "pro", Some("2026-01-01"))];
        let page = html(&keys, None, "2026-11-30");
        assert!(page.contains("usage service not connected"));
        assert!(page.contains("expired"));
        assert!(summary(&keys, None, "2026-11-30").contains("1 keys issued, 0 active"));
    }
}
