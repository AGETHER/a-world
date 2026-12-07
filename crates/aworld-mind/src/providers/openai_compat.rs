//! OpenAI-compatible HTTP [`LlmProvider`] (ARCHITECTURE §8).
//!
//! Covers OpenAI, OpenRouter, Ollama, llama.cpp server, LM Studio, vLLM, and any other server
//! exposing `/chat/completions` and `/embeddings`. All wire request/response types remain private
//! to this module (PROJECT_RULES §8).

use std::{
    fmt,
    time::{Duration, Instant},
};

use aworld_core::Redacted;
use reqwest::{StatusCode, header::AUTHORIZATION};
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::provider::{
    Completion, CompletionRequest, Embedding, LlmProvider, ProviderConfig, ProviderError,
    ProviderFuture, ProviderKind, Role, TokenUsage,
};

use super::{
    ApiKey, ConnectionTestError, ProviderInitError, build_http_client,
    estimate_request_input_tokens, estimate_tokens, local::map_connection_error,
    map_transport_error, validate_api_key_header,
};

/// HTTP client implementing [`LlmProvider`] against an OpenAI-compatible API.
///
/// When [`CompletionRequest::json_output`] is `true`, this provider sets
/// `response_format: { "type": "json_object" }` on `/chat/completions`.
/// When the backend omits token usage counts, missing values are estimated using `ceil(chars / 4)`.
#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    client: reqwest::Client,
    base_url: String,
    chat_model: Option<String>,
    embedding_model: Option<String>,
    api_key: Option<ApiKey>,
    timeout: Duration,
}

impl fmt::Debug for OpenAiCompatibleProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatibleProvider")
            .field("base_url", &Redacted::new(&self.base_url))
            .field("chat_model", &self.chat_model)
            .field("embedding_model", &self.embedding_model)
            .field("api_key", &self.api_key)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl OpenAiCompatibleProvider {
    /// Creates a provider directly from connection parameters.
    ///
    /// At least one of `chat_model` or `embedding_model` must be `Some`. `api_key` may be `None`
    /// for local servers (Ollama, llama.cpp, LM Studio) that do not require authentication.
    pub fn new(
        base_url: impl Into<String>,
        chat_model: Option<String>,
        embedding_model: Option<String>,
        api_key: Option<ApiKey>,
        timeout: Duration,
    ) -> Result<Self, ProviderInitError> {
        let config = ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: base_url.into(),
            chat_model,
            embedding_model,
            keychain_id: None,
        };
        Self::from_config(&config, api_key, timeout)
    }

    /// Creates a provider from a validated [`ProviderConfig`].
    pub fn from_config(
        config: &ProviderConfig,
        api_key: Option<ApiKey>,
        timeout: Duration,
    ) -> Result<Self, ProviderInitError> {
        if config.kind != ProviderKind::OpenAiCompatible {
            return Err(ProviderInitError::KindMismatch {
                expected: ProviderKind::OpenAiCompatible,
                actual: config.kind,
            });
        }
        config.validate()?;
        if let Some(key) = &api_key {
            let _ = validate_api_key_header(key, "Bearer ")?;
        }
        let client = build_http_client(timeout)?;
        Ok(Self {
            client,
            base_url: config.base_url.trim_end_matches('/').to_owned(),
            chat_model: config.chat_model.clone(),
            embedding_model: config.embedding_model.clone(),
            api_key,
            timeout,
        })
    }

    /// Creates a provider with no models configured, only for [`Self::test_connection`]
    /// during setup, when the user has not picked models yet. The base URL and key are
    /// validated as usual; chat and embedding calls on it fail.
    pub fn for_listing(
        base_url: impl Into<String>,
        api_key: Option<ApiKey>,
        timeout: Duration,
    ) -> Result<Self, ProviderInitError> {
        let config = ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: base_url.into(),
            // Satisfies validation; cleared below so no model is required in the listing.
            chat_model: Some("listing".to_owned()),
            embedding_model: None,
            keychain_id: None,
        };
        let mut provider = Self::from_config(&config, api_key, timeout)?;
        provider.chat_model = None;
        Ok(provider)
    }

    /// Lists model IDs from `GET /models` and checks that each configured model is listed.
    ///
    /// Use the exact IDs advertised by the server, including tags if present.
    pub async fn test_connection(&self) -> Result<Vec<String>, ConnectionTestError> {
        let request = self.apply_auth(self.client.get(self.endpoint("/models")))?;
        let response = request
            .send()
            .await
            .map_err(|err| map_connection_error(&err))?;
        let status = response.status();
        let body = response
            .bytes()
            .await
            .map_err(|err| map_transport_error(&err))?;
        if !status.is_success() {
            return Err(match map_http_error(status, &body) {
                // A missing listing endpoint does not establish that a model is missing.
                ProviderError::ModelNotFound => ProviderError::InvalidResponse,
                error => error,
            }
            .into());
        }

        let response: ModelList =
            serde_json::from_slice(&body).map_err(|_| ProviderError::InvalidResponse)?;
        let models: Vec<String> = response.data.into_iter().map(|model| model.id).collect();
        for model in [&self.chat_model, &self.embedding_model]
            .into_iter()
            .flatten()
        {
            if !models.contains(model) {
                return Err(ConnectionTestError::ModelNotPulled {
                    model: model.clone(),
                });
            }
        }

        Ok(models)
    }

    fn endpoint(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    fn apply_auth(
        &self,
        builder: reqwest::RequestBuilder,
    ) -> Result<reqwest::RequestBuilder, ProviderError> {
        if let Some(key) = &self.api_key {
            let value = validate_api_key_header(key, "Bearer ").map_err(|_| ProviderError::Auth)?;
            Ok(builder.header(AUTHORIZATION, value))
        } else {
            Ok(builder)
        }
    }
}

impl LlmProvider for OpenAiCompatibleProvider {
    fn complete(&self, request: CompletionRequest) -> ProviderFuture<'_, Completion> {
        Box::pin(async move {
            let model = self
                .chat_model
                .as_deref()
                .ok_or(ProviderError::Unsupported)?;
            request
                .validate()
                .map_err(|_| ProviderError::InvalidResponse)?;

            let wire_messages: Vec<ChatMessage<'_>> = request
                .messages
                .iter()
                .map(|msg| ChatMessage {
                    role: match msg.role {
                        Role::System => "system",
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    },
                    content: &msg.content,
                })
                .collect();

            let payload = ChatCompletionRequest {
                model,
                messages: wire_messages,
                max_tokens: request.max_tokens,
                temperature: request.temperature,
                response_format: request.json_output.then_some(ResponseFormat {
                    kind: "json_object",
                }),
            };

            let req = self.apply_auth(
                self.client
                    .post(self.endpoint("/chat/completions"))
                    .json(&payload),
            )?;

            let started = Instant::now();
            let response = req.send().await.map_err(|err| {
                let mapped = map_transport_error(&err);
                warn!(
                    provider = "openai_compatible",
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
                    provider = "openai_compatible",
                    operation = "complete",
                    error = %mapped,
                    "failed to read provider response body"
                );
                mapped
            })?;

            if !status.is_success() {
                let mapped = map_http_error(status, &body);
                warn!(
                    provider = "openai_compatible",
                    operation = "complete",
                    status = status.as_u16(),
                    error = %mapped,
                    "provider returned error status"
                );
                return Err(mapped);
            }

            let parsed: ChatCompletionResponse =
                serde_json::from_slice(&body).map_err(|_| ProviderError::InvalidResponse)?;
            let text = parsed
                .choices
                .into_iter()
                .next()
                .and_then(|choice| choice.message.content)
                .ok_or(ProviderError::InvalidResponse)?;

            let (usage, estimated) = resolve_usage(parsed.usage, &request, &text);
            if estimated {
                debug!(
                    provider = "openai_compatible",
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

    fn embed<'a>(&'a self, texts: &'a [String]) -> ProviderFuture<'a, Vec<Embedding>> {
        Box::pin(async move {
            let model = self
                .embedding_model
                .as_deref()
                .ok_or(ProviderError::Unsupported)?;
            if texts.is_empty() {
                return Ok(Vec::new());
            }

            let payload = EmbeddingRequest {
                model,
                input: texts,
            };

            let req = self.apply_auth(
                self.client
                    .post(self.endpoint("/embeddings"))
                    .json(&payload),
            )?;

            let response = req.send().await.map_err(|err| {
                let mapped = map_transport_error(&err);
                warn!(
                    provider = "openai_compatible",
                    operation = "embed",
                    error = %mapped,
                    "provider transport error"
                );
                mapped
            })?;

            let status = response.status();
            let body = response.bytes().await.map_err(|err| {
                let mapped = map_transport_error(&err);
                warn!(
                    provider = "openai_compatible",
                    operation = "embed",
                    error = %mapped,
                    "failed to read provider response body"
                );
                mapped
            })?;

            if !status.is_success() {
                let mapped = map_http_error(status, &body);
                warn!(
                    provider = "openai_compatible",
                    operation = "embed",
                    status = status.as_u16(),
                    error = %mapped,
                    "provider returned error status"
                );
                return Err(mapped);
            }

            let parsed: EmbeddingResponse =
                serde_json::from_slice(&body).map_err(|_| ProviderError::InvalidResponse)?;
            parse_embeddings(parsed.data, texts.len())
        })
    }
}

fn resolve_usage(
    wire: Option<ChatUsage>,
    request: &CompletionRequest,
    output_text: &str,
) -> (TokenUsage, bool) {
    let prompt_tokens = wire.as_ref().and_then(|u| u.prompt_tokens);
    let completion_tokens = wire.as_ref().and_then(|u| u.completion_tokens);
    let estimated = prompt_tokens.is_none() || completion_tokens.is_none();
    let usage = TokenUsage {
        input_tokens: prompt_tokens
            .unwrap_or_else(|| estimate_request_input_tokens(&request.messages)),
        output_tokens: completion_tokens.unwrap_or_else(|| estimate_tokens(output_text)),
    };
    (usage, estimated)
}

fn parse_embeddings(
    items: Vec<EmbeddingItem>,
    expected_len: usize,
) -> Result<Vec<Embedding>, ProviderError> {
    if items.len() != expected_len {
        return Err(ProviderError::InvalidResponse);
    }

    let ordered: Vec<Embedding> = if items.iter().all(|item| item.index.is_some()) {
        let mut slots: Vec<Option<Embedding>> = vec![None; expected_len];
        for item in items {
            let idx = item.index.ok_or(ProviderError::InvalidResponse)?;
            let slot = slots.get_mut(idx).ok_or(ProviderError::InvalidResponse)?;
            if slot.is_some() {
                return Err(ProviderError::InvalidResponse);
            }
            *slot = Some(item.embedding);
        }
        slots
            .into_iter()
            .map(|slot| slot.ok_or(ProviderError::InvalidResponse))
            .collect::<Result<Vec<_>, _>>()?
    } else {
        items.into_iter().map(|item| item.embedding).collect()
    };

    let mut expected_dim: Option<usize> = None;
    for vector in &ordered {
        if vector.is_empty() || vector.iter().any(|v| !v.is_finite()) {
            return Err(ProviderError::InvalidResponse);
        }
        match expected_dim {
            None => expected_dim = Some(vector.len()),
            Some(dim) if dim != vector.len() => return Err(ProviderError::InvalidResponse),
            Some(_) => {}
        }
    }

    Ok(ordered)
}

fn map_http_error(status: StatusCode, body: &[u8]) -> ProviderError {
    let parsed = serde_json::from_slice::<OpenAiErrorEnvelope>(body).ok();
    let err_body = parsed.as_ref().and_then(|env| env.error.as_ref());
    let code = err_body.and_then(|e| e.code.as_deref());
    let kind = err_body.and_then(|e| e.kind.as_deref());
    let message = err_body.and_then(|e| e.message.as_deref());

    match status.as_u16() {
        401 | 403 => ProviderError::Auth,
        408 => ProviderError::Timeout,
        429 => ProviderError::RateLimit,
        404 => ProviderError::ModelNotFound,
        500..=599 => ProviderError::Unavailable,
        _ => {
            if matches!(code, Some("model_not_found"))
                || matches!(kind, Some("not_found_error"))
                || message.is_some_and(mentions_model_not_found)
            {
                ProviderError::ModelNotFound
            } else if matches!(code, Some("invalid_api_key"))
                || matches!(kind, Some("authentication_error" | "permission_error"))
            {
                ProviderError::Auth
            } else if matches!(kind, Some("rate_limit_error")) {
                ProviderError::RateLimit
            } else {
                ProviderError::InvalidResponse
            }
        }
    }
}

fn mentions_model_not_found(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("model") && (lower.contains("not found") || lower.contains("does not exist"))
}

// --- Private OpenAI-compatible wire types (PROJECT_RULES §8) ---

#[derive(Deserialize)]
struct ModelList {
    data: Vec<ListedModel>,
}

#[derive(Deserialize)]
struct ListedModel {
    id: String,
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    response_format: Option<ResponseFormat>,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct ResponseFormat {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
    usage: Option<ChatUsage>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct ChatUsage {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
}

#[derive(Serialize)]
struct EmbeddingRequest<'a> {
    model: &'a str,
    input: &'a [String],
}

#[derive(Deserialize)]
struct EmbeddingResponse {
    data: Vec<EmbeddingItem>,
}

#[derive(Deserialize)]
struct EmbeddingItem {
    #[serde(default)]
    index: Option<usize>,
    embedding: Vec<f32>,
}

#[derive(Deserialize)]
struct OpenAiErrorEnvelope {
    error: Option<OpenAiErrorBody>,
}

#[derive(Deserialize)]
struct OpenAiErrorBody {
    #[serde(rename = "type")]
    kind: Option<String>,
    code: Option<String>,
    message: Option<String>,
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use crate::providers::LocalModelPreset;

    #[test]
    fn local_preset_uses_default_or_explicit_timeout() -> Result<(), super::ProviderInitError> {
        let preset = LocalModelPreset::Ollama;
        let default = preset.build(Some("chat".to_owned()), None, None)?;
        assert_eq!(default.timeout, Duration::from_secs(120));

        let override_timeout = Duration::from_secs(180);
        let customized = preset.build(Some("chat".to_owned()), None, Some(override_timeout))?;
        assert_eq!(customized.timeout, override_timeout);
        Ok(())
    }
}
