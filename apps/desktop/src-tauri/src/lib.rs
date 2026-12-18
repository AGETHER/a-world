//! A-WORLD desktop backend (ARCHITECTURE §2, MVP-32).
//!
//! Embeds `aworld-runtime`: on startup it opens the local store in the OS app-data directory
//! and recovers agents; on exit it puts awake agents to sleep and closes the store. The UI
//! calls typed commands only; their TypeScript signatures are generated from Rust into
//! `src/bindings.ts` with tauri-specta.

pub mod commands;
pub mod dto;
pub mod providers;
pub mod settings;

use std::sync::Arc;

use aworld_runtime::Store;
use aworld_runtime::identity::{OsKeychain, SecretStore};
use specta_typescript::Typescript;
use tauri::{Manager, RunEvent, State};
use tauri_specta::{Builder, ErrorHandlingMode, collect_commands};
use tokio::sync::RwLock;

use crate::commands::AppState;
use crate::dto::*;
use crate::providers::{ProviderInput, ProviderPreset, ProviderView};

/// Where the generated bindings live, relative to `src-tauri`.
pub const BINDINGS_PATH: &str = "../src/bindings.ts";

type CommandResult<T> = Result<T, CommandError>;

/// App name and version.
#[tauri::command]
#[specta::specta]
fn app_info() -> AppInfo {
    commands::app_info()
}

/// All local agents.
#[tauri::command]
#[specta::specta]
async fn list_agents(state: State<'_, AppState>) -> CommandResult<Vec<AgentSummary>> {
    commands::list_agents(&state).await
}

/// One agent's profile.
#[tauri::command]
#[specta::specta]
async fn get_agent(state: State<'_, AppState>, id: String) -> CommandResult<AgentDetail> {
    commands::get_agent(&state, &id).await
}

/// Edits the soul if its version still matches.
#[tauri::command]
#[specta::specta]
async fn update_agent(
    state: State<'_, AppState>,
    id: String,
    edit: AgentEdit,
) -> CommandResult<AgentDetail> {
    commands::update_agent(&state, &id, edit).await
}

/// Exports a soul and its memories as JSON.
#[tauri::command]
#[specta::specta]
async fn export_soul(state: State<'_, AppState>, id: String) -> CommandResult<String> {
    commands::export_soul(&state, &id).await
}

/// Creates an agent from the wizard input.
#[tauri::command]
#[specta::specta]
async fn create_agent(
    state: State<'_, AppState>,
    draft: AgentDraft,
) -> CommandResult<AgentSummary> {
    commands::create_agent(&state, draft).await
}

/// Deletes an agent and all its local data.
#[tauri::command]
#[specta::specta]
async fn delete_agent(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    commands::delete_agent(&state, &id).await
}

/// An agent's memories, optionally filtered by kind.
#[tauri::command]
#[specta::specta]
async fn list_memories(
    state: State<'_, AppState>,
    id: String,
    kind: Option<String>,
) -> CommandResult<Vec<MemoryView>> {
    commands::list_memories(&state, &id, kind).await
}

/// Searches memory text, optionally filtering by kind.
#[tauri::command]
#[specta::specta]
async fn search_memories(
    state: State<'_, AppState>,
    id: String,
    query: String,
    kind: Option<String>,
) -> CommandResult<Vec<MemoryView>> {
    commands::search_memories(&state, &id, &query, kind).await
}

/// Deletes one memory.
#[tauri::command]
#[specta::specta]
async fn delete_memory(state: State<'_, AppState>, memory_id: String) -> CommandResult<()> {
    commands::delete_memory(&state, &memory_id).await
}

/// An agent's recent steps.
#[tauri::command]
#[specta::specta]
async fn list_traces(
    state: State<'_, AppState>,
    id: String,
    limit: u32,
) -> CommandResult<Vec<TraceView>> {
    commands::list_traces(&state, &id, limit).await
}

/// Loads one step with its perception, recall and redacted prompt.
#[tauri::command]
#[specta::specta]
async fn get_trace(
    state: State<'_, AppState>,
    id: String,
    step_id: u32,
) -> CommandResult<TraceDetail> {
    commands::get_trace(&state, &id, step_id).await
}

/// Budget use in the current hour.
#[tauri::command]
#[specta::specta]
async fn usage_summary(state: State<'_, AppState>, id: String) -> CommandResult<UsageView> {
    commands::usage_summary(&state, &id).await
}

/// Current settings.
#[tauri::command]
#[specta::specta]
async fn get_settings(state: State<'_, AppState>) -> CommandResult<SettingsDto> {
    Ok(commands::get_settings(&state).await)
}

/// Saves settings.
#[tauri::command]
#[specta::specta]
async fn update_settings(
    state: State<'_, AppState>,
    settings: SettingsDto,
) -> CommandResult<SettingsDto> {
    commands::update_settings(&state, settings).await
}

/// Ready-made provider profiles.
#[tauri::command]
#[specta::specta]
fn provider_presets() -> Vec<ProviderPreset> {
    commands::provider_presets()
}

/// Saved provider profiles.
#[tauri::command]
#[specta::specta]
async fn list_providers(state: State<'_, AppState>) -> CommandResult<Vec<ProviderView>> {
    commands::list_providers(&state).await
}

/// Saves a provider profile; the key goes to the OS keychain.
#[tauri::command]
#[specta::specta]
async fn save_provider(
    state: State<'_, AppState>,
    input: ProviderInput,
    api_key: Option<String>,
) -> CommandResult<ProviderView> {
    commands::save_provider(&state, input, api_key).await
}

/// Deletes a provider profile and its key.
#[tauri::command]
#[specta::specta]
async fn delete_provider(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    commands::delete_provider(&state, &id).await
}

/// Tests a provider and lists its models.
#[tauri::command]
#[specta::specta]
async fn test_provider(
    state: State<'_, AppState>,
    input: ProviderInput,
    api_key: Option<String>,
    chat_model: Option<String>,
) -> CommandResult<Vec<String>> {
    commands::test_provider(&state, input, api_key, chat_model).await
}

/// The command set and its TypeScript export settings.
pub fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .error_handling(ErrorHandlingMode::Result)
        .commands(collect_commands![
            app_info,
            list_agents,
            get_agent,
            update_agent,
            export_soul,
            create_agent,
            delete_agent,
            list_memories,
            search_memories,
            delete_memory,
            list_traces,
            get_trace,
            usage_summary,
            get_settings,
            update_settings,
            provider_presets,
            list_providers,
            save_provider,
            delete_provider,
            test_provider,
        ])
}

/// The TypeScript the bindings file must contain.
pub fn typescript() -> Typescript {
    Typescript::default().header("// Generated by tauri-specta from src-tauri. Do not edit.\n")
}

/// Starts the desktop app.
pub fn run() {
    let builder = specta_builder();
    #[cfg(debug_assertions)]
    if let Err(err) = builder.export(typescript(), BINDINGS_PATH) {
        eprintln!("cannot export TypeScript bindings: {err}");
    }

    let app = tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            let data_dir = app.path().app_data_dir()?;
            let config = settings::load(&data_dir).map_err(|err| err.message)?;
            let keychain: Arc<dyn SecretStore> = Arc::new(OsKeychain::default());
            let (store, report) = tauri::async_runtime::block_on(Store::open_for_startup(
                &config,
                keychain.as_ref(),
            ))?;
            for agent in report.agents.iter().filter(|a| a.blocked.is_some()) {
                eprintln!("agent {} needs attention after startup", agent.id);
            }
            let saved_providers = providers::load(&data_dir).map_err(|err| err.message)?;
            app.manage(AppState {
                store,
                keychain,
                config: RwLock::new(config),
                data_dir,
                providers: RwLock::new(saved_providers),
            });
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(app) => app,
        Err(err) => panic!("A-WORLD desktop failed to start: {err}"),
    };
    app.run(|handle, event| {
        if let RunEvent::Exit = event
            && let Some(state) = handle.try_state::<AppState>()
        {
            tauri::async_runtime::block_on(commands::sleep_all(&state));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `src/bindings.ts` must match the Rust commands. Regenerate with
    /// `AWORLD_UPDATE_BINDINGS=1 cargo test -p aworld-desktop bindings`.
    #[test]
    fn bindings_are_up_to_date() {
        let committed = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(BINDINGS_PATH);
        if std::env::var_os("AWORLD_UPDATE_BINDINGS").is_some() {
            specta_builder()
                .export(typescript(), &committed)
                .unwrap_or_else(|err| panic!("cannot export bindings: {err}"));
        }
        let fresh =
            std::env::temp_dir().join(format!("aworld-bindings-{}.ts", uuid::Uuid::now_v7()));
        specta_builder()
            .export(typescript(), &fresh)
            .unwrap_or_else(|err| panic!("cannot export bindings: {err}"));
        let expected = std::fs::read_to_string(&fresh).unwrap_or_default();
        let _ = std::fs::remove_file(&fresh);
        let actual = std::fs::read_to_string(&committed).unwrap_or_default();
        assert!(
            actual == expected,
            "src/bindings.ts is out of date: run AWORLD_UPDATE_BINDINGS=1 cargo test -p aworld-desktop bindings"
        );
    }
}
