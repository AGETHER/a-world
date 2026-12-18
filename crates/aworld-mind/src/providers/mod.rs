//! Concrete [`LlmProvider`] implementations (ARCHITECTURE §8).
//!
//! Two HTTP providers are included for the MVP:
//! - [`OpenAiCompatibleProvider`] — chat completions and embeddings over the OpenAI-compatible
//!   HTTP API (Ollama, llama.cpp server, LM Studio, vLLM, OpenAI, OpenRouter, …).
//! - [`AnthropicProvider`] — native Anthropic Messages API (chat only; embeddings return
//!   [`ProviderError::Unsupported`]).
//!
//! # Secret handling
//!
//! `aworld-mind` stores no state and performs no OS keychain I/O (ARCHITECTURE §2). Callers supply
//! secrets via [`ApiKey`] (`Redacted<String>` from `aworld-core`) or through an [`ApiKeyResolver`]
//! implemented by `aworld-runtime` over its keychain backend. API keys are attached only to
//! sensitive HTTP headers and never appear in `Debug`, `Display`, errors, or logs.
//!
//! # Token usage estimation
//!
//! Both providers read exact token counts from the backend response when present. When a backend
//! omits `usage` (or either count), missing values are estimated using a `ceil(chars / 4)`
//! heuristic (`0` for empty text) and logged at `debug` level with `usage_estimated = true`.

pub mod anthropic;
mod local;
pub mod openai_compat;

use std::time::Duration;

use aworld_core::{Redacted, ValidationError};
use reqwest::header::HeaderValue;

use crate::provider::{LlmProvider, Message, ProviderConfig, ProviderError, ProviderKind};

pub use anthropic::AnthropicProvider;
pub use local::{ConnectionTestError, DEFAULT_LOCAL_TIMEOUT, LocalModelPreset};
pub use openai_compat::OpenAiCompatibleProvider;

/// Default per-request HTTP timeout for cloud provider calls.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Redacted API key passed in from the caller or an [`ApiKeyResolver`].
///
/// Wraps `String` in [`Redacted`] so `Debug` and `Display` always render `<redacted>`.
pub type ApiKey = Redacted<String>;

/// Resolves an API key for a [`ProviderConfig::keychain_id`] from an external secret store.
///
/// `aworld-mind` does not access storage or the OS keychain directly (ARCHITECTURE §2,
/// docs/SECURITY.md §2). `aworld-runtime` implements this trait over its `SecretStore`.
pub trait ApiKeyResolver: Send + Sync {
    /// Loads the secret stored under `keychain_id`, returning `Ok(None)` if no entry exists.
    fn resolve(&self, keychain_id: &str) -> Result<Option<ApiKey>, ProviderInitError>;
}

/// Errors returned while constructing an HTTP [`LlmProvider`].
///
/// Messages are static or field-scoped and never include API keys or raw upstream payloads.
#[derive(Debug, thiserror::Error)]
pub enum ProviderInitError {
    /// The provider configuration failed validation.
    #[error("invalid provider configuration: {0}")]
    InvalidConfig(#[from] ValidationError),
    /// The configuration specifies a different [`ProviderKind`] than expected.
    #[error("provider kind mismatch: expected {expected:?}, got {actual:?}")]
    KindMismatch {
        /// Kind expected by the constructor.
        expected: ProviderKind,
        /// Kind present in the configuration.
        actual: ProviderKind,
    },
    /// A required API key was missing or unavailable in the secret store.
    #[error("missing or unreadable API key")]
    MissingApiKey,
    /// The API key is blank or cannot be encoded in an HTTP header.
    #[error("invalid API key format")]
    InvalidApiKey,
    /// The underlying HTTP client could not be initialized.
    #[error("failed to initialize HTTP client")]
    HttpClient,
}

/// Constructs the [`LlmProvider`] matching `config.kind`.
///
/// Local OpenAI-compatible backends may pass `api_key = None`. Anthropic requires `Some(api_key)`.
pub fn build_provider(
    config: &ProviderConfig,
    api_key: Option<ApiKey>,
    timeout: Duration,
) -> Result<Box<dyn LlmProvider>, ProviderInitError> {
    match config.kind {
        ProviderKind::OpenAiCompatible => Ok(Box::new(OpenAiCompatibleProvider::from_config(
            config, api_key, timeout,
        )?)),
        ProviderKind::Anthropic => {
            let api_key = api_key.ok_or(ProviderInitError::MissingApiKey)?;
            Ok(Box::new(AnthropicProvider::from_config(
                config, api_key, timeout,
            )?))
        }
    }
}

/// Resolves any configured [`ProviderConfig::keychain_id`] through `resolver` and builds the
/// corresponding [`LlmProvider`].
pub fn build_provider_with_resolver(
    config: &ProviderConfig,
    resolver: &dyn ApiKeyResolver,
    timeout: Duration,
) -> Result<Box<dyn LlmProvider>, ProviderInitError> {
    let api_key = match config.keychain_id.as_deref() {
        Some(keychain_id) => Some(
            resolver
                .resolve(keychain_id)?
                .ok_or(ProviderInitError::MissingApiKey)?,
        ),
        None => None,
    };
    build_provider(config, api_key, timeout)
}

pub(crate) fn build_http_client(timeout: Duration) -> Result<reqwest::Client, ProviderInitError> {
    if timeout.is_zero() {
        return Err(ValidationError::new("timeout", "must be greater than 0").into());
    }
    reqwest::Client::builder()
        .timeout(timeout)
        // Never follow redirects: reqwest strips `Authorization` across origins but not
        // provider headers such as `x-api-key`, and the private prompt body would be sent
        // to a host the user never configured. A 3xx is reported as an error instead.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| ProviderInitError::HttpClient)
}

pub(crate) fn validate_api_key_header(
    api_key: &ApiKey,
    prefix: &str,
) -> Result<HeaderValue, ProviderInitError> {
    let raw = api_key.expose();
    if raw.trim().is_empty() {
        return Err(ProviderInitError::InvalidApiKey);
    }
    let formatted = if prefix.is_empty() {
        raw.to_owned()
    } else {
        format!("{prefix}{raw}")
    };
    let mut header =
        HeaderValue::from_str(&formatted).map_err(|_| ProviderInitError::InvalidApiKey)?;
    header.set_sensitive(true);
    Ok(header)
}

/// Estimates token count using `ceil(chars / 4)`, returning `0` for empty text.
///
/// Used only when a provider response omits token usage counts.
pub(crate) fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    u32::try_from(chars.div_ceil(4)).unwrap_or(u32::MAX)
}

/// Estimates input tokens across all messages in a [`crate::CompletionRequest`].
pub(crate) fn estimate_request_input_tokens(messages: &[Message]) -> u32 {
    let total_chars: usize = messages.iter().map(|m| m.content.chars().count()).sum();
    u32::try_from(total_chars.div_ceil(4)).unwrap_or(u32::MAX)
}

/// Largest provider response body read into memory (16 MiB). A batch of large embeddings stays
/// far below it; a larger body is refused instead of being buffered.
pub(crate) const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Reads a response body of at most [`MAX_RESPONSE_BYTES`]. A larger body, announced by
/// `Content-Length` or found while streaming, is refused as [`ProviderError::InvalidResponse`]
/// without reading the rest.
pub(crate) async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, ProviderError> {
    let limit = MAX_RESPONSE_BYTES;
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err(ProviderError::InvalidResponse);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| map_transport_error(&err))?
    {
        if body.len() + chunk.len() > limit {
            return Err(ProviderError::InvalidResponse);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(crate) fn map_transport_error(err: &reqwest::Error) -> ProviderError {
    if err.is_timeout() {
        ProviderError::Timeout
    } else if err.is_body() || err.is_decode() {
        ProviderError::InvalidResponse
    } else {
        ProviderError::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use super::{
        ApiKey, ApiKeyResolver, ProviderInitError, build_provider, build_provider_with_resolver,
        estimate_request_input_tokens, estimate_tokens,
    };
    use crate::provider::{Message, ProviderConfig, ProviderKind};

    struct MapKeyResolver(HashMap<String, String>);

    impl ApiKeyResolver for MapKeyResolver {
        fn resolve(&self, keychain_id: &str) -> Result<Option<ApiKey>, ProviderInitError> {
            Ok(self
                .0
                .get(keychain_id)
                .map(|secret| ApiKey::new(secret.clone())))
        }
    }

    #[test]
    fn token_estimation_uses_ceil_chars_div_four() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("a"), 1);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(
            estimate_request_input_tokens(&[Message::system("1234"), Message::user("56789")]),
            3
        );
    }

    #[test]
    fn build_provider_and_resolver_enforce_key_and_timeout_rules() {
        let mut keys = HashMap::new();
        keys.insert(
            "anthropic-ref".to_owned(),
            "sk-ant-test-secret-0001".to_owned(),
        );
        let resolver = MapKeyResolver(keys);

        let local_cfg = ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: "http://127.0.0.1:11434/v1".to_owned(),
            chat_model: Some("llama3.2".to_owned()),
            embedding_model: None,
            keychain_id: None,
        };
        assert!(
            build_provider_with_resolver(&local_cfg, &resolver, Duration::from_secs(5)).is_ok()
        );

        let zero_timeout = build_provider(&local_cfg, None, Duration::ZERO);
        assert!(matches!(
            zero_timeout,
            Err(ProviderInitError::InvalidConfig(err)) if err.field == "timeout"
        ));

        let anthropic_no_ref = ProviderConfig {
            kind: ProviderKind::Anthropic,
            base_url: "https://api.anthropic.com".to_owned(),
            chat_model: Some("claude-sonnet-4-5".to_owned()),
            embedding_model: None,
            keychain_id: None,
        };
        assert!(matches!(
            build_provider_with_resolver(&anthropic_no_ref, &resolver, Duration::from_secs(5)),
            Err(ProviderInitError::MissingApiKey)
        ));

        let anthropic_missing_entry = ProviderConfig {
            keychain_id: Some("missing-ref".to_owned()),
            ..anthropic_no_ref.clone()
        };
        assert!(matches!(
            build_provider_with_resolver(
                &anthropic_missing_entry,
                &resolver,
                Duration::from_secs(5)
            ),
            Err(ProviderInitError::MissingApiKey)
        ));

        let anthropic_valid = ProviderConfig {
            keychain_id: Some("anthropic-ref".to_owned()),
            ..anthropic_no_ref
        };
        assert!(
            build_provider_with_resolver(&anthropic_valid, &resolver, Duration::from_secs(5))
                .is_ok()
        );
    }
}
