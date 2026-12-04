const COMMANDS: &[&str] = &["admin_data", "create_license"];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .unwrap_or_else(|e| panic!("Tauri build: {e}"));
}
