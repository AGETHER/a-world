//! A-WORLD desktop backend (ARCHITECTURE §2): exposes typed commands to the UI. The UI holds no
//! business logic; the agent runtime is embedded in MVP-32.

use serde::Serialize;

/// Basic information shown by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppInfo {
    /// Product name.
    pub name: &'static str,
    /// App version.
    pub version: &'static str,
}

/// Returns the app name and version.
#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        name: "A-WORLD",
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// Starts the desktop app.
pub fn run() {
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!());
    if let Err(err) = result {
        panic!("A-WORLD desktop failed to start: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_info_reports_the_crate_version() {
        let info = app_info();
        assert_eq!(info.name, "A-WORLD");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    }
}
