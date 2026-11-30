//! Privacy dashboard, Offline mode, models and updates (README §22 week 10, ADR-0016).
//! Every network action here goes through the core's egress gateway, so Offline mode, the
//! host allowlists and the privacy ledger apply to downloads and update checks too.

use crate::{Core, Shared};
use kairo_core::{answer, models, system, update};
use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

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

fn lock(s: &Shared) -> Result<std::sync::MutexGuard<'_, kairo_core::App>, String> {
    s.lock_within(Duration::from_secs(5))?
        .ok_or_else(|| "Kairo is busy indexing; try again in a moment".to_string())
}

/// Detect hardware and disk encryption once, in the background (PowerShell, ~1 s).
pub fn start_system_detection(s: Arc<Shared>) {
    std::thread::spawn(move || {
        let r = system::detect(&s.data_dir);
        if let Ok(mut slot) = s.system.lock() {
            *slot = Some(r);
        }
    });
}

#[derive(Debug, Serialize)]
pub struct LedgerRow {
    when_ms: i64,
    channel: String,
    destination: String,
    bytes: usize,
    redactions: usize,
    passages: usize,
    purpose: String,
}

#[derive(Debug, Serialize)]
pub struct GpuOut {
    name: String,
    vram: u64,
}

#[derive(Debug, Serialize)]
pub struct SystemOut {
    cpu: String,
    cores: u32,
    threads: u32,
    ram: u64,
    gpus: Vec<GpuOut>,
    tier: &'static str,
    advice: &'static str,
    drive: String,
    disk: &'static str,
}

#[derive(Debug, Serialize)]
pub struct PrivacyOut {
    offline: bool,
    data_dir: String,
    database_encrypted: bool,
    /// The chosen cloud provider has a key (Cloud AI can be ticked).
    cloud_ready: bool,
    /// Name of the chosen cloud provider.
    cloud_provider: String,
    /// None while detection is still running; Err text if it failed.
    system: Option<Result<SystemOut, String>>,
    ledger: Vec<LedgerRow>,
    updates_configured: bool,
    version: String,
}

#[tauri::command]
pub async fn privacy(core: State<'_, Core>) -> Result<PrivacyOut, String> {
    let s = core.get()?;
    blocking(move || {
        let app = lock(&s)?;
        let ledger = app
            .store
            .egress_log(300)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|(ts, r)| LedgerRow {
                when_ms: ts,
                passages: r.chunk_ids.len(),
                channel: r.channel,
                destination: r.destination,
                bytes: r.bytes,
                redactions: r.redactions,
                purpose: r.purpose,
            })
            .collect();
        let offline = app.offline()?;
        let cloud_ready = app.cloud_ready();
        let cloud_provider = app.cloud_provider().name.to_string();
        drop(app);
        let system = s.system.lock().ok().and_then(|g| {
            g.as_ref().map(|r| {
                r.as_ref()
                    .map(|i| {
                        let t = i.tier();
                        SystemOut {
                            cpu: i.cpu.clone(),
                            cores: i.cores,
                            threads: i.threads,
                            ram: i.ram,
                            gpus: i
                                .gpus
                                .iter()
                                .map(|g| GpuOut {
                                    name: g.name.clone(),
                                    vram: g.vram,
                                })
                                .collect(),
                            tier: t.label(),
                            advice: t.advice(),
                            drive: i.drive.to_string(),
                            disk: i.disk.label(),
                        }
                    })
                    .map_err(Clone::clone)
            })
        });
        Ok(PrivacyOut {
            offline,
            data_dir: s.data_dir.display().to_string(),
            database_encrypted: kairo_store::encryption_available(),
            cloud_ready,
            cloud_provider,
            system,
            ledger,
            updates_configured: update::config().is_some(),
            version: env!("CARGO_PKG_VERSION").to_string(),
        })
    })
    .await
}

#[tauri::command]
pub async fn set_offline(core: State<'_, Core>, on: bool) -> Result<bool, String> {
    let s = core.get()?;
    blocking(move || {
        let app = lock(&s)?;
        app.set_offline(on)?;
        app.offline()
    })
    .await
}

// ---------------------------------------------------------------- cloud AI providers

#[derive(Debug, Serialize)]
pub struct ProviderOut {
    id: &'static str,
    name: &'static str,
    host: &'static str,
    key_page: &'static str,
    key_prefix: Option<&'static str>,
    default_model: &'static str,
    model: String,
    has_key: bool,
    selected: bool,
}

/// Settings → Cloud AI: every provider, whether a key is saved (never the key), its model.
#[tauri::command]
pub async fn cloud_providers(core: State<'_, Core>) -> Result<Vec<ProviderOut>, String> {
    let s = core.get()?;
    blocking(move || {
        Ok(lock(&s)?
            .cloud_providers()
            .into_iter()
            .map(|p| ProviderOut {
                id: p.id,
                name: p.name,
                host: p.host,
                key_page: p.key_page,
                key_prefix: p.key_prefix,
                default_model: p.default_model,
                model: p.model,
                has_key: p.has_key,
                selected: p.selected,
            })
            .collect())
    })
    .await
}

/// Save a provider's key (DPAPI) and make it the provider for cloud answers.
#[tauri::command]
pub async fn set_cloud_key(
    core: State<'_, Core>,
    provider: String,
    key: String,
) -> Result<(), String> {
    let s = core.get()?;
    blocking(move || {
        answer::save_cloud_key(&s.data_dir, &provider, &key)?;
        lock(&s)?.set_cloud_provider(&provider, None)
    })
    .await
}

#[tauri::command]
pub async fn remove_cloud_key(core: State<'_, Core>, provider: String) -> Result<bool, String> {
    let s = core.get()?;
    blocking(move || answer::remove_cloud_key(&s.data_dir, &provider)).await
}

/// Set a provider's model (empty = default) and, unless `select` is false, make it the
/// provider for cloud answers.
#[tauri::command]
pub async fn set_cloud_provider(
    core: State<'_, Core>,
    provider: String,
    model: Option<String>,
    select: Option<bool>,
) -> Result<(), String> {
    let s = core.get()?;
    blocking(move || {
        lock(&s)?.set_cloud_provider_with(&provider, model.as_deref(), select.unwrap_or(true))
    })
    .await
}

// ---------------------------------------------------------------- models

#[derive(Debug, Serialize)]
pub struct ModelOut {
    /// The feature the engine serves (meaning | ranking | local_ai): the only id the webview
    /// sees. Engine (model) names never reach the screen (new_feature.md §8).
    key: String,
    name: &'static str,
    purpose: &'static str,
    total: u64,
    have: u64,
    installed: bool,
    /// Part of the activated plan; otherwise `required_plan` is shown.
    included: bool,
    required_plan: &'static str,
}

#[tauri::command]
pub async fn models(core: State<'_, Core>) -> Result<Vec<ModelOut>, String> {
    let s = core.get()?;
    blocking(move || {
        let ent = lock(&s)?.entitlements().clone();
        let mut out: Vec<ModelOut> = models::status()?
            .into_iter()
            .map(|m| {
                let feature = kairo_core::friendly::engine_feature(&m.spec.key);
                ModelOut {
                    total: m.spec.total_bytes(),
                    key: feature.to_string(),
                    name: kairo_core::friendly::engine_name(&m.spec.key),
                    purpose: kairo_core::friendly::engine_purpose(&m.spec.key),
                    have: m.have_bytes,
                    installed: m.installed,
                    included: ent.has(feature),
                    required_plan: kairo_core::plan::required_plan(feature),
                }
            })
            .collect();
        out.sort_by_key(|m| m.total);
        Ok(out)
    })
    .await
}

#[derive(Debug, Clone, Serialize)]
struct ModelProgress {
    key: String,
    /// downloading | done | error
    phase: &'static str,
    file: String,
    done: u64,
    total: u64,
    message: Option<String>,
}

/// Download a model in the background (`model-progress` events). One download at a time.
#[tauri::command]
pub async fn download_model(
    core: State<'_, Core>,
    handle: AppHandle,
    key: String,
) -> Result<(), String> {
    let s = core.get()?;
    crate::commands::require_license(&s)?;
    // `key` is the feature the engine serves (see ModelOut).
    let Some(spec_key) = models::specs()?
        .into_iter()
        .map(|m| m.key)
        .find(|k| kairo_core::friendly::engine_feature(k) == key)
    else {
        return Err("Unknown engine.".into());
    };
    let allowed = lock(&s)?.entitlements().has(&key);
    if !allowed {
        return Err(format!(
            "This engine is part of the {} plan. Upgrade in Settings → Plan.",
            kairo_core::plan::required_plan(&key)
        ));
    }
    if s.downloading.swap(true, Ordering::SeqCst) {
        return Err("Kairo is already downloading a model.".into());
    }
    let gw = match lock(&s).and_then(|app| app.gateway(kairo_egress::MODEL_ALLOWLIST)) {
        Ok(g) => g,
        Err(e) => {
            s.downloading.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };
    std::thread::spawn(move || {
        let emit = |phase, file: &str, done, total, message: Option<String>| {
            let _ = handle.emit(
                "model-progress",
                ModelProgress {
                    key: key.clone(),
                    phase,
                    file: file.to_string(),
                    done,
                    total,
                    message,
                },
            );
        };
        let mut last = Instant::now();
        let r = models::download(&gw, &spec_key, &mut |_file, done, total| {
            if done == total || last.elapsed() >= Duration::from_millis(200) {
                last = Instant::now();
                emit("downloading", "", done, total, None);
            }
        });
        match r {
            Ok(()) => {
                // Let the running core pick the model up (no restart).
                if let Ok(mut app) = s.lock() {
                    app.reload_models();
                    app.count("engine_downloads", 1);
                }
                emit("done", "", 0, 0, None);
            }
            Err(e) => emit("error", "", 0, 0, Some(kairo_core::friendly::friendly(&e))),
        }
        s.downloading.store(false, Ordering::SeqCst);
    });
    Ok(())
}

// ---------------------------------------------------------------- updates

#[derive(Debug, Serialize)]
pub struct UpdateOut {
    version: String,
    notes: String,
}

#[tauri::command]
pub async fn check_update(core: State<'_, Core>) -> Result<Option<UpdateOut>, String> {
    let s = core.get()?;
    blocking(move || {
        let gw = lock(&s)?.gateway(kairo_egress::UPDATE_ALLOWLIST)?;
        let info = update::check(&gw, env!("CARGO_PKG_VERSION"))?;
        if let Ok(mut slot) = s.pending_update.lock() {
            *slot = info.clone();
        }
        Ok(info.map(|i| UpdateOut {
            version: i.version,
            notes: i.notes,
        }))
    })
    .await
}

/// Download the update found by `check_update`, verify its signature, start the installer
/// and close Kairo. Nothing runs unless the signature matches the compiled-in key.
#[tauri::command]
pub async fn install_update(core: State<'_, Core>, handle: AppHandle) -> Result<(), String> {
    let s = core.get()?;
    if s.updating.swap(true, Ordering::SeqCst) {
        return Err("An update is already downloading.".into());
    }
    let r = blocking({
        let s = s.clone();
        let handle = handle.clone();
        move || {
            let info = s
                .pending_update
                .lock()
                .ok()
                .and_then(|g| g.clone())
                .ok_or("Check for updates first.")?;
            let gw = lock(&s)?.gateway(kairo_egress::UPDATE_ALLOWLIST)?;
            let dir = std::env::temp_dir().join("kairo-update");
            let mut last = Instant::now();
            let installer = update::download(&gw, &info, &dir, &mut |done, total| {
                if last.elapsed() >= Duration::from_millis(250) {
                    last = Instant::now();
                    let _ = handle.emit("update-progress", (done, total));
                }
            })?;
            // Passive update: no setup pages (the licence and engines are in place), then
            // start Kairo again (ADR-0021).
            std::process::Command::new(&installer)
                .args(["/P", "/UPDATE", "/R"])
                .spawn()
                .map_err(|e| format!("could not start the installer: {e}"))?;
            Ok(())
        }
    })
    .await;
    s.updating.store(false, Ordering::SeqCst);
    r?;
    handle.exit(0);
    Ok(())
}

// ---------------------------------------------------------------- usage reports (ADR-0022)

#[derive(Debug, Serialize)]
pub struct SharingOut {
    on: bool,
    /// This build has a report endpoint (release builds); otherwise nothing is ever sent.
    configured: bool,
    /// Exactly what a weekly report from this computer contains, with this week's counts.
    preview: String,
}

fn sharing_out(app: &kairo_core::App) -> SharingOut {
    SharingOut {
        on: app.share_usage(),
        configured: kairo_core::telemetry::config().is_some(),
        preview: serde_json::to_string_pretty(&app.usage_preview()).unwrap_or_default(),
    }
}

#[tauri::command]
pub async fn usage_sharing(core: State<'_, Core>) -> Result<SharingOut, String> {
    let s = core.get()?;
    blocking(move || {
        let app = lock(&s)?;
        Ok(sharing_out(&app))
    })
    .await
}

#[tauri::command]
pub async fn set_usage_sharing(core: State<'_, Core>, on: bool) -> Result<SharingOut, String> {
    let s = core.get()?;
    blocking(move || {
        let app = lock(&s)?;
        app.set_share_usage(on)?;
        Ok(sharing_out(&app))
    })
    .await
}

/// One pass: send the reports that are due (activation, finished weeks if sharing is on).
/// The core is held only to list and mark reports, never during the network call.
pub fn send_reports(s: &Arc<Shared>) {
    let Some((url, _)) = kairo_core::telemetry::config() else {
        return;
    };
    let Some(host) = kairo_core::telemetry::host(url) else {
        return;
    };
    if !s.licensed.load(Ordering::SeqCst) || s.reporting.swap(true, Ordering::SeqCst) {
        return;
    }
    let prepared = s
        .lock_within(Duration::from_secs(5))
        .ok()
        .flatten()
        .map(|app| {
            let due = app.due_reports();
            let gw = if due.is_empty() {
                None
            } else {
                app.gateway(&[host.as_str()]).ok()
            };
            (due, gw)
        });
    if let Some((due, Some(gw))) = prepared {
        for r in due {
            if r.id.starts_with("week:") {
                let still_on = s.lock().map(|app| app.share_usage()).unwrap_or(false);
                if !still_on {
                    continue; // sharing was turned off during this pass
                }
            }
            match kairo_core::telemetry::send(&gw, &r) {
                Ok(()) => {
                    if let Ok(app) = s.lock() {
                        app.report_sent(&r.id);
                    }
                }
                // Refused by the service (a malformed or out-of-range report): drop it, so
                // it doesn't block the reports after it or retry forever.
                Err(kairo_core::telemetry::SendError::Rejected(e)) => {
                    eprintln!("kairo: usage report refused, dropped: {e}");
                    if let Ok(app) = s.lock() {
                        app.report_sent(&r.id);
                    }
                }
                // Offline, or the service is down: try again at the next pass.
                Err(kairo_core::telemetry::SendError::Later(e)) => {
                    eprintln!("kairo: usage report not sent: {e}");
                    break;
                }
            }
        }
    }
    s.reporting.store(false, Ordering::SeqCst);
}
