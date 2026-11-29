// Kairo's own commands are not allowed by default: each one needs an `allow-<command>`
// permission, granted to the main window in capabilities/default.json.
const COMMANDS: &[&str] = &[
    "status",
    "search",
    "ask",
    "open_passage",
    "open_file",
    "show_in_folder",
    "add_folder",
    "reindex",
    "not_indexed",
    "privacy",
    "set_offline",
    "set_cloud_key",
    "remove_cloud_key",
    "models",
    "download_model",
    "check_update",
    "install_update",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .unwrap_or_else(|e| panic!("tauri build: {e}"));
}
