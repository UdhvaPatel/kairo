//! Installer helper mode (new_feature.md §5, ADR-0021). The setup program runs Kairo's own
//! executable with one of these arguments, so licence checks, activation and engine downloads
//! use exactly the app's code (signature check, allowlisted gateway, pinned hashes, ledger):
//!
//!   Kairo.exe --setup-verify <key-file> <out.ini>   check a key (no data folder needed)
//!   Kairo.exe --setup-status <out.ini>              the licence already active on this computer
//!   Kairo.exe --setup-apply <key-file|-> <engines>  activate, then download the chosen engines
//!
//! Results go to an INI file (UTF-16, read by NSIS's ReadINIStr); progress lines go to stdout
//! (ASCII, shown in the installer's details). Nothing here ever opens a window.

use kairo_core::license::{self, Check};
use kairo_core::{friendly, models, plan};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Features shown on the installer's page, in order: (id, engine model key prefix or "").
const FEATURES: &[&str] = &[
    plan::INSTANT,
    plan::MEANING,
    plan::VIEWER,
    plan::MULTILINGUAL,
    plan::RANKING,
    plan::ASK_CLOUD,
    plan::VERIFY,
    plan::LOCAL_AI,
    plan::ADVANCED,
];

/// `Some(exit code)` when started by the installer; `None` to start the app normally.
pub fn run_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1)?.as_str();
    if !mode.starts_with("--setup-") {
        return None;
    }
    let arg = |i: usize| args.get(i).map(String::as_str);
    let code = match (mode, arg(2), arg(3)) {
        ("--setup-verify", Some(key), Some(out)) => verify(Path::new(key), Path::new(out)),
        ("--setup-status", Some(out), _) => status(Path::new(out)),
        ("--setup-apply", Some(key), Some(engines)) => apply(key, engines),
        ("--setup-apply", Some(key), None) => apply(key, ""),
        _ => 2,
    };
    Some(code)
}

fn data_dir() -> PathBuf {
    std::env::var_os("KAIRO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(kairo_core::default_data_dir)
}

fn say(line: &str) {
    // The installer reads stdout as ANSI: keep it ASCII.
    let ascii: String = line
        .chars()
        .map(|c| if c.is_ascii() { c } else { '-' })
        .collect();
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{ascii}");
    let _ = out.flush();
}

// ---------------------------------------------------------------- INI for the installer pages

/// Engine sizes by feature (from the pinned manifest).
fn engine_sizes() -> Vec<(&'static str, u64)> {
    models::specs()
        .unwrap_or_default()
        .iter()
        .map(|s| (friendly::engine_feature(&s.key), s.total_bytes()))
        .collect()
}

fn size_text(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let mb = bytes as f64 / MB;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{mb:.0} MB")
    }
}

/// One INI line value: no line breaks or section brackets.
fn clean(v: &str) -> String {
    v.chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// The INI the installer pages read: licence state and summary, then per feature whether the
/// plan includes it and the text beside its checkbox ("135 MB", "Included", "Plus plan
/// required").
fn plan_ini(check: &Check, source: &str) -> String {
    let mut ini = String::from("[license]\r\n");
    let mut kv = |k: &str, v: &str| ini.push_str(&format!("{k}={}\r\n", clean(v)));
    kv("source", source);
    match check {
        Check::Active(l) => {
            kv("state", "active");
            kv("plan", &l.plan);
            kv("plan_name", plan::plan_name(&l.plan));
            let files = l
                .files_per_month
                .map_or("unlimited files".to_string(), |n| {
                    format!("{n} new files a month")
                });
            let until = l
                .expires
                .as_deref()
                .map_or("no expiry".to_string(), |e| format!("valid until {e}"));
            let who = if l.licensee.is_empty() {
                String::new()
            } else {
                format!(" for {}", l.licensee)
            };
            kv(
                "summary",
                &format!("{} plan{who} - {files} - {until}", plan::plan_name(&l.plan)),
            );
        }
        Check::Expired(l) => {
            kv("state", "expired");
            kv(
                "message",
                &format!(
                    "This licence key expired on {}. Ask for a new one.",
                    l.expires.as_deref().unwrap_or("?")
                ),
            );
        }
        Check::Invalid(why) => {
            kv("state", "invalid");
            kv("message", why);
        }
        Check::Missing => {
            kv("state", "missing");
            kv("message", "Paste your licence key.");
        }
        Check::Unconfigured => {
            kv("state", "unconfigured");
            kv(
                "message",
                "This copy of Kairo can't check licence keys. Download the official installer.",
            );
        }
    }
    let ent = match check {
        Check::Active(l) => plan::Entitlements::from_license(l),
        _ => plan::Entitlements::locked(),
    };
    let sizes = engine_sizes();
    ini.push_str("[features]\r\n");
    for f in FEATURES {
        ini.push_str(&format!("{f}={}\r\n", u8::from(ent.has(f))));
    }
    ini.push_str("[installed]\r\n");
    for m in models::status().unwrap_or_default() {
        ini.push_str(&format!(
            "{}={}\r\n",
            friendly::engine_feature(&m.spec.key),
            u8::from(m.installed)
        ));
    }
    ini.push_str("[note]\r\n");
    for f in FEATURES {
        let size = sizes.iter().find(|(id, _)| id == f).map(|(_, b)| *b);
        let note = if !ent.has(f) {
            format!("{} plan required", plan::required_plan(f))
        } else if let Some(b) = size {
            size_text(b)
        } else {
            "Included".to_string()
        };
        ini.push_str(&format!("{f}={note}\r\n"));
    }
    ini
}

/// UTF-16 LE with a byte-order mark: Windows' INI reader then keeps non-English names intact.
fn write_ini(out: &Path, ini: &str) -> i32 {
    let mut bytes = vec![0xFF, 0xFE];
    for u in ini.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    match std::fs::write(out, bytes) {
        Ok(()) => 0,
        Err(_) => 3,
    }
}

fn read_key(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    // NSIS writes the key as ANSI or UTF-16; keys are ASCII either way.
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Some(text)
}

fn verify(key_file: &Path, out: &Path) -> i32 {
    let check = match read_key(key_file) {
        Some(k) if !k.trim().is_empty() => license::check_new_key(&k),
        _ => Check::Missing,
    };
    write_ini(out, &plan_ini(&check, "key"))
}

/// The licence already active in this user's data folder (a reinstall or an upgrade). Never
/// creates a data folder.
fn status(out: &Path) -> i32 {
    let dir = data_dir();
    let check = if dir.join("kairo.db").is_file() {
        match kairo_core::App::open(&dir) {
            Ok(app) => app.license_status(),
            Err(_) => Check::Missing,
        }
    } else {
        Check::Missing
    };
    write_ini(out, &plan_ini(&check, "existing"))
}

// ---------------------------------------------------------------- activate and download

fn apply(key_arg: &str, engines: &str) -> i32 {
    let mut app = match kairo_core::App::open(&data_dir()) {
        Ok(a) => a,
        Err(e) => {
            say(&format!(
                "Kairo couldn't prepare its data folder: {}",
                friendly::friendly(&e)
            ));
            return 1;
        }
    };
    if key_arg != "-" {
        let Some(key) = read_key(Path::new(key_arg)) else {
            say("The licence key file couldn't be read. Enter the key when Kairo opens.");
            return 1;
        };
        match app.activate_license(&key) {
            Ok(Check::Active(l)) => say(&format!(
                "Kairo is activated: {} plan.",
                plan::plan_name(&l.plan)
            )),
            Ok(_) => {}
            Err(e) => {
                say(&format!(
                    "Activation failed: {e} Enter the key when Kairo opens."
                ));
                return 1;
            }
        }
    }
    let ent = match app.license_status() {
        Check::Active(l) => plan::Entitlements::from_license(&l),
        _ => {
            say("No active licence; engines will be offered when Kairo opens.");
            return 1;
        }
    };
    app.set_entitlements(ent.clone());

    let wanted: Vec<&str> = engines
        .split(',')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .collect();
    if wanted.is_empty() {
        say("No engines selected. You can add them later in Settings - Engines.");
        return 0;
    }
    let statuses = match models::status() {
        Ok(s) => s,
        Err(e) => {
            say(&friendly::friendly(&e));
            return 1;
        }
    };
    let gw = match app.gateway(kairo_egress::MODEL_ALLOWLIST) {
        Ok(g) => g,
        Err(e) => {
            say(&format!(
                "Engines can't be downloaded now ({}). Kairo offers them when it opens.",
                friendly::friendly(&e)
            ));
            return 0;
        }
    };
    let mut failed = 0;
    for m in statuses {
        let feature = friendly::engine_feature(&m.spec.key);
        if !wanted.contains(&feature) {
            continue;
        }
        let name = friendly::engine_name(&m.spec.key);
        if !ent.has(feature) {
            say(&format!(
                "{name}: part of the {} plan, skipped.",
                plan::required_plan(feature)
            ));
            continue;
        }
        if m.installed {
            say(&format!("{name}: already installed."));
            continue;
        }
        say(&format!(
            "Downloading the {name} ({})...",
            size_text(m.spec.total_bytes())
        ));
        let total = m.spec.total_bytes().max(1);
        let mut last_pct = u64::MAX;
        let r = models::download(&gw, &m.spec.key, &mut |_file, done, _| {
            let pct = (done * 100 / total).min(100) / 10 * 10;
            if pct != last_pct {
                last_pct = pct;
                say(&format!("  {name}: {pct}%"));
            }
        });
        match r {
            Ok(()) => say(&format!("{name}: downloaded and verified.")),
            Err(e) => {
                failed += 1;
                say(&format!(
                    "{name}: not downloaded ({}). Kairo offers it again in Settings - Engines.",
                    friendly::friendly(&e)
                ));
            }
        }
    }
    if failed > 0 { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_lists_every_feature_with_plan_labels() {
        let ini = plan_ini(&Check::Missing, "key");
        assert!(ini.contains("state=missing"));
        for f in FEATURES {
            assert!(ini.contains(&format!("\r\n{f}=0\r\n")), "{f}");
        }
        assert!(ini.contains("local_ai=Pro plan required"));
        assert!(ini.contains("multilingual=Plus plan required"));
        assert!(ini.contains("instant=Starter plan required"));
    }

    #[test]
    fn ini_values_stay_on_one_line_and_files_round_trip() {
        assert_eq!(clean(" a\r\nb "), "a  b");
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("plan.ini");
        assert_eq!(write_ini(&out, "[license]\r\nlicensee=Priyā\r\n"), 0);
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        let key = d.path().join("k.txt");
        std::fs::write(&key, "KAIRO1-abc\r\n.def").unwrap();
        assert_eq!(read_key(&key).unwrap(), "KAIRO1-abc\r\n.def");
    }

    #[test]
    fn sizes_read_like_the_app() {
        assert_eq!(size_text(135 * 1024 * 1024), "135 MB");
        assert_eq!(size_text(2_019_377_696), "1.9 GB");
    }

    #[test]
    fn only_setup_arguments_are_handled() {
        // Normal launches (no args, or other args) start the app.
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("v.ini");
        assert_eq!(verify(&d.path().join("missing.txt"), &out), 0);
        let text = String::from_utf16_lossy(
            &std::fs::read(&out).unwrap()[2..]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        );
        assert!(text.contains("state=missing"), "{text}");
    }
}
