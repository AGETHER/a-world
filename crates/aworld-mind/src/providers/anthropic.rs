//! Native Anthropic Messages API [`LlmProvider`] (ARCHITECTURE §8).
//!
//! Supports chat completions via `POST /v1/messages`. Anthropic does not provide an embeddings
//! endpoint, so [`LlmProvider::embed`] returns [`ProviderError::Unsupported`]. All wire
//! request/response types remain private to this module (PROJECT_RULES §8).

use std::{
    fmt,
    time::{Duration, Instant},
};

use aworld_core::{Redacted, ValidationError};
use reqwest::{StatusCode, header::HeaderValue};
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::provider::{
    Completion, CompletionRequest, Embedding, LlmProvider, ProviderConfig, ProviderError,
    ProviderFuture, ProviderKind, Role, TokenUsage,
};

use super::{
    ApiKey, ProviderInitError, build_http_client, estimate_request_input_tokens, estimate_tokens,
    map_transport_error, validate_api_key_header,
};

/// Default `anthropic-version` header sent to the Messages API.
pub const DEFAULT_API_VERSION: &str = "2023-06-01";

const JSON_OUTPUT_INSTRUCTION: &str = "Respond with valid JSON only. Do not include markdown code fences or any text outside the JSON value.";

/// HTTP client implementing [`LlmProvider`] against Anthropic's native Messages API.
///
/// # Mapping provider-neutral requests
///
/// - [`Role::System`] messages are extracted from [`CompletionRequest::messages`], joined with
///   `"\n\n"`, and sent in the top-level `system` field.
/// - Remaining [`Role::User`] and [`Role::Assistant`] messages are sent in `messages`.
/// - When [`CompletionRequest::json_output`] is `true`, a concise JSON-only instruction is
///   appended to the top-level `system` prompt. System-prompt guidance is used instead of an
///   assistant `{` prefill so it works uniformly across Claude model generations, supports JSON
///   arrays as well as objects, and avoids corrupting conversations ending in an assistant turn.
/// - [`LlmProvider::embed`] always returns [`ProviderError::Unsupported`]; configure a separate
///   embedding provider in [`crate::AgentProviderConfig`].
/// - When the backend omits token usage counts, missing values are estimated using `ceil(chars / 4)`.
#[derive(Clone)]
pub struct AnthropicProvider {
    client: reqwest::Client,
    base_url: String,
    model: String,
    api_key: ApiKey,
    api_version: String,
    timeout: Duration,
}

impl fmt::Debug for AnthropicProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicProvider")
            .field("base_url", &Redacted::new(&self.base_url))
            .field("model", &self.model)
            .field("api_key", &self.api_key)
            .field("api_version", &self.api_version)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl AnthropicProvider {
    /// Creates an Anthropic Messages API provider directly from connection parameters.
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: ApiKey,
        timeout: Duration,
    ) -> Result<Self, ProviderInitError> {
        let config = ProviderConfig {
            kind: ProviderKind::Anthropic,
            base_url: base_url.into(),
            chat_model: Some(model.into()),
            embedding_model: None,
            keychain_id: None,
        };
        Self::from_config(&config, api_key, timeout)
    }

    /// Creates an Anthropic Messages API provider from a validated [`ProviderConfig`].
    pub fn from_config(
        config: &ProviderConfig,
        api_key: ApiKey,
        timeout: Duration,
    ) -> Result<Self, ProviderInitError> {
        if config.kind != ProviderKind::Anthropic {
            return Err(ProviderInitError::KindMismatch {
                expected: ProviderKind::Anthropic,
                actual: config.kind,
            });
        }
        config.validate()?;
        let model = config.chat_model.clone().ok_or_else(|| {
            ValidationError::new("chat_model", "must be set for an anthropic chat provider")
        })?;
        let _ = validate_api_key_header(&api_key, "")?;
        let client = build_http_client(timeout)?;
        Ok(Self {
            client,
            base_url: config.base_url.trim_end_matches('/').to_owned(),
            model,
            api_key,
            api_version: DEFAULT_API_VERSION.to_owned(),
            timeout,
        })
    }

    /// Overrides the `anthropic-version` header sent with each request.
    pub fn with_api_version(
        mut self,
        api_version: impl Into<String>,
    ) -> Result<Self, ProviderInitError> {
        let version = api_version.into();
        if version.trim().is_empty() || HeaderValue::from_str(&version).is_err() {
            return Err(ValidationError::new(
                "api_version",
                "must be a valid non-empty HTTP header value",
            )
            .into());
        }
        self.api_version = version;
        Ok(self)
    }

    fn messages_endpoint(&self) -> String {
        if self.base_url.ends_with("/v1") {
            format!("{}/messages", self.base_url)
        } else {
            format!("{}/v1/messages", self.base_url)
        }
    }
}

impl LlmProvider for AnthropicProvider {
    fn complete(&self, request: CompletionRequest) -> ProviderFuture<'_, Completion> {
        Box::pin(async move {
            request
                .validate()
                .map_err(|_| ProviderError::InvalidResponse)?;

            let mut system_parts: Vec<&str> = Vec::new();
            let mut wire_messages: Vec<AnthropicMessage<'_>> = Vec::new();

            for msg in &request.messages {
                match msg.role {
                    Role::System => system_parts.push(&msg.content),
                    Role::User => wire_messages.push(AnthropicMessage {
                        role: "user",
                        content: &msg.content,
                    }),
                    Role::Assistant => wire_messages.push(AnthropicMessage {
                        role: "assistant",
                        content: &msg.content,
                    }),
                }
            }

            if wire_messages.is_empty() {
                return Err(ProviderError::InvalidResponse);
            }

            if request.json_output {
                system_parts.push(JSON_OUTPUT_INSTRUCTION);
            }

            let system = if system_parts.is_empty() {
                None
            } else {
                Some(system_parts.join("\n\n"))
            };

            let payload = MessagesRequest {
                model: &self.model,
                max_tokens: request.max_tokens,
                system: system.as_deref(),
                messages: wire_messages,
                temperature: request.temperature,
            };

            let api_key_header =
                validate_api_key_header(&self.api_key, "").map_err(|_| ProviderError::Auth)?;
            let version_header = HeaderValue::from_str(&self.api_version)
                .map_err(|_| ProviderError::InvalidResponse)?;

            let req = self
                .client
                .post(self.messages_endpoint())
                .header("x-api-key", api_key_header)
                .header("anthropic-version", version_header)
                .json(&payload);

            let started = Instant::now();
            let response = req.send().await.map_err(|err| {
                let mapped = map_transport_error(&err);
                warn!(
                    provider = "anthropic",
                    operation = "complete",
                    error = %mapped,
                    "provider transport error"
                );
                mapped
            })?;

            let status = response.status();
            let body = response.bytes().await.map_err(|err| {
                let mapped = map_transport_error(&err);
                warn!(
                    provider = "anthropic",
                    operation = "complete",
                    error = %mapped,
                    "failed to read provider response body"
                );
                mapped
            })?;

            if !status.is_success() {
                let mapped = map_http_error(status, &body);
                warn!(
                    provider = "anthropic",
                    operation = "complete",
                    status = status.as_u16(),
                    error = %mapped,
                    "provider returned error status"
                );
                return Err(mapped);
            }

            let parsed: MessagesResponse =
                serde_json::from_slice(&body).map_err(|_| ProviderError::InvalidResponse)?;

            let mut text = String::new();
            let mut found_text_block = false;
            for block in parsed.content {
                if block.kind == "text"
                    && let Some(chunk) = block.text
                {
                    text.push_str(&chunk);
                    found_text_block = true;
                }
            }
            if !found_text_block {
                return Err(ProviderError::InvalidResponse);
            }

            let (usage, estimated) = resolve_usage(parsed.usage, &request, &text);
            if estimated {
                debug!(
                    provider = "anthropic",
                    usage_estimated = true,
                    input_tokens = usage.input_tokens,
                    output_tokens = usage.output_tokens,
                    "provider omitted token usage; estimated from character count"
                );
            }

            Ok(Completion {
                text,
                usage,
                latency: started.elapsed(),
            })
        })
    }

    fn embed<'a>(&'a self, _texts: &'a [String]) -> ProviderFuture<'a, Vec<Embedding>> {
        Box::pin(async { Err(ProviderError::Unsupported) })
    }
}

fn resolve_usage(
    wire: Option<AnthropicUsage>,
    request: &CompletionRequest,
    output_text: &str,
) -> (TokenUsage, bool) {
    let input_tokens = wire.as_ref().and_then(|u| u.input_tokens);
    let output_tokens = wire.as_ref().and_then(|u| u.output_tokens);
    let estimated = input_tokens.is_none() || output_tokens.is_none();
    let usage = TokenUsage {
        input_tokens: input_tokens
            .unwrap_or_else(|| estimate_request_input_tokens(&request.messages)),
        output_tokens: output_tokens.unwrap_or_else(|| estimate_tokens(output_text)),
    };
    (usage, estimated)
}

fn map_http_error(status: StatusCode, body: &[u8]) -> ProviderError {
    let error_type = serde_json::from_slice::<AnthropicErrorEnvelope>(body)
        .ok()
        .and_then(|env| env.error)
        .and_then(|err| err.kind);

    if let Some(kind) = error_type.as_deref() {
        match kind {
            "authentication_error" | "permission_error" => return ProviderError::Auth,
            "rate_limit_error" => return ProviderError::RateLimit,
            "not_found_error" => return ProviderError::ModelNotFound,
            "overloaded_error" | "api_error" => return ProviderError::Unavailable,
            _ => {}
        }
    }

    match status.as_u16() {
        401 | 403 => ProviderError::Auth,
        408 => ProviderError::Timeout,
        429 => ProviderError::RateLimit,
        404 => ProviderError::ModelNotFound,
        500..=599 => ProviderError::Unavailable,
        _ => ProviderError::InvalidResponse,
    }
}

// --- Private Anthropic Messages API wire types (PROJECT_RULES §8) ---

#[derive(Serialize)]
struct MessagesRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<&'a str>,
    messages: Vec<AnthropicMessage<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
}

#[derive(Serialize)]
struct AnthropicMessage<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Deserialize)]
struct MessagesResponse {
    content: Vec<ContentBlock>,
    usage: Option<AnthropicUsage>,
}

#[derive(Deserialize)]
struct ContentBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicUsage {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
}

#[derive(Deserialize)]
struct AnthropicErrorEnvelope {
    error: Option<AnthropicErrorBody>,
}

#[derive(Deserialize)]
struct AnthropicErrorBody {
    #[serde(rename = "type")]
    kind: Option<String>,
}
