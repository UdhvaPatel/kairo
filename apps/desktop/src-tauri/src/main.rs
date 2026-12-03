//! Kairo desktop app (Tauri 2, README §22 week 9, ADR-0015).
//!
//! The core is embedded in-process (no network port, README §8.5). The webview is UI only:
//! - it calls Kairo's own commands, each allowed by name in `capabilities/default.json`;
//! - it never passes a file path: documents are named by ids the core gave it, and the
//!   folder picker runs in Rust;
//! - it never receives raw model output: answers arrive checked and rendered by the core;
//! - its CSP is the core's [`kairo_core::render::CSP`] (a test keeps them identical), and it
//!   may not navigate away from the app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod commands;
mod privacy;
mod setup;

use kairo_core::App;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// The embedded core. One `App` behind a mutex: indexing holds it per step, answers only
/// while retrieving and verifying (not while the model writes), so search stays responsive.
pub struct Shared {
    pub app: Mutex<App>,
    pub data_dir: PathBuf,
    pub indexing: AtomicBool,
    pub asking: AtomicBool,
    /// Set by `stop_answer`; the answer being written stops at its next token.
    pub stop_ask: AtomicBool,
    /// A valid licence is active (ADR-0019). Core features refuse to run until it is.
    pub licensed: AtomicBool,
    /// The last search counted for usage reports (refinements while typing count once).
    pub last_counted_query: Mutex<String>,
    /// When the last answer finished (seconds since 1970): the ranking engine unloads when idle.
    pub last_answer: std::sync::atomic::AtomicU64,
    /// A usage-report pass is running.
    pub reporting: AtomicBool,
    /// Expiry of the active licence (`None` = never), re-checked on every gated call.
    pub license_expires: Mutex<Option<String>>,
    /// The licence date floor (latest date seen) when the licence was last checked.
    pub license_floor: Mutex<String>,
    /// Last status, shown while indexing holds the core.
    pub last_status: Mutex<Option<commands::Status>>,
    /// Hardware tier + disk encryption, detected once in the background.
    pub system: Mutex<Option<Result<kairo_core::system::SystemInfo, String>>>,
    pub downloading: AtomicBool,
    pub updating: AtomicBool,
    /// The update found by the last check (only this one may be installed).
    pub pending_update: Mutex<Option<kairo_core::update::UpdateInfo>>,
}

/// `Err` when the data folder could not be opened (shown in the window instead of crashing).
pub struct Core(pub Result<Arc<Shared>, String>);

impl Core {
    pub fn get(&self) -> Result<Arc<Shared>, String> {
        self.0.clone()
    }
}

impl Shared {
    pub fn lock(&self) -> Result<MutexGuard<'_, App>, String> {
        self.app
            .lock()
            .map_err(|_| "Kairo hit an internal error; please restart it".to_string())
    }

    /// The core if it becomes free within `wait` (search must not hang behind indexing).
    pub fn lock_within(&self, wait: Duration) -> Result<Option<MutexGuard<'_, App>>, String> {
        let t0 = Instant::now();
        loop {
            match self.app.try_lock() {
                Ok(g) => return Ok(Some(g)),
                Err(TryLockError::Poisoned(_)) => {
                    return Err("Kairo hit an internal error; please restart it".into());
                }
                Err(TryLockError::WouldBlock) if t0.elapsed() >= wait => return Ok(None),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }
}

/// Pages the webview may show: only the app's own bundled UI.
pub fn is_app_url(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    }
}

fn main() {
    // Run by the installer (licence check, activation, engine downloads): no window.
    if let Some(code) = setup::run_cli() {
        std::process::exit(code);
    }
    // KAIRO_DATA_DIR: a separate index for testing; default is the CLI's data folder.
    let data_dir = std::env::var_os("KAIRO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(kairo_core::default_data_dir);
    let core = Core(
        App::open(&data_dir)
            .map_err(|e| kairo_core::friendly::friendly(&e))
            .map(|mut app| {
                // Until the UI checks the licence, the core allows exactly what the stored licence
                // allows (nothing without one).
                app.set_entitlements(match app.license_status() {
                    kairo_core::license::Check::Active(l) => {
                        kairo_core::plan::Entitlements::from_license(&l)
                    }
                    _ => kairo_core::plan::Entitlements::locked(),
                });
                Arc::new(Shared {
                    app: Mutex::new(app),
                    data_dir: data_dir.clone(),
                    indexing: AtomicBool::new(false),
                    asking: AtomicBool::new(false),
                    stop_ask: AtomicBool::new(false),
                    licensed: AtomicBool::new(false),
                    last_counted_query: Mutex::new(String::new()),
                    last_answer: std::sync::atomic::AtomicU64::new(0),
                    reporting: AtomicBool::new(false),
                    license_expires: Mutex::new(None),
                    license_floor: Mutex::new(String::new()),
                    last_status: Mutex::new(None),
                    system: Mutex::new(None),
                    downloading: AtomicBool::new(false),
                    updating: AtomicBool::new(false),
                    pending_update: Mutex::new(None),
                })
            }),
    );
    if let Ok(shared) = core.get() {
        privacy::start_system_detection(shared.clone());
        // The answer-ranking engine (~600 MB) leaves memory after three idle minutes.
        let idle = shared.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
                commands::unload_idle_ranker(&idle);
            }
        });
        // Usage reports (ADR-0022): shortly after start, then every six hours.
        let reporter = shared.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(30));
            loop {
                privacy::send_reports(&reporter);
                std::thread::sleep(std::time::Duration::from_secs(6 * 3600));
            }
        });
        // Load the embedding model now so the first search is instant (~1 s, background).
        std::thread::spawn(move || {
            if let Ok(app) = shared.lock() {
                let _ = app.embedder();
            }
        });
    }
    let nav_guard = tauri::plugin::Builder::<tauri::Wry>::new("kairo-nav-guard")
        .on_navigation(|_, url| is_app_url(url))
        .build();
    let result = tauri::Builder::default()
        .plugin(nav_guard)
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(core)
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::search,
            commands::ask,
            commands::stop_answer,
            commands::license_status,
            commands::start_trial,
            commands::activate_license,
            commands::remove_license,
            commands::open_passage,
            commands::open_file,
            commands::show_in_folder,
            commands::add_folder,
            commands::reindex,
            commands::not_indexed,
            commands::remove_folder,
            privacy::privacy,
            privacy::set_offline,
            privacy::set_cloud_key,
            privacy::remove_cloud_key,
            privacy::cloud_providers,
            privacy::set_cloud_provider,
            privacy::models,
            privacy::download_model,
            privacy::check_update,
            privacy::install_update,
            privacy::usage_sharing,
            privacy::set_usage_sharing,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("Kairo could not start: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conf() -> serde_json::Value {
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap()
    }

    #[test]
    fn webview_csp_is_the_cores_policy() {
        assert_eq!(
            conf()["app"]["security"]["csp"].as_str().unwrap(),
            kairo_core::render::CSP
        );
        assert!(!kairo_core::render::CSP.contains("unsafe"));
        assert_eq!(conf()["app"]["security"]["freezePrototype"], true);
    }

    #[test]
    fn capabilities_grant_exactly_our_commands_and_no_plugins() {
        let cap: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        let perms: Vec<&str> = cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        let build = include_str!("../build.rs");
        for p in &perms {
            if let Some(cmd) = p.strip_prefix("allow-") {
                assert!(
                    build.contains(&format!("\"{}\"", cmd.replace('-', "_"))),
                    "{p} has no command in build.rs"
                );
            } else {
                assert!(
                    p.starts_with("core:event:"),
                    "unexpected permission {p}: the webview gets no plugin permissions"
                );
            }
        }
        for cmd in [
            "status",
            "search",
            "ask",
            "stop_answer",
            "license_status",
            "activate_license",
            "remove_license",
            "open_passage",
            "open_file",
            "show_in_folder",
            "add_folder",
            "reindex",
            "not_indexed",
            "remove_folder",
            "privacy",
            "set_offline",
            "set_cloud_key",
            "remove_cloud_key",
            "cloud_providers",
            "set_cloud_provider",
            "models",
            "download_model",
            "check_update",
            "install_update",
        ] {
            let p = format!("allow-{}", cmd.replace('_', "-"));
            assert!(perms.contains(&p.as_str()), "{p} missing");
        }
    }

    #[test]
    fn only_the_bundled_ui_may_load() {
        for ok in ["http://tauri.localhost/index.html", "tauri://localhost/"] {
            assert!(is_app_url(&tauri::Url::parse(ok).unwrap()), "{ok}");
        }
        for bad in [
            "https://attacker.example/",
            "http://tauri.localhost.attacker.example/",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "data:text/html,<script>1</script>",
            "http://localhost:1420/",
        ] {
            assert!(!is_app_url(&tauri::Url::parse(bad).unwrap()), "{bad}");
        }
    }
}
