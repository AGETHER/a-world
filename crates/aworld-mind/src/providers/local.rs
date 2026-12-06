//! Local presets for the OpenAI-compatible provider.

use std::time::Duration;

use crate::provider::{ProviderConfig, ProviderError, ProviderKind};

use super::{OpenAiCompatibleProvider, ProviderInitError};

/// Default per-request timeout for local servers, including time to load a model.
pub const DEFAULT_LOCAL_TIMEOUT: Duration = Duration::from_secs(120);

/// Default connection settings for an unauthenticated local server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalModelPreset {
    /// Ollama on port 11434.
    Ollama,
    /// llama.cpp server on port 8080.
    LlamaCpp,
    /// LM Studio on port 1234.
    LmStudio,
}

impl LocalModelPreset {
    /// Returns a provider config using the server's default loopback URL and no keychain entry.
    pub fn config(
        self,
        chat_model: Option<String>,
        embedding_model: Option<String>,
    ) -> ProviderConfig {
        let base_url = match self {
            Self::Ollama => "http://localhost:11434/v1",
            Self::LlamaCpp => "http://localhost:8080/v1",
            Self::LmStudio => "http://localhost:1234/v1",
        };
        ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: base_url.to_owned(),
            chat_model,
            embedding_model,
            keychain_id: None,
        }
    }

    /// Builds a provider without an API key. Pass `None` to use [`DEFAULT_LOCAL_TIMEOUT`].
    pub fn build(
        self,
        chat_model: Option<String>,
        embedding_model: Option<String>,
        timeout: Option<Duration>,
    ) -> Result<OpenAiCompatibleProvider, ProviderInitError> {
        let config = self.config(chat_model, embedding_model);
        OpenAiCompatibleProvider::from_config(
            &config,
            None,
            timeout.unwrap_or(DEFAULT_LOCAL_TIMEOUT),
        )
    }
}

/// Failures from checking an OpenAI-compatible connection and its configured models.
///
/// Kept separate from inference errors so runtime retry behavior stays unchanged.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ConnectionTestError {
    /// The TCP connection was refused.
    #[error("server not running (connection refused)")]
    ServerNotRunning,
    /// The configured model ID is absent from the server's model list.
    #[error("model not pulled: {model}")]
    ModelNotPulled {
        /// The configured model ID that was missing.
        model: String,
    },
    /// Another provider failure occurred while listing models.
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

pub(super) fn map_connection_error(error: &reqwest::Error) -> ConnectionTestError {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(cause) = source {
        if cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::ConnectionRefused)
        {
            return ConnectionTestError::ServerNotRunning;
        }
        source = cause.source();
    }
    super::map_transport_error(error).into()
}
