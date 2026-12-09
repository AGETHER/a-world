//! Generates Tauri context and the permission set for app commands.

fn main() {
    // Only these app commands can be invoked from the webview (capabilities/default.json).
    let attributes =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "app_info",
            "list_agents",
            "get_agent",
            "update_agent",
            "export_soul",
            "create_agent",
            "delete_agent",
            "list_memories",
            "search_memories",
            "delete_memory",
            "list_traces",
            "get_trace",
            "usage_summary",
            "get_settings",
            "update_settings",
            "provider_presets",
            "list_providers",
            "save_provider",
            "delete_provider",
            "test_provider",
        ]));
    if let Err(err) = tauri_build::try_build(attributes) {
        panic!("tauri-build failed: {err}");
    }
}
