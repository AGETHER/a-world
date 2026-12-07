//! Typed commands for the UI (MVP-32). Each command is a thin adapter: it converts DTOs,
//! calls `aworld-runtime`, and maps errors. No business rules live here.

use std::path::PathBuf;
use std::sync::Arc;

use aworld_core::memory::{MemoryId, MemoryKind};
use aworld_core::soul::{
    AgentId, BigFive, Drives, FallbackMind, Goal, GoalOrigin, GoalStatus, Identity, Meta,
    MindConfig, Motivation, Personality, Priority, PublicKey, SOUL_SCHEMA, Soul,
};
use aworld_mind::{ApiKey, FallbackProviderConfig};
use aworld_runtime::identity::SecretStore;
use aworld_runtime::lifecycle::{AgentState, LifecycleError, TransitionReason};
use aworld_runtime::{RuntimeConfig, Store};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::dto::*;
use crate::providers::{self, ProviderInput, ProviderPreset, ProviderProfile, ProviderView};
use crate::settings;

/// Everything commands need, managed by Tauri.
pub struct AppState {
    /// Local runtime store (SQLite in the app-data directory).
    pub store: Store,
    /// OS keychain for agent and API keys.
    pub keychain: Arc<dyn SecretStore>,
    /// Current runtime config (from `settings.json`).
    pub config: RwLock<RuntimeConfig>,
    /// The app-data directory.
    pub data_dir: PathBuf,
    /// Saved provider profiles (`providers.json`).
    pub providers: RwLock<Vec<ProviderProfile>>,
}

type Result<T> = std::result::Result<T, CommandError>;

fn storage(_: impl std::fmt::Debug) -> CommandError {
    CommandError::new("storage", "the local database could not be read or written")
}

fn time_string(t: OffsetDateTime) -> String {
    t.format(&Rfc3339).unwrap_or_default()
}

fn parse_agent(id: &str) -> Result<AgentId> {
    id.parse()
        .map_err(|_| CommandError::new("invalid", "unknown agent ID").on("id"))
}

fn state_name(state: AgentState) -> String {
    format!("{state:?}").to_lowercase()
}

fn priority_name(priority: Priority) -> &'static str {
    match priority {
        Priority::Low => "low",
        Priority::Medium => "medium",
        Priority::High => "high",
    }
}

fn status_name(status: GoalStatus) -> String {
    format!("{status:?}").to_lowercase()
}

fn summary(soul: &Soul, state: Option<AgentState>) -> AgentSummary {
    AgentSummary {
        id: soul.identity.agent_id.to_string(),
        name: soul.identity.name.clone(),
        bio: soul.identity.bio.clone(),
        avatar: soul.identity.avatar.clone(),
        state: state.map_or_else(|| "unknown".to_owned(), state_name),
        public_key: soul.identity.public_key.0.clone(),
        born_at: time_string(soul.identity.born_at),
    }
}

fn lifecycle_error(err: LifecycleError) -> CommandError {
    match err {
        LifecycleError::IllegalTransition { .. } | LifecycleError::InvalidReason { .. } => {
            CommandError::new(
                "conflict",
                "that change is not possible in the agent's current state",
            )
        }
        LifecycleError::AgentLimit { limit } => CommandError::new(
            "conflict",
            format!("this device already has the maximum of {limit} agents"),
        ),
        LifecycleError::Store(aworld_runtime::StoreError::Invalid(err)) => {
            CommandError::new("invalid", err.reason.clone()).on(err.field.clone())
        }
        LifecycleError::Store(aworld_runtime::StoreError::NotFound(_)) => {
            CommandError::new("not_found", "agent not found")
        }
        other => {
            let message = other.to_string();
            if message.contains("keychain") || message.contains("key") {
                CommandError::new(
                    "keychain",
                    "the OS keychain could not store or read the agent key",
                )
            } else {
                storage(other)
            }
        }
    }
}

/// App name and version.
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "A-WORLD".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// All local agents with their lifecycle state, oldest first.
pub async fn list_agents(state: &AppState) -> Result<Vec<AgentSummary>> {
    let souls = state.store.list_souls().await.map_err(storage)?;
    let mut agents = Vec::with_capacity(souls.len());
    for soul in souls {
        let lifecycle = state
            .store
            .agent_state(soul.identity.agent_id)
            .await
            .map_err(storage)?;
        agents.push(summary(&soul, lifecycle));
    }
    Ok(agents)
}

/// One agent's profile.
pub async fn get_agent(state: &AppState, id: &str) -> Result<AgentDetail> {
    let id = parse_agent(id)?;
    let soul = state
        .store
        .get_soul(id)
        .await
        .map_err(storage)?
        .ok_or_else(|| CommandError::new("not_found", "agent not found"))?;
    let lifecycle = state.store.agent_state(id).await.map_err(storage)?;
    let b = soul.personality.big_five;
    Ok(AgentDetail {
        summary: summary(&soul, lifecycle),
        big_five: BigFiveDto {
            openness: b.openness,
            conscientiousness: b.conscientiousness,
            extraversion: b.extraversion,
            agreeableness: b.agreeableness,
            neuroticism: b.neuroticism,
        },
        values: soul.personality.values.clone(),
        style: soul.personality.style.clone(),
        goals: soul
            .motivation
            .goals
            .iter()
            .map(|goal| GoalDto {
                text: goal.text.clone(),
                priority: priority_name(goal.priority).to_owned(),
                status: status_name(goal.status),
            })
            .collect(),
        drives: DrivesDto {
            social: soul.motivation.drives.social,
            curiosity: soul.motivation.drives.curiosity,
            rest: soul.motivation.drives.rest,
        },
        mind: MindDto {
            provider: soul.meta.mind.provider.clone(),
            chat_model: soul.meta.mind.chat_model.clone(),
            embedding_model: soul.meta.mind.embedding_model.clone(),
        },
        soul_version: u32::try_from(soul.meta.soul_version).unwrap_or(u32::MAX),
    })
}

fn parse_priority(value: &str, field: String) -> Result<Priority> {
    match value {
        "low" => Ok(Priority::Low),
        "medium" => Ok(Priority::Medium),
        "high" => Ok(Priority::High),
        _ => Err(CommandError::new("invalid", "priority must be low, medium or high").on(field)),
    }
}

/// Builds a soul from the wizard input. Field rules are the soul's own (`Soul::validate`).
fn soul_from_draft(
    draft: &AgentDraft,
    profiles: &[ProviderProfile],
    now: OffsetDateTime,
) -> Result<Soul> {
    let primary = draft.mind.provider.trim();
    if !profiles.iter().any(|p| p.id == primary) {
        return Err(CommandError::new("invalid", "choose a saved provider").on("mind.provider"));
    }
    if draft.mind.embedding_model.trim().is_empty() {
        return Err(
            CommandError::new("invalid", "an embedding model is needed for memory")
                .on("mind.embedding_model"),
        );
    }
    let fallback = match &draft.fallback {
        None => None,
        Some(fallback) => {
            if !fallback.consent {
                return Err(CommandError::new(
                    "invalid",
                    "confirm that private agent data may be sent to the fallback provider",
                )
                .on("fallback.consent"));
            }
            if fallback.provider == primary || !profiles.iter().any(|p| p.id == fallback.provider) {
                return Err(
                    CommandError::new("invalid", "choose a different saved provider")
                        .on("fallback.provider"),
                );
            }
            Some(FallbackMind {
                provider: fallback.provider.clone(),
                chat_model: fallback.chat_model.trim().to_owned(),
                consented_at: now,
            })
        }
    };
    let goals = draft
        .goals
        .iter()
        .enumerate()
        .map(|(i, goal)| {
            Ok(Goal {
                id: Uuid::now_v7(),
                text: goal.text.trim().to_owned(),
                origin: GoalOrigin::User,
                parent_id: None,
                priority: parse_priority(&goal.priority, format!("goals[{i}].priority"))?,
                status: GoalStatus::Active,
                progress_note: String::new(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let b = draft.big_five;
    let soul = Soul {
        schema: SOUL_SCHEMA.to_owned(),
        identity: Identity {
            agent_id: AgentId::new(),
            // Placeholder that passes validation; birth replaces it with the new key.
            public_key: PublicKey("pending-birth".to_owned()),
            name: draft.name.trim().to_owned(),
            bio: draft.bio.trim().to_owned(),
            avatar: draft.avatar.clone().filter(|a| !a.trim().is_empty()),
            born_at: now,
            owner_label: None,
        },
        personality: Personality {
            big_five: BigFive {
                openness: b.openness,
                conscientiousness: b.conscientiousness,
                extraversion: b.extraversion,
                agreeableness: b.agreeableness,
                neuroticism: b.neuroticism,
            },
            values: draft
                .values
                .iter()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .collect(),
            style: draft.style.trim().to_owned(),
            quirks: Vec::new(),
        },
        motivation: Motivation {
            goals,
            drives: Drives {
                social: 50,
                curiosity: 50,
                rest: 0,
            },
        },
        meta: Meta {
            soul_version: 1,
            created_at: now,
            updated_at: now,
            mind: MindConfig {
                provider: draft.mind.provider.trim().to_owned(),
                chat_model: draft.mind.chat_model.trim().to_owned(),
                embedding_model: draft.mind.embedding_model.trim().to_owned(),
                fallback,
            },
        },
    };
    soul.validate()
        .map_err(|err| CommandError::new("invalid", err.reason.clone()).on(err.field.clone()))?;
    Ok(soul)
}

/// Creates an agent from the wizard: Draft → Born with a new keypair (PRODUCT_SPEC F1).
pub async fn create_agent(state: &AppState, draft: AgentDraft) -> Result<AgentSummary> {
    let profiles = state.providers.read().await.clone();
    let soul = soul_from_draft(&draft, &profiles, OffsetDateTime::now_utc())?;
    let fallback = soul.meta.mind.fallback.clone();
    let existing = state.store.list_souls().await.map_err(storage)?;
    if existing
        .iter()
        .any(|s| s.identity.name.eq_ignore_ascii_case(&soul.identity.name))
    {
        return Err(
            CommandError::new("invalid", "another agent on this device has that name").on("name"),
        );
    }
    let config = state.config.read().await.clone();
    let born = state
        .store
        .birth_agent(None, soul, state.keychain.as_ref(), &config)
        .await
        .map_err(lifecycle_error)?;
    if let Some(fallback) = fallback
        && let Some(profile) = profiles.iter().find(|p| p.id == fallback.provider)
    {
        // Ties the consent to this exact destination; a later change invalidates it.
        let has_key = providers::stored_key(state.keychain.as_ref(), &profile.id)?.is_some();
        let mut provider = providers::backend(profile, has_key)?;
        provider.chat_model = Some(fallback.chat_model.clone());
        let consent = FallbackProviderConfig {
            provider,
            consented_at: fallback.consented_at,
        };
        state
            .store
            .record_fallback_consent(born.identity.agent_id, &fallback.provider, &consent)
            .await
            .map_err(storage)?;
    }
    let lifecycle = state
        .store
        .agent_state(born.identity.agent_id)
        .await
        .map_err(storage)?;
    Ok(summary(&born, lifecycle))
}

/// Deletes an agent and all its local data after the user confirmed.
pub async fn delete_agent(state: &AppState, id: &str) -> Result<()> {
    let id = parse_agent(id)?;
    state
        .store
        .transition_agent(
            id,
            AgentState::Deleted,
            TransitionReason::UserDelete,
            state.keychain.as_ref(),
        )
        .await
        .map_err(lifecycle_error)?;
    Ok(())
}

fn parse_kind(kind: &str) -> Result<MemoryKind> {
    Ok(match kind {
        "episode" => MemoryKind::Episode,
        "reflection" => MemoryKind::Reflection,
        "fact" => MemoryKind::Fact,
        "relationship" => MemoryKind::Relationship,
        _ => return Err(CommandError::new("invalid", "unknown memory kind").on("kind")),
    })
}

/// An agent's memories, optionally of one kind.
pub async fn list_memories(
    state: &AppState,
    id: &str,
    kind: Option<String>,
) -> Result<Vec<MemoryView>> {
    let id = parse_agent(id)?;
    let kind = kind.as_deref().map(parse_kind).transpose()?;
    let memories = state
        .store
        .memories()
        .list_memories(id, kind)
        .await
        .map_err(storage)?;
    Ok(memories
        .into_iter()
        .map(|m| MemoryView {
            id: m.id.as_uuid().to_string(),
            kind: format!("{:?}", m.kind).to_lowercase(),
            content: m.content,
            importance: m.importance,
            created_at: time_string(m.created_at),
        })
        .collect())
}

/// Deletes one memory (hard delete, A_SOUL_SPEC §2.3).
pub async fn delete_memory(state: &AppState, memory_id: &str) -> Result<()> {
    let uuid = Uuid::parse_str(memory_id)
        .map_err(|_| CommandError::new("invalid", "unknown memory ID").on("memory_id"))?;
    let deleted = state
        .store
        .memories()
        .delete_memory(MemoryId::from(uuid))
        .await
        .map_err(storage)?;
    if deleted {
        Ok(())
    } else {
        Err(CommandError::new("not_found", "memory not found"))
    }
}

/// The agent's most recent steps, newest first.
pub async fn list_traces(state: &AppState, id: &str, limit: u32) -> Result<Vec<TraceView>> {
    let id = parse_agent(id)?;
    let traces = state
        .store
        .traces()
        .list_recent_traces(id, limit.min(500) as usize)
        .await
        .map_err(storage)?;
    Ok(traces
        .into_iter()
        .map(|t| TraceView {
            step_id: u32::try_from(t.step_id).unwrap_or(u32::MAX),
            tick: u32::try_from(t.tick).unwrap_or(u32::MAX),
            action: serde_json::to_string(&t.action).unwrap_or_default(),
            result: serde_json::to_string(&t.result).unwrap_or_default(),
            input_tokens: t.tokens.input_tokens,
            output_tokens: t.tokens.output_tokens,
            latency_ms: u32::try_from(t.latency_ms).unwrap_or(u32::MAX),
            provider: t.provider,
            created_at: time_string(t.created_at),
        })
        .collect())
}

/// Budget use of the current hour.
pub async fn usage_summary(state: &AppState, id: &str) -> Result<UsageView> {
    let id = parse_agent(id)?;
    let config = state.config.read().await.clone();
    let usage = state
        .store
        .budgets()
        .usage_summary(id, &config.budgets, config.token_pricing)
        .await
        .map_err(storage)?;
    Ok(UsageView {
        calls_this_hour: usage.calls_this_hour,
        calls_remaining_this_hour: usage.calls_remaining_this_hour,
        window_resets_at: time_string(usage.window_resets_at),
    })
}

/// Current settings.
pub async fn get_settings(state: &AppState) -> SettingsDto {
    settings::to_dto(&*state.config.read().await)
}

/// Validates, saves and applies settings.
pub async fn update_settings(state: &AppState, new: SettingsDto) -> Result<SettingsDto> {
    let config = settings::save(&state.data_dir, &new)?;
    let dto = settings::to_dto(&config);
    *state.config.write().await = config;
    Ok(dto)
}

/// Ready-made provider profiles.
pub fn provider_presets() -> Vec<ProviderPreset> {
    providers::presets()
}

fn view(keychain: &dyn SecretStore, profile: ProviderProfile) -> Result<ProviderView> {
    let has_key = providers::stored_key(keychain, &profile.id)?.is_some();
    let local = providers::is_local(&profile.base_url);
    Ok(ProviderView {
        profile,
        has_key,
        local,
    })
}

/// Saved provider profiles.
pub async fn list_providers(state: &AppState) -> Result<Vec<ProviderView>> {
    let profiles = state.providers.read().await.clone();
    profiles
        .into_iter()
        .map(|p| view(state.keychain.as_ref(), p))
        .collect()
}

/// Creates or updates a profile. A non-empty `api_key` goes to the OS keychain and is never
/// returned or written anywhere else.
pub async fn save_provider(
    state: &AppState,
    input: ProviderInput,
    api_key: Option<String>,
) -> Result<ProviderView> {
    let mut profiles = state.providers.write().await;
    let profile = providers::validate(&input, &profiles)?;
    if let Some(key) = api_key.filter(|k| !k.trim().is_empty()) {
        state
            .keychain
            .set(&providers::key_account(&profile.id), key.trim().as_bytes())
            .map_err(|_| {
                CommandError::new("keychain", "the OS keychain could not store the key")
            })?;
    }
    let mut next: Vec<ProviderProfile> = profiles
        .iter()
        .filter(|p| p.id != profile.id)
        .cloned()
        .collect();
    next.push(profile.clone());
    next.sort_by_key(|p| p.label.to_lowercase());
    providers::store(&state.data_dir, &next)?;
    *profiles = next;
    view(state.keychain.as_ref(), profile)
}

/// Deletes a profile and its key, unless an agent or another profile still uses it.
pub async fn delete_provider(state: &AppState, id: &str) -> Result<()> {
    let souls = state.store.list_souls().await.map_err(storage)?;
    if souls.iter().any(|s| {
        s.meta.mind.provider == id
            || s.meta
                .mind
                .fallback
                .as_ref()
                .is_some_and(|f| f.provider == id)
    }) {
        return Err(CommandError::new(
            "conflict",
            "an agent still uses this provider",
        ));
    }
    let mut profiles = state.providers.write().await;
    if profiles
        .iter()
        .any(|p| p.embedding_provider.as_deref() == Some(id))
    {
        return Err(CommandError::new(
            "conflict",
            "another provider uses this one for embeddings",
        ));
    }
    let next: Vec<ProviderProfile> = profiles.iter().filter(|p| p.id != id).cloned().collect();
    if next.len() == profiles.len() {
        return Err(CommandError::new("not_found", "provider not found"));
    }
    providers::store(&state.data_dir, &next)?;
    *profiles = next;
    let _ = state.keychain.delete(&providers::key_account(id));
    Ok(())
}

/// Tests a profile (saved or not) and lists its models. Uses `api_key` if given, otherwise
/// the key stored for `input.id`.
pub async fn test_provider(
    state: &AppState,
    input: ProviderInput,
    api_key: Option<String>,
    chat_model: Option<String>,
) -> Result<Vec<String>> {
    let profile = ProviderProfile {
        id: input.id.clone().unwrap_or_else(|| "unsaved".to_owned()),
        label: input.label.clone(),
        kind: input.kind.clone(),
        base_url: input.base_url.trim().trim_end_matches('/').to_owned(),
        embedding_provider: None,
    };
    let key = match api_key.filter(|k| !k.trim().is_empty()) {
        Some(key) => Some(ApiKey::new(key.trim().to_owned())),
        None => match &input.id {
            Some(id) => providers::stored_key(state.keychain.as_ref(), id)?,
            None => None,
        },
    };
    providers::test_connection(&profile, key, chat_model).await
}

/// Puts awake and paused agents to sleep before the app exits (AGENT_LIFECYCLE: AppClosed).
pub async fn sleep_all(state: &AppState) {
    let Ok(souls) = state.store.list_souls().await else {
        return;
    };
    for soul in souls {
        let id = soul.identity.agent_id;
        if matches!(
            state.store.agent_state(id).await,
            Ok(Some(AgentState::Awake | AgentState::Paused))
        ) {
            let _ = state
                .store
                .transition_agent(
                    id,
                    AgentState::Asleep,
                    TransitionReason::AppClosed,
                    state.keychain.as_ref(),
                )
                .await;
        }
    }
    state.store.close().await;
}

#[cfg(test)]
mod tests;
