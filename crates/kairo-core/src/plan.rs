//! Plans and what they include (new_feature.md §2–§4, ADR-0019, ADR-0023): Starter, Plus and
//! Pro, the features each unlocks, and the monthly limit (measured in tokens of text read;
//! people see it as a percentage and "about N pages").
//!
//! The licence key carries the plan, its features and its allowance under the signature, so a
//! custom deal needs no app update. Version-1 keys get their plan's defaults.

use std::collections::BTreeSet;

/// Feature ids (stable: they appear in signed licence keys).
pub const INSTANT: &str = "instant";
pub const MEANING: &str = "meaning";
pub const VIEWER: &str = "viewer";
pub const MULTILINGUAL: &str = "multilingual";
pub const RANKING: &str = "ranking";
pub const ASK_CLOUD: &str = "ask_cloud";
pub const VERIFY: &str = "verify";
pub const LOCAL_AI: &str = "local_ai";
pub const ADVANCED: &str = "advanced";
pub const ALL_FEATURES: &[&str] = &[
    INSTANT,
    MEANING,
    VIEWER,
    MULTILINGUAL,
    RANKING,
    ASK_CLOUD,
    VERIFY,
    LOCAL_AI,
    ADVANCED,
];

/// Length of one allowance period, counted from the licence's issue date.
pub const PERIOD_DAYS: i64 = 30;

/// Tokens in a typical page of text (~3,000 characters at the chunker's 4 characters per token):
/// for showing limits as pages. Display only; nothing is charged by pages.
pub const PAGE_TOKENS: u64 = 750;
/// Version-2 keys counted files: each file of their limit is worth this many tokens (an
/// average ~8-page professional document), so 200 files become 1,200,000 tokens.
pub const LEGACY_FILE_TOKENS: u64 = 6_000;

/// Features and monthly limit in tokens (`None` = unlimited) for a plan name.
pub fn plan_defaults(plan: &str) -> (Vec<&'static str>, Option<u64>) {
    // Language coverage is universal; keep MULTILINGUAL in signed keys for compatibility.
    let starter = vec![INSTANT, MEANING, VIEWER, MULTILINGUAL];
    let mut plus = starter.clone();
    plus.extend([RANKING, ASK_CLOUD, VERIFY]);
    match plan {
        "starter" | "free" => (starter, Some(300_000)),
        "plus" => (plus, Some(1_200_000)),
        "pro" | "beta" => (ALL_FEATURES.to_vec(), Some(3_000_000)),
        // Teams and Enterprise: everything, no limit.
        _ => (ALL_FEATURES.to_vec(), None),
    }
}

/// A limit as people read it: "about 1,600 pages a month" / "no monthly limit".
pub fn pages_label(tokens: Option<u64>) -> String {
    match tokens {
        None => "no monthly limit".into(),
        Some(t) => format!("about {} pages a month", thousands(t / PAGE_TOKENS)),
    }
}

/// `1600` → `"1,600"`.
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The plan a feature first appears in, for "Plus plan required" labels.
pub fn required_plan(feature: &str) -> &'static str {
    match feature {
        INSTANT | MEANING | VIEWER => "Starter",
        MULTILINGUAL => "Starter",
        RANKING | ASK_CLOUD | VERIFY => "Plus",
        _ => "Pro",
    }
}

/// Display name of a plan id.
pub fn plan_name(plan: &str) -> &'static str {
    match plan {
        "starter" | "free" => "Starter",
        "plus" => "Plus",
        "pro" => "Pro",
        "beta" => "Beta (Pro)",
        "teams" => "Teams",
        "enterprise" => "Enterprise",
        _ => "Unknown",
    }
}

/// What this installation may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entitlements {
    pub plan: String,
    pub features: BTreeSet<String>,
    /// Tokens of text that may be read per period; `None` = unlimited.
    pub tokens_per_month: Option<u64>,
    /// Start of the first period (the licence's issue date); `None` = no periods.
    pub anchor: Option<String>,
}

impl Entitlements {
    /// No restrictions: developer CLI, tests and evaluation.
    pub fn unrestricted() -> Self {
        Self {
            plan: "dev".into(),
            features: ALL_FEATURES.iter().map(|s| s.to_string()).collect(),
            tokens_per_month: None,
            anchor: None,
        }
    }

    /// Nothing allowed (no active licence): reading new files waits, every feature is off.
    pub fn locked() -> Self {
        Self {
            plan: "none".into(),
            features: BTreeSet::new(),
            tokens_per_month: Some(0),
            anchor: Some("1970-01-01".into()),
        }
    }

    pub fn from_license(l: &crate::license::License) -> Self {
        Self {
            plan: l.plan.clone(),
            features: l.features.iter().cloned().collect(),
            tokens_per_month: l.tokens_per_month,
            anchor: Some(l.issued.clone()),
        }
    }

    pub fn has(&self, feature: &str) -> bool {
        self.features.contains(feature)
    }

    /// The current allowance period `[start, end)` on `today`, if this plan has one.
    pub fn period(&self, today: &str) -> Option<(String, String)> {
        self.tokens_per_month?;
        let anchor = days_from_date(self.anchor.as_deref()?)?;
        let now = days_from_date(today)?;
        let k = (now - anchor).max(0) / PERIOD_DAYS;
        let start = anchor + k * PERIOD_DAYS;
        Some((date_from_days(start), date_from_days(start + PERIOD_DAYS)))
    }
}

/// Days since 1970-01-01 for `YYYY-MM-DD` (proleptic Gregorian).
pub fn days_from_date(s: &str) -> Option<i64> {
    let mut it = s.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || it.next().is_some() {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub fn date_from_days(days: i64) -> String {
    crate::answer::date_from_ms(days * 86_400_000)
}

/// Share of letters in Devanagari or Gujarati script (Hindi, Gujarati), 0.0–1.0.
pub fn indic_share(text: &str) -> f32 {
    let (mut letters, mut indic) = (0u32, 0u32);
    for c in text.chars() {
        let u = c as u32;
        let is_indic = (0x0900..=0x097F).contains(&u) || (0x0A80..=0x0AFF).contains(&u);
        if is_indic {
            indic += 1;
            letters += 1;
        } else if c.is_alphabetic() {
            letters += 1;
        }
    }
    if letters == 0 {
        0.0
    } else {
        indic as f32 / letters as f32
    }
}

/// Mostly Hindi or Gujarati (kept out of Starter's index and results).
pub fn is_mostly_indic(text: &str) -> bool {
    indic_share(text) > 0.5
}

/// Contains any Devanagari or Gujarati letter (a Hindi/Gujarati query).
pub fn has_indic(text: &str) -> bool {
    text.chars().any(|c| {
        let u = c as u32;
        (0x0900..=0x097F).contains(&u) || (0x0A80..=0x0AFF).contains(&u)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_nest() {
        let (s, sf) = plan_defaults("starter");
        let (p, pf) = plan_defaults("plus");
        let (r, rf) = plan_defaults("pro");
        assert!(s.iter().all(|f| p.contains(f)) && p.iter().all(|f| r.contains(f)));
        assert_eq!(
            (sf, pf, rf),
            (Some(300_000), Some(1_200_000), Some(3_000_000))
        );
        assert_eq!(pages_label(pf), "about 1,600 pages a month");
        assert_eq!(pages_label(None), "no monthly limit");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert!(s.contains(&MULTILINGUAL) && p.contains(&MULTILINGUAL));
        assert!(!p.contains(&LOCAL_AI) && r.contains(&LOCAL_AI));
        assert_eq!(plan_defaults("beta"), plan_defaults("pro"));
        assert_eq!(plan_defaults("teams").1, None);
        assert_eq!(required_plan(LOCAL_AI), "Pro");
        assert_eq!(required_plan(MULTILINGUAL), "Starter");
    }

    #[test]
    fn date_math_round_trips_and_periods_roll() {
        for d in [
            "1970-01-01",
            "2000-02-29",
            "2026-11-29",
            "2027-03-01",
            "2099-12-31",
        ] {
            assert_eq!(date_from_days(days_from_date(d).unwrap()), d);
        }
        assert_eq!(days_from_date("2026-13-01"), None);
        let e = Entitlements {
            plan: "starter".into(),
            features: BTreeSet::new(),
            tokens_per_month: Some(300_000),
            anchor: Some("2026-11-29".into()),
        };
        assert_eq!(
            e.period("2026-11-29").unwrap(),
            ("2026-11-29".into(), "2026-12-29".into())
        );
        assert_eq!(e.period("2026-12-28").unwrap().0, "2026-11-29");
        assert_eq!(
            e.period("2026-12-29").unwrap(),
            ("2026-12-29".into(), "2027-01-28".into())
        );
        assert!(Entitlements::unrestricted().period("2026-12-01").is_none());
    }

    #[test]
    fn script_detection() {
        assert!(is_mostly_indic("बैठक में बजट पर चर्चा हुई।"));
        assert!(is_mostly_indic("બજેટ પર ચર્ચા થઈ"));
        assert!(!is_mostly_indic("Budget meeting notes, बजट"));
        assert!(!is_mostly_indic("12345 ₹"));
        assert!(has_indic("notice अवधि"));
        assert!(!has_indic("notice period"));
    }
}
