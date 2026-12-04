// Kairo's own commands are not allowed by default: each one needs an `allow-<command>`
// permission, granted to the main window in capabilities/default.json.
const COMMANDS: &[&str] = &[
    "status",
    "search",
    "ask",
    "stop_answer",
    "license_status",
    "start_trial",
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
    "usage_sharing",
    "set_usage_sharing",
];

fn main() {
    // tauri-build doesn't watch the icon files, so a new logo would leave the old one in the .exe.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .unwrap_or_else(|e| panic!("tauri build: {e}"));
}
