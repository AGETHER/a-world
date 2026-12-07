//! Generates Tauri context and the permission set for app commands.

fn main() {
    // Only these app commands can be invoked from the webview (capabilities/default.json).
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["app_info"]));
    if let Err(err) = tauri_build::try_build(attributes) {
        panic!("tauri-build failed: {err}");
    }
}
