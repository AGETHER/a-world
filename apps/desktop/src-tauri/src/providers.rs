//! Provider profiles (PRODUCT_SPEC F1 step 4, F6): where an agent's mind runs.
//!
//! A profile names a backend (kind + base URL). Its API key, if any, lives only in the OS
//! keychain under `provider-key:<id>` and is never returned to the UI. An agent's soul stores
//! the profile ID (`meta.mind.provider`); a profile may name a second profile for embeddings,
//! so chat and embeddings can come from different backends (TECH_STACK) without changing the
//! soul schema. Profiles are kept in `providers.json` next to the settings.

use std::path::Path;
use std::time::Duration;

use aworld_mind::{
    AnthropicProvider, ApiKey, CompletionRequest, ConnectionTestError, LlmProvider, Message,
    OpenAiCompatibleProvider, ProviderConfig, ProviderError, ProviderKind,
};
use aworld_runtime::identity::SecretStore;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::dto::CommandError;

/// File name inside the app-data directory.
pub const PROVIDERS_FILE: &str = "providers.json";
/// How long a connection test may take.
pub const TEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_LABEL: usize = 40;

/// A stored provider profile. Contains no secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ProviderProfile {
    /// Stable ID referenced by agents (`meta.mind.provider`).
    pub id: String,
    /// Name shown in the UI.
    pub label: String,
    /// `openai_compatible` or `anthropic`.
    pub kind: String,
    /// API base URL.
    pub base_url: String,
    /// Another profile to use for embeddings; `None` uses this one.
    pub embedding_provider: Option<String>,
}

/// A profile as listed in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProviderView {
    /// The stored profile.
    pub profile: ProviderProfile,
    /// Whether an API key is stored in the keychain.
    pub has_key: bool,
    /// Whether the base URL points at this computer (no private data leaves it).
    pub local: bool,
}

/// Input for saving a profile. `id` is derived from the label for new profiles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ProviderInput {
    /// Existing profile ID when editing; `None` to create.
    pub id: Option<String>,
    /// Name shown in the UI.
    pub label: String,
    /// `openai_compatible` or `anthropic`.
    pub kind: String,
    /// API base URL.
    pub base_url: String,
    /// Profile to use for embeddings.
    pub embedding_provider: Option<String>,
}

/// A ready-made starting point for a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProviderPreset {
    /// Preset name.
    pub label: String,
    /// Backend kind.
    pub kind: String,
    /// Default base URL.
    pub base_url: String,
    /// Whether an API key is needed.
    pub needs_key: bool,
    /// Whether it runs on this computer.
    pub local: bool,
    /// A chat model to suggest; the user can change it.
    pub chat_model: Option<String>,
    /// An embedding model to suggest, when the backend offers one.
    pub embedding_model: Option<String>,
}

/// Ready-made profiles. Model names are suggestions; "Test connection" lists the real ones.
pub fn presets() -> Vec<ProviderPreset> {
    let p = |label: &str,
             kind: &str,
             base_url: &str,
             needs_key: bool,
             local: bool,
             chat: Option<&str>,
             embed: Option<&str>| ProviderPreset {
        label: label.to_owned(),
        kind: kind.to_owned(),
        base_url: base_url.to_owned(),
        needs_key,
        local,
        chat_model: chat.map(str::to_owned),
        embedding_model: embed.map(str::to_owned),
    };
    vec![
        p(
            "Ollama",
            "openai_compatible",
            "http://localhost:11434/v1",
            false,
            true,
            None,
            Some("nomic-embed-text:latest"),
        ),
        p(
            "LM Studio",
            "openai_compatible",
            "http://localhost:1234/v1",
            false,
            true,
            None,
            None,
        ),
        p(
            "llama.cpp server",
            "openai_compatible",
            "http://localhost:8080/v1",
            false,
            true,
            None,
            None,
        ),
        p(
            "MiniMax",
            "openai_compatible",
            "https://api.minimax.io/v1",
            true,
            false,
            Some("MiniMax-M3.1-Flash"),
            None,
        ),
        p(
            "OpenAI",
            "openai_compatible",
            "https://api.openai.com/v1",
            true,
            false,
            None,
            Some("text-embedding-3-small"),
        ),
        p(
            "OpenRouter",
            "openai_compatible",
            "https://openrouter.ai/api/v1",
            true,
            false,
            None,
            None,
        ),
        p(
            "Anthropic",
            "anthropic",
            "https://api.anthropic.com",
            true,
            false,
            None,
            None,
        ),
    ]
}

/// Keychain account holding a profile's API key.
pub fn key_account(id: &str) -> String {
    format!("provider-key:{id}")
}

fn parse_kind(kind: &str) -> Result<ProviderKind, CommandError> {
    match kind {
        "openai_compatible" => Ok(ProviderKind::OpenAiCompatible),
        "anthropic" => Ok(ProviderKind::Anthropic),
        _ => Err(CommandError::new("invalid", "unknown provider type").on("kind")),
    }
}

/// Whether `base_url` points at this computer.
pub fn is_local(base_url: &str) -> bool {
    let rest = base_url.split("://").nth(1).unwrap_or_default();
    if rest.starts_with("[::1]") {
        return true;
    }
    let host = rest.split(['/', ':']).next().unwrap_or_default();
    host == "localhost" || host == "127.0.0.1" || host.ends_with(".localhost")
}

/// Lower-case slug of a label: letters, digits and dashes.
fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// Backend settings for `profile`, without models.
pub fn backend(profile: &ProviderProfile, has_key: bool) -> Result<ProviderConfig, CommandError> {
    Ok(ProviderConfig {
        kind: parse_kind(&profile.kind)?,
        base_url: profile.base_url.clone(),
        chat_model: None,
        embedding_model: None,
        keychain_id: has_key.then(|| key_account(&profile.id)),
    })
}

/// Reads stored profiles; a missing file means none.
pub fn load(data_dir: &Path) -> Result<Vec<ProviderProfile>, CommandError> {
    match std::fs::read_to_string(data_dir.join(PROVIDERS_FILE)) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| {
            CommandError::new("storage", "providers.json is not valid; fix or remove it")
        }),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(CommandError::new("storage", "cannot read providers.json")),
    }
}

/// Writes profiles atomically.
pub fn store(data_dir: &Path, profiles: &[ProviderProfile]) -> Result<(), CommandError> {
    let json = serde_json::to_string_pretty(profiles)
        .map_err(|_| CommandError::new("storage", "cannot encode providers"))?;
    let file = data_dir.join(PROVIDERS_FILE);
    let tmp = file.with_extension("json.tmp");
    std::fs::create_dir_all(data_dir)
        .and_then(|()| std::fs::write(&tmp, json))
        .and_then(|()| std::fs::rename(&tmp, &file))
        .map_err(|_| CommandError::new("storage", "cannot write providers.json"))
}

/// Checks `input` against the other `profiles` and returns the profile to store.
pub fn validate(
    input: &ProviderInput,
    profiles: &[ProviderProfile],
) -> Result<ProviderProfile, CommandError> {
    let label = input.label.trim();
    if label.is_empty() || label.chars().count() > MAX_LABEL {
        return Err(CommandError::new("invalid", "name must be 1 to 40 characters").on("label"));
    }
    let kind = parse_kind(&input.kind)?;
    let id = match &input.id {
        Some(id) => {
            if !profiles.iter().any(|p| &p.id == id) {
                return Err(CommandError::new("not_found", "provider not found"));
            }
            id.clone()
        }
        None => {
            let id = slug(label);
            if id.is_empty() {
                return Err(
                    CommandError::new("invalid", "name needs a letter or digit").on("label")
                );
            }
            if profiles.iter().any(|p| p.id == id) {
                return Err(
                    CommandError::new("invalid", "a provider with this name exists").on("label"),
                );
            }
            id
        }
    };
    let profile = ProviderProfile {
        id,
        label: label.to_owned(),
        kind: input.kind.clone(),
        base_url: input.base_url.trim().trim_end_matches('/').to_owned(),
        embedding_provider: input.embedding_provider.clone().filter(|e| !e.is_empty()),
    };
    // The URL rules are the provider layer's own; a placeholder model satisfies the rest.
    let mut check = backend(&profile, false)?;
    check.chat_model = Some("check".to_owned());
    check
        .validate()
        .map_err(|err| CommandError::new("invalid", err.reason).on("base_url"))?;
    if let Some(embedding) = &profile.embedding_provider {
        let target = profiles
            .iter()
            .find(|p| &p.id == embedding && p.id != profile.id)
            .ok_or_else(|| {
                CommandError::new("invalid", "choose another saved provider for embeddings")
                    .on("embedding_provider")
            })?;
        if !parse_kind(&target.kind)?.supports_embeddings() {
            return Err(
                CommandError::new("invalid", "that provider cannot create embeddings")
                    .on("embedding_provider"),
            );
        }
    } else if !kind.supports_embeddings() {
        return Err(CommandError::new(
            "invalid",
            "this provider cannot create embeddings; choose a provider for embeddings",
        )
        .on("embedding_provider"));
    }
    Ok(profile)
}

/// Reads the stored key for `id`.
pub fn stored_key(keychain: &dyn SecretStore, id: &str) -> Result<Option<ApiKey>, CommandError> {
    let bytes = keychain
        .get(&key_account(id))
        .map_err(|_| CommandError::new("keychain", "the OS keychain could not be read"))?;
    Ok(bytes
        .and_then(|b| String::from_utf8(b).ok())
        .map(ApiKey::new))
}

fn test_error(err: ConnectionTestError) -> CommandError {
    match err {
        ConnectionTestError::ServerNotRunning => CommandError::new(
            "unreachable",
            "nothing answered at that address; is the server running?",
        ),
        ConnectionTestError::ModelNotPulled { model } => CommandError::new(
            "model",
            format!("the server does not list the model {model}"),
        ),
        ConnectionTestError::Provider(err) => provider_error(err),
    }
}

fn provider_error(err: ProviderError) -> CommandError {
    match err {
        ProviderError::Auth => CommandError::new("auth", "the API key was rejected").on("api_key"),
        ProviderError::Timeout => {
            CommandError::new("unreachable", "the provider did not answer in time")
        }
        other => CommandError::new("provider", other.to_string()),
    }
}

/// Contacts the backend and returns the model IDs it offers. For Anthropic, which has no
/// listing here, sends one tiny request to `chat_model` and returns it.
pub async fn test_connection(
    profile: &ProviderProfile,
    api_key: Option<ApiKey>,
    chat_model: Option<String>,
) -> Result<Vec<String>, CommandError> {
    let mut config = backend(profile, false)?;
    match config.kind {
        ProviderKind::OpenAiCompatible => {
            // No models yet: the point of the test is to list them.
            let provider = OpenAiCompatibleProvider::for_listing(
                config.base_url.clone(),
                api_key,
                TEST_TIMEOUT,
            )
            .map_err(|err| CommandError::new("invalid", err.to_string()).on("base_url"))?;
            let mut models = provider.test_connection().await.map_err(test_error)?;
            models.sort();
            Ok(models)
        }
        ProviderKind::Anthropic => {
            let model = chat_model.filter(|m| !m.trim().is_empty()).ok_or_else(|| {
                CommandError::new("invalid", "enter a chat model to test").on("chat_model")
            })?;
            let api_key = api_key.ok_or_else(|| {
                CommandError::new("invalid", "an API key is required").on("api_key")
            })?;
            config.chat_model = Some(model.clone());
            let provider = AnthropicProvider::from_config(&config, api_key, TEST_TIMEOUT)
                .map_err(|err| CommandError::new("invalid", err.to_string()))?;
            let request = CompletionRequest {
                messages: vec![Message::user("Reply with OK.")],
                max_tokens: 5,
                temperature: None,
                json_output: false,
            };
            provider.complete(request).await.map_err(provider_error)?;
            Ok(vec![model])
        }
    }
}

#[cfg(test)]
mod tests;
