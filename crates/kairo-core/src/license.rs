//! Licence keys (ADR-0019). Checked **on this computer**: no network, no account.
//!
//! A key is `KAIRO1-<payload>.<signature>`, both base64url:
//! - payload: JSON `{"v":3,"id","licensee","plan","issued","expires","tokens_per_month",
//!   "features"}` (dates `YYYY-MM-DD`; `expires` and `tokens_per_month` may be null). Version 2
//!   carried `files_per_month` instead: each file is converted to
//!   [`crate::plan::LEGACY_FILE_TOKENS`] tokens. Version 1 keys get their plan's defaults
//!   (`plan.rs`, ADR-0023);
//! - signature: the minisign signature text over the exact payload bytes, made with Kairo's
//!   licence signing key (`tools/kairo-license`, kept by the founder, never in the repo).
//!
//! The app holds only the public key: release builds take it from `KAIRO_LICENSE_PUBKEY` at
//! compile time; debug builds fall back to the development key in `config/`. A key is
//! accepted if its signature verifies, its id is not on the compiled-in revocation list, and it
//! has not expired. The verified key is stored in the encrypted database.

use crate::app::App;
use base64::Engine;

const PREFIX: &str = "KAIRO1-";
/// Settings key holding the activated licence key.
pub const SETTING: &str = "license_key";
/// The latest date Kairo has seen (setting the clock back doesn't revive an expired key).
const LAST_SEEN: &str = "license_last_seen";
/// First UTC date of the one-time local trial, stored in the encrypted database.
const TRIAL_STARTED: &str = "trial_started";
/// Ids of keys Kairo has seen expire: re-pasting one with the clock set back is refused.
const EXPIRED_IDS: &str = "license_expired_ids";
const DEV_PUBKEY: &str = include_str!("../../../config/license_pubkey.dev.txt");
const REVOKED: &str = include_str!("../../../config/license_revoked.txt");
pub const PLANS: &[&str] = &[
    "starter",
    "plus",
    "pro",
    "beta",
    "free",
    "teams",
    "enterprise",
];
/// Shown when a feature is used without a valid licence.
pub const NOT_ACTIVATED: &str = "Kairo isn't activated. Enter your licence key to start.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct License {
    pub id: String,
    pub licensee: String,
    pub plan: String,
    pub issued: String,
    pub expires: Option<String>,
    /// Features this key unlocks (`plan.rs` ids).
    pub features: Vec<String>,
    /// New files per allowance period; `None` = unlimited.
    /// Tokens of text that may be read per period; `None` = unlimited.
    pub tokens_per_month: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Active(License),
    Expired(License),
    /// A key is stored but it is not valid (bad signature, revoked, malformed).
    Invalid(String),
    /// No key entered yet.
    Missing,
    /// This build has no licence public key (a release built without `KAIRO_LICENSE_PUBKEY`).
    Unconfigured,
}

impl Check {
    pub fn is_active(&self) -> bool {
        matches!(self, Check::Active(_))
    }
}

/// The public key this build trusts.
pub fn public_key() -> Option<&'static str> {
    match option_env!("KAIRO_LICENSE_PUBKEY") {
        Some(k) if !k.trim().is_empty() => Some(k),
        _ if cfg!(debug_assertions) => Some(DEV_PUBKEY),
        _ => None,
    }
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::URL_SAFE_NO_PAD
}

/// Build a key from a payload and its minisign signature text (used by the issuer tool).
pub fn encode(payload: &str, signature: &str) -> String {
    format!(
        "{PREFIX}{}.{}",
        b64().encode(payload.as_bytes()),
        b64().encode(signature.as_bytes())
    )
}

/// Keys are pasted from emails: drop whitespace and line breaks.
pub fn normalize(key: &str) -> String {
    key.chars().filter(|c| !c.is_whitespace()).collect()
}

fn valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    s.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && s.chars()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// Today's date (UTC), `YYYY-MM-DD`.
pub fn today() -> String {
    date_in_days(0)
}

fn date_in_days(days: i64) -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    crate::answer::date_from_ms(ms + days * 86_400_000)
}

/// The date to judge a licence by: the latest of `today`, `issued` (a signed date) and the
/// remembered date `seen` — unless `seen` is implausibly far ahead (past `limit`, i.e. the
/// clock was once wrong), in which case it is ignored.
pub fn judge_date(today: &str, issued: Option<&str>, seen: Option<&str>, limit: &str) -> String {
    let mut date = today.to_string();
    if let Some(i) = issued.filter(|i| valid_date(i) && *i > date.as_str()) {
        date = i.to_string();
    }
    if let Some(s) = seen.filter(|s| valid_date(s) && *s <= limit && *s > date.as_str()) {
        date = s.to_string();
    }
    date
}

/// Verify a key against `pubkey` (minisign base64 public key) on `today`.
/// Check a key that isn't activated yet (the installer, before any data folder exists): judged
/// by the later of today and its signed issue date, as [`App::activate_license`] does.
pub fn check_new_key(key: &str) -> Check {
    let Some(pk) = public_key() else {
        return Check::Unconfigured;
    };
    let key = normalize(key);
    let now = today();
    let issued = match check_key(&key, pk, &now) {
        Check::Active(l) | Check::Expired(l) => Some(l.issued),
        _ => None,
    };
    check_key(
        &key,
        pk,
        &judge_date(&now, issued.as_deref(), None, &date_in_days(2)),
    )
}

pub fn check_key(key: &str, pubkey: &str, today: &str) -> Check {
    let key = normalize(key);
    let Some(body) = key.strip_prefix(PREFIX) else {
        return Check::Invalid("That isn't a Kairo licence key (it starts with KAIRO1-).".into());
    };
    let Some((p, s)) = body.split_once('.') else {
        return Check::Invalid("This licence key is incomplete. Copy the whole key.".into());
    };
    let (Ok(payload), Ok(sig)) = (b64().decode(p), b64().decode(s)) else {
        return Check::Invalid("This licence key is damaged. Copy the whole key again.".into());
    };
    let Ok(sig_text) = String::from_utf8(sig) else {
        return Check::Invalid("This licence key is damaged.".into());
    };
    let verified = minisign_verify::PublicKey::from_base64(pubkey.trim())
        .map_err(|e| e.to_string())
        .and_then(|pk| {
            let sig = minisign_verify::Signature::decode(&sig_text).map_err(|e| e.to_string())?;
            pk.verify(&payload, &sig, false).map_err(|e| e.to_string())
        });
    if verified.is_err() {
        return Check::Invalid("This licence key isn't valid for Kairo.".into());
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&payload) else {
        return Check::Invalid("This licence key is damaged.".into());
    };
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let version = v["v"].as_u64().unwrap_or(0);
    let plan = text("plan");
    let (default_features, default_tokens) = crate::plan::plan_defaults(&plan);
    // Versions 2 and 3 carry features and the limit under the signature (v2 in files, v3 in
    // tokens); version 1 uses the plan's defaults.
    let (features, tokens_per_month, extras_ok) = if version == 2 || version == 3 {
        let feats: Option<Vec<String>> = v["features"].as_array().map(|a| {
            a.iter()
                .filter_map(|f| f.as_str().map(str::to_string))
                .collect()
        });
        let field = if version == 3 {
            "tokens_per_month"
        } else {
            "files_per_month"
        };
        let per_unit = if version == 3 {
            1
        } else {
            crate::plan::LEGACY_FILE_TOKENS
        };
        let limit = match &v[field] {
            serde_json::Value::Null if v.get(field).is_some() => Some(None),
            serde_json::Value::Null => None, // the field is required
            n => n.as_u64().and_then(|n| n.checked_mul(per_unit)).map(Some),
        };
        match (feats, limit) {
            (Some(mut f), Some(n)) => {
                // All plans now include language search; normalize old signed keys in memory.
                if !f.iter().any(|x| x == crate::plan::MULTILINGUAL) {
                    f.push(crate::plan::MULTILINGUAL.into());
                }
                let known = f
                    .iter()
                    .all(|x| crate::plan::ALL_FEATURES.contains(&x.as_str()));
                (f, n, known)
            }
            _ => (vec![], None, false),
        }
    } else {
        (
            default_features.iter().map(|s| s.to_string()).collect(),
            default_tokens,
            true,
        )
    };
    let lic = License {
        id: text("id"),
        licensee: text("licensee"),
        plan,
        issued: text("issued"),
        expires: v["expires"].as_str().map(str::to_string),
        features,
        tokens_per_month,
    };
    if !(1..=3).contains(&version)
        || !extras_ok
        || lic.id.is_empty()
        || !PLANS.contains(&lic.plan.as_str())
        || !valid_date(&lic.issued)
        || lic.expires.as_deref().is_some_and(|e| !valid_date(e))
    {
        return Check::Invalid("This licence key is from a newer or unknown format.".into());
    }
    if REVOKED
        .lines()
        .map(str::trim)
        .any(|r| !r.is_empty() && r == lic.id)
    {
        return Check::Invalid(
            "This licence key has been withdrawn. Contact Kairo for a new one.".into(),
        );
    }
    if lic.expires.as_deref().is_some_and(|e| e < today) {
        return Check::Expired(lic);
    }
    Check::Active(lic)
}

impl App {
    /// Today, or the latest date seen before if the clock was set back (up to two days ahead
    /// of the clock; a date further ahead is a past clock error and is dropped). Records today
    /// when it is later than what is remembered.
    pub fn license_today(&self) -> String {
        let now = today();
        let seen = self
            .store
            .setting(LAST_SEEN)
            .ok()
            .flatten()
            .filter(|d| valid_date(d));
        match seen {
            Some(d) if d > now && d <= date_in_days(2) => d,
            _ => {
                let _ = self.store.set_setting(LAST_SEEN, &now);
                now
            }
        }
    }

    /// The licence state of this installation.
    pub fn license_status(&self) -> Check {
        match self.store.setting(SETTING) {
            Ok(Some(key)) => {
                let Some(pk) = public_key() else {
                    return Check::Unconfigured;
                };
                let check = check_key(&key, pk, &self.license_today());
                match check {
                    // A key Kairo has seen expire stays expired, whatever the clock says now.
                    Check::Active(l) if self.expired_ids().contains(&l.id) => Check::Expired(l),
                    Check::Expired(l) => {
                        // Recorded only when the real clock agrees (not a remembered date).
                        if l.expires.as_deref().is_some_and(|e| e < today().as_str()) {
                            self.remember_expired(&l.id);
                        }
                        Check::Expired(l)
                    }
                    other => other,
                }
            }
            Ok(None) => self.local_trial_status(),
            Err(e) => Check::Invalid(format!("Couldn't read the licence: {e}")),
        }
    }

    fn local_trial_status(&self) -> Check {
        let started = match self.store.setting(TRIAL_STARTED) {
            Ok(Some(s)) if valid_date(&s) => s,
            Ok(Some(_)) => return Check::Invalid("The local trial record is damaged.".into()),
            Ok(None) => return Check::Missing,
            Err(e) => return Check::Invalid(format!("Couldn't read the local trial: {e}")),
        };
        let Some(start_day) = crate::plan::days_from_date(&started) else {
            return Check::Invalid("The local trial record is damaged.".into());
        };
        let last_trial_day = crate::plan::date_from_days(start_day + 6);
        let today = self.license_today();
        let (id, plan, issued, expires) = if today <= last_trial_day {
            ("local-trial", "pro", started, Some(last_trial_day))
        } else {
            // Starter begins on day eight with a fresh allowance period.
            (
                "local-starter",
                "starter",
                crate::plan::date_from_days(start_day + 7),
                None,
            )
        };
        let (features, tokens_per_month) = crate::plan::plan_defaults(plan);
        Check::Active(License {
            id: id.into(),
            licensee: String::new(),
            plan: plan.into(),
            issued,
            expires,
            features: features.into_iter().map(str::to_string).collect(),
            tokens_per_month,
        })
    }

    /// Start the seven-day all-feature trial once, without an account or network request.
    pub fn start_trial(&self) -> Result<Check, String> {
        match self.license_status() {
            Check::Missing => {}
            Check::Active(l) if l.id == "local-trial" || l.id == "local-starter" => {
                return Ok(Check::Active(l));
            }
            _ => {
                return Err(
                    "A trial is unavailable while another licence is active or expired.".into(),
                );
            }
        }
        self.store
            .set_setting(TRIAL_STARTED, &self.license_today())
            .map_err(|e| e.to_string())?;
        Ok(self.local_trial_status())
    }

    fn expired_ids(&self) -> Vec<String> {
        self.store
            .setting(EXPIRED_IDS)
            .ok()
            .flatten()
            .map(|s| {
                s.split(',')
                    .map(str::to_string)
                    .filter(|x| !x.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn remember_expired(&self, id: &str) {
        let mut ids = self.expired_ids();
        if !ids.iter().any(|x| x == id) {
            ids.push(id.to_string());
            let _ = self.store.set_setting(EXPIRED_IDS, &ids.join(","));
        }
    }

    /// Check a key and, only if it is active, store it. Returns the resulting state.
    pub fn activate_license(&self, key: &str) -> Result<Check, String> {
        let pk = public_key().ok_or("This build of Kairo can't check licence keys.")?;
        let key = normalize(key);
        // Judged by the latest of today, the key's signed issue date and the remembered date
        // (the date never goes back), ignoring a remembered date more than two days ahead of
        // the clock (a past clock error must not lock anyone out). A key Kairo has already
        // seen expire stays refused even with the clock set back.
        let now = today();
        let seen = self.store.setting(LAST_SEEN).ok().flatten();
        let issued = match check_key(&key, pk, &now) {
            Check::Active(l) | Check::Expired(l) => Some(l.issued),
            _ => None,
        };
        let date = judge_date(&now, issued.as_deref(), seen.as_deref(), &date_in_days(2));
        let check = check_key(&key, pk, &date);
        if let Check::Active(l) = &check
            && self.expired_ids().contains(&l.id)
        {
            return Err(format!(
                "This licence key expired on {}. Ask for a new one.",
                l.expires.as_deref().unwrap_or("?")
            ));
        }
        match &check {
            Check::Active(_) => {
                self.store
                    .set_setting(SETTING, &key)
                    .map_err(|e| e.to_string())?;
                self.store
                    .set_setting(LAST_SEEN, &date)
                    .map_err(|e| e.to_string())?;
                Ok(check)
            }
            Check::Expired(l) => Err(format!(
                "This licence key expired on {}. Ask for a new one.",
                l.expires.as_deref().unwrap_or("?")
            )),
            Check::Invalid(why) => Err(why.clone()),
            Check::Missing | Check::Unconfigured => Err("No licence key entered.".into()),
        }
    }

    /// Forget the licence on this computer. The remembered date stays (it never goes back); a
    /// far-future date from a past clock error is ignored at the next activation anyway.
    pub fn remove_license(&self) -> Result<(), String> {
        self.store
            .conn()
            .execute("DELETE FROM settings WHERE key = ?1", [SETTING])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn issue(kp: &minisign::KeyPair, payload: &str) -> String {
        let sig = minisign::sign(
            Some(&kp.pk),
            &kp.sk,
            Cursor::new(payload.as_bytes()),
            None,
            None,
        )
        .unwrap();
        encode(payload, &sig.to_string())
    }

    fn payload(expires: Option<&str>) -> String {
        serde_json::json!({
            "v": 1, "id": "lic_test1", "licensee": "Test User", "plan": "beta",
            "issued": "2026-11-29", "expires": expires,
        })
        .to_string()
    }

    #[test]
    fn v2_keys_carry_features_and_allowance_v1_keys_get_defaults() {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = kp.pk.to_base64();
        let v2 = serde_json::json!({
            "v": 2, "id": "lic_v2", "licensee": "", "plan": "plus", "issued": "2026-11-29",
            "expires": null, "files_per_month": 300, "features": ["instant", "meaning", "ranking"],
        })
        .to_string();
        match check_key(&issue(&kp, &v2), &pk, "2026-12-01") {
            Check::Active(l) => {
                assert_eq!(
                    l.tokens_per_month,
                    Some(300 * 6_000),
                    "v2 files become tokens"
                );
                assert_eq!(l.features, vec!["instant", "meaning", "ranking"]);
            }
            other => panic!("{other:?}"),
        }
        // v1 beta key = Pro defaults.
        match check_key(&issue(&kp, &payload(None)), &pk, "2026-12-01") {
            Check::Active(l) => {
                assert_eq!(l.tokens_per_month, Some(3_000_000));
                assert!(l.features.iter().any(|f| f == crate::plan::LOCAL_AI));
            }
            other => panic!("{other:?}"),
        }
        let unknown = serde_json::json!({
            "v": 2, "id": "lic_x", "licensee": "", "plan": "plus", "issued": "2026-11-29",
            "expires": null, "files_per_month": 200, "features": ["teleport"],
        })
        .to_string();
        assert!(matches!(
            check_key(&issue(&kp, &unknown), &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
        let unlimited = serde_json::json!({
            "v": 2, "id": "lic_u", "licensee": "", "plan": "teams", "issued": "2026-11-29",
            "expires": null, "files_per_month": null, "features": ["instant"],
        })
        .to_string();
        match check_key(&issue(&kp, &unlimited), &pk, "2026-12-01") {
            Check::Active(l) => assert_eq!(l.tokens_per_month, None),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn v3_keys_carry_tokens_and_other_versions_are_refused() {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = kp.pk.to_base64();
        let v3 = serde_json::json!({
            "v": 3, "id": "lic_v3", "licensee": "", "plan": "plus", "issued": "2026-11-29",
            "expires": null, "tokens_per_month": 1_500_000, "features": ["instant", "meaning"],
        })
        .to_string();
        match check_key(&issue(&kp, &v3), &pk, "2026-12-01") {
            Check::Active(l) => assert_eq!(l.tokens_per_month, Some(1_500_000)),
            other => panic!("{other:?}"),
        }
        let unlimited = serde_json::json!({
            "v": 3, "id": "lic_v3u", "licensee": "", "plan": "teams", "issued": "2026-11-29",
            "expires": null, "tokens_per_month": null, "features": ["instant"],
        })
        .to_string();
        match check_key(&issue(&kp, &unlimited), &pk, "2026-12-01") {
            Check::Active(l) => assert_eq!(l.tokens_per_month, None),
            other => panic!("{other:?}"),
        }
        let missing = serde_json::json!({
            "v": 3, "id": "lic_v3m", "licensee": "", "plan": "plus", "issued": "2026-11-29",
            "expires": null, "features": ["instant"],
        })
        .to_string();
        assert!(matches!(
            check_key(&issue(&kp, &missing), &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
        let v4 = serde_json::json!({
            "v": 4, "id": "lic_v4", "licensee": "", "plan": "plus", "issued": "2026-11-29",
            "expires": null, "tokens_per_month": 1, "features": ["instant"],
        })
        .to_string();
        assert!(matches!(
            check_key(&issue(&kp, &v4), &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
    }

    #[test]
    fn valid_key_is_active_and_tolerates_line_breaks() {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = kp.pk.to_base64();
        let key = issue(&kp, &payload(Some("2027-02-27")));
        let broken = format!("{}\n  {}", &key[..40], &key[40..]);
        match check_key(&broken, &pk, "2026-12-01") {
            Check::Active(l) => {
                assert_eq!((l.id.as_str(), l.plan.as_str()), ("lic_test1", "beta"));
                assert_eq!(l.expires.as_deref(), Some("2027-02-27"));
            }
            other => panic!("{other:?}"),
        }
        assert!(check_key(&issue(&kp, &payload(None)), &pk, "2099-01-01").is_active());
    }

    #[test]
    fn expiry_tampering_wrong_key_and_garbage_are_refused() {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = kp.pk.to_base64();
        let key = issue(&kp, &payload(Some("2026-12-31")));
        assert!(matches!(
            check_key(&key, &pk, "2027-01-01"),
            Check::Expired(_)
        ));
        // Payload edited to extend the expiry: signature no longer matches.
        let (head, sig) = key.split_once('.').unwrap();
        let mut forged = payload(Some("2099-12-31"));
        forged.push(' ');
        let _ = head;
        let forged_key = format!("{PREFIX}{}.{sig}", b64().encode(forged.as_bytes()));
        assert!(matches!(
            check_key(&forged_key, &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
        // Signed by someone else.
        let other = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        assert!(matches!(
            check_key(&issue(&other, &payload(None)), &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
        for junk in [
            "",
            "hello",
            "KAIRO1-",
            "KAIRO1-abc",
            "KAIRO1-a.b",
            "KAIRO1-%%%.%%%",
        ] {
            assert!(
                matches!(check_key(junk, &pk, "2026-12-01"), Check::Invalid(_)),
                "{junk}"
            );
        }
    }

    #[test]
    fn unknown_plan_or_bad_dates_are_refused() {
        let kp = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let pk = kp.pk.to_base64();
        let bad = serde_json::json!({
            "v": 1, "id": "lic_x", "licensee": "", "plan": "gold", "issued": "2026-11-29", "expires": null
        })
        .to_string();
        assert!(matches!(
            check_key(&issue(&kp, &bad), &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
        let bad_date = serde_json::json!({
            "v": 1, "id": "lic_x", "licensee": "", "plan": "pro", "issued": "29/11/2026", "expires": null
        })
        .to_string();
        assert!(matches!(
            check_key(&issue(&kp, &bad_date), &pk, "2026-12-01"),
            Check::Invalid(_)
        ));
    }

    #[test]
    fn activation_stores_only_active_keys() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();
        assert!(matches!(app.license_status(), Check::Missing));
        assert!(app.activate_license("KAIRO1-nope.nope").is_err());
        assert!(
            matches!(app.license_status(), Check::Missing),
            "nothing stored"
        );
        app.remove_license().unwrap();
        // Setting the clock back doesn't move the licence date back (within the tolerance).
        let tomorrow = date_in_days(1);
        app.store.set_setting(LAST_SEEN, &tomorrow).unwrap();
        assert_eq!(app.license_today(), tomorrow);
    }

    #[test]
    fn local_trial_runs_seven_days_once_then_falls_back_to_starter() {
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();

        let trial = app.start_trial().unwrap();
        let Check::Active(trial) = trial else {
            panic!("expected an active local trial");
        };
        assert_eq!(trial.id, "local-trial");
        assert_eq!(trial.plan, "pro");
        assert_eq!(trial.expires.as_deref(), Some(date_in_days(6).as_str()));
        assert_eq!(app.start_trial().unwrap(), Check::Active(trial));

        app.store
            .set_setting(TRIAL_STARTED, &date_in_days(-6))
            .unwrap();
        let Check::Active(last_trial_day) = app.license_status() else {
            panic!("the seventh day should remain active");
        };
        assert_eq!(last_trial_day.id, "local-trial");
        assert_eq!(last_trial_day.expires.as_deref(), Some(today().as_str()));

        app.store
            .set_setting(TRIAL_STARTED, &date_in_days(-7))
            .unwrap();
        let Check::Active(starter) = app.license_status() else {
            panic!("the ended trial should fall back to Starter");
        };
        assert_eq!(starter.id, "local-starter");
        assert_eq!(starter.plan, "starter");
        assert_eq!(starter.issued, today());
        assert_eq!(app.start_trial().unwrap(), Check::Active(starter));
    }

    #[test]
    fn wrong_future_date_does_not_trap_and_expired_ids_stay_refused() {
        // Uses the development key pair through check_key directly (no compiled-in secret):
        // here we only exercise the remembered-date bookkeeping of App.
        let dir = tempfile::tempdir().unwrap();
        let app = App::open(dir.path()).unwrap();
        // A plausible remembered date survives removing the licence...
        let tomorrow = date_in_days(1);
        app.store.set_setting(LAST_SEEN, &tomorrow).unwrap();
        app.remove_license().unwrap();
        assert_eq!(app.license_today(), tomorrow, "the date never goes back");
        // ...but a far-future one (a past clock error) is dropped at launch, so it can't make a
        // valid key look expired.
        app.store.set_setting(LAST_SEEN, "2099-01-01").unwrap();
        assert_eq!(app.license_today(), today());
        assert_eq!(
            app.store.setting(LAST_SEEN).unwrap().as_deref(),
            Some(today().as_str())
        );
        // Activation ignores an implausible remembered date but keeps a plausible one.
        let (t, limit) = ("2026-11-29", "2026-12-01");
        assert_eq!(judge_date(t, Some(t), Some("2099-01-01"), limit), t);
        assert_eq!(
            judge_date(t, Some(t), Some("2026-11-30"), limit),
            "2026-11-30"
        );
        assert_eq!(
            judge_date("2026-01-01", Some(t), None, "2026-01-03"),
            t,
            "a signed issue date beats a clock set back"
        );
        app.remember_expired("lic_old");
        app.remember_expired("lic_old");
        assert_eq!(app.expired_ids(), vec!["lic_old".to_string()]);
    }

    #[test]
    fn dev_public_key_parses() {
        assert!(minisign_verify::PublicKey::from_base64(DEV_PUBKEY.trim()).is_ok());
    }
}
