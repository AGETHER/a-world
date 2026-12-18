//! Wiremock tests for [`OpenAiCompatibleProvider`] and [`AnthropicProvider`] (MVP-15).
//!
//! All tests bind localhost only via `wiremock` (or a closed loopback port for connection-refused
//! checks) and never touch the external network.

use std::{net::TcpListener, time::Duration};

use aworld_mind::{
    AgentProviderConfig, AnthropicProvider, ApiKey, Completion, CompletionRequest,
    ConnectionTestError, DEFAULT_LOCAL_TIMEOUT, LlmProvider, LocalModelPreset, Message,
    MockProvider, OpenAiCompatibleProvider, ProviderConfig, ProviderError, ProviderInitError,
    ProviderKind, TokenUsage, build_provider,
};
use serde_json::json;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, header, header_exists, method, path},
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn sample_chat_request(json_output: bool) -> CompletionRequest {
    CompletionRequest {
        messages: vec![
            Message::system("You are Mira in the Plaza."),
            Message::user("Say hello to Kai."),
        ],
        max_tokens: 128,
        temperature: Some(0.25),
        json_output,
    }
}

fn closed_local_base_url() -> Result<String, std::io::Error> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    drop(listener);
    Ok(format!("http://127.0.0.1:{port}"))
}

// --- Local connection tests ---

#[test]
fn local_presets_configure_loopback_without_keys() {
    for (preset, url) in [
        (LocalModelPreset::Ollama, "http://localhost:11434/v1"),
        (LocalModelPreset::LlamaCpp, "http://localhost:8080/v1"),
        (LocalModelPreset::LmStudio, "http://localhost:1234/v1"),
    ] {
        let config = preset.config(Some("chat".to_owned()), Some("embed".to_owned()));
        assert_eq!(config.kind, ProviderKind::OpenAiCompatible);
        assert_eq!(config.base_url, url);
        assert_eq!(config.keychain_id, None);
        assert!(preset.build(config.chat_model.clone(), None, None).is_ok());
        assert!(matches!(
            preset.build(config.chat_model, None, Some(Duration::ZERO)),
            Err(ProviderInitError::InvalidConfig(err)) if err.field == "timeout"
        ));
    }
}

fn local_provider(base_url: String) -> Result<OpenAiCompatibleProvider, ProviderInitError> {
    let mut config = LocalModelPreset::Ollama
        .config(Some("chat:test".to_owned()), Some("embed:test".to_owned()));
    config.base_url = base_url;
    OpenAiCompatibleProvider::from_config(&config, None, DEFAULT_LOCAL_TIMEOUT)
}

#[tokio::test]
async fn local_connection_lists_models_and_supports_inference_without_auth() -> TestResult {
    let server = MockServer::start().await;
    for (verb, endpoint, response) in [
        (
            "GET",
            "/v1/models",
            json!({"data": [{"id": "chat:test"}, {"id": "embed:test"}, {"id": "other"}]}),
        ),
        (
            "POST",
            "/v1/chat/completions",
            json!({"choices": [{"message": {"content": "Hello"}}]}),
        ),
        (
            "POST",
            "/v1/embeddings",
            json!({"data": [{"index": 0, "embedding": [0.1, 0.2]}]}),
        ),
    ] {
        Mock::given(method(verb))
            .and(path(endpoint))
            .and(|request: &wiremock::Request| !request.headers.contains_key("authorization"))
            .respond_with(ResponseTemplate::new(200).set_body_json(response))
            .expect(1)
            .mount(&server)
            .await;
    }

    let provider = local_provider(format!("{}/v1/", server.uri()))?;
    assert_eq!(
        provider.test_connection().await?,
        ["chat:test", "embed:test", "other"]
    );
    assert_eq!(
        provider.complete(sample_chat_request(false)).await?.text,
        "Hello"
    );
    assert_eq!(
        provider.embed(&["Ping".to_owned()]).await?,
        [vec![0.1, 0.2]]
    );
    Ok(())
}

#[tokio::test]
async fn local_connection_reports_missing_configured_model() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"data": [{"id": "chat:test"}]})),
        )
        .expect(1)
        .mount(&server)
        .await;

    let provider = local_provider(format!("{}/v1", server.uri()))?;
    assert_eq!(
        provider.test_connection().await,
        Err(ConnectionTestError::ModelNotPulled {
            model: "embed:test".to_owned()
        })
    );
    Ok(())
}

#[tokio::test]
async fn local_connection_reports_refusal_on_closed_port() -> TestResult {
    let provider = local_provider(format!("{}/v1", closed_local_base_url()?))?;
    assert_eq!(
        provider.test_connection().await,
        Err(ConnectionTestError::ServerNotRunning)
    );
    Ok(())
}

#[tokio::test]
async fn local_connection_keeps_http_failures_distinct_from_refusal_and_missing_models()
-> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .respond_with(ResponseTemplate::new(503))
        .expect(1)
        .mount(&server)
        .await;

    let provider = local_provider(format!("{}/v1", server.uri()))?;
    assert_eq!(
        provider.test_connection().await,
        Err(ConnectionTestError::Provider(ProviderError::Unavailable))
    );
    Ok(())
}

// --- OpenAI-compatible tests ---

#[tokio::test]
async fn openai_complete_sends_expected_wire_format_and_parses_usage() -> TestResult {
    let server = MockServer::start().await;
    let expected_body = json!({
        "model": "gpt-4o-mini",
        "messages": [
            { "role": "system", "content": "You are Mira in the Plaza." },
            { "role": "user", "content": "Say hello to Kai." }
        ],
        "max_tokens": 128,
        "temperature": 0.25,
        "response_format": { "type": "json_object" }
    });

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(header("authorization", "Bearer test-openai-key"))
        .and(body_json(&expected_body))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "chatcmpl-1",
            "choices": [
                {
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": "{\"thought\":\"Greet Kai\",\"action\":{\"type\":\"say\",\"text\":\"Hi Kai!\"}}"
                    }
                }
            ],
            "usage": {
                "prompt_tokens": 21,
                "completion_tokens": 14,
                "total_tokens": 35
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let provider = OpenAiCompatibleProvider::new(
        format!("{}/v1/", server.uri()),
        Some("gpt-4o-mini".to_owned()),
        None,
        Some(ApiKey::new("test-openai-key".to_owned())),
        Duration::from_secs(5),
    )?;

    let completion = provider.complete(sample_chat_request(true)).await?;
    assert_eq!(
        completion.text,
        "{\"thought\":\"Greet Kai\",\"action\":{\"type\":\"say\",\"text\":\"Hi Kai!\"}}"
    );
    assert_eq!(
        completion.usage,
        TokenUsage {
            input_tokens: 21,
            output_tokens: 14,
        }
    );
    assert!(completion.latency < Duration::from_secs(5));
    Ok(())
}

#[tokio::test]
async fn openai_local_without_key_omits_auth_and_estimates_missing_usage() -> TestResult {
    let server = MockServer::start().await;
    let request = CompletionRequest {
        messages: vec![Message::user("12345678")], // 8 chars -> 2 estimated input tokens
        max_tokens: 32,
        temperature: None,
        json_output: false,
    };
    let expected_body = json!({
        "model": "llama3.2",
        "messages": [
            { "role": "user", "content": "12345678" }
        ],
        "max_tokens": 32
    });

    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .and(body_json(&expected_body))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [
                { "message": { "role": "assistant", "content": "hello world!" } }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let provider = OpenAiCompatibleProvider::new(
        format!("{}/v1", server.uri()),
        Some("llama3.2".to_owned()),
        None,
        None,
        Duration::from_secs(5),
    )?;

    let completion = provider.complete(request).await?;
    assert_eq!(completion.text, "hello world!");
    // "12345678" = 8 chars -> ceil(8/4) = 2; "hello world!" = 12 chars -> ceil(12/4) = 3.
    assert_eq!(
        completion.usage,
        TokenUsage {
            input_tokens: 2,
            output_tokens: 3,
        }
    );

    let received = server
        .received_requests()
        .await
        .ok_or("wiremock did not record requests")?;
    assert_eq!(received.len(), 1);
    assert!(!received[0].headers.contains_key("authorization"));
    Ok(())
}

#[tokio::test]
async fn openai_embed_preserves_input_order_and_handles_empty_batch() -> TestResult {
    let server = MockServer::start().await;
    let texts = vec!["first memory".to_owned(), "second memory".to_owned()];

    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .and(header("authorization", "Bearer embed-key"))
        .and(body_json(json!({
            "model": "text-embedding-3-small",
            "input": ["first memory", "second memory"]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [
                { "index": 1, "embedding": [0.0, 1.0, 2.0] },
                { "index": 0, "embedding": [1.0, 0.0, -1.0] }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let provider = OpenAiCompatibleProvider::new(
        format!("{}/v1", server.uri()),
        None,
        Some("text-embedding-3-small".to_owned()),
        Some(ApiKey::new("embed-key".to_owned())),
        Duration::from_secs(5),
    )?;

    assert_eq!(provider.embed(&[]).await?, Vec::<Vec<f32>>::new());
    let vectors = provider.embed(&texts).await?;
    assert_eq!(vectors, vec![vec![1.0, 0.0, -1.0], vec![0.0, 1.0, 2.0]]);

    // Chat is unsupported on an embedding-only provider.
    assert_eq!(
        provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::Unsupported)
    );
    Ok(())
}

#[tokio::test]
async fn openai_chat_only_provider_returns_unsupported_for_embed() -> TestResult {
    let provider = OpenAiCompatibleProvider::new(
        "http://127.0.0.1:11434/v1",
        Some("llama3.2".to_owned()),
        None,
        None,
        Duration::from_secs(5),
    )?;
    assert_eq!(
        provider.embed(&["hello".to_owned()]).await,
        Err(ProviderError::Unsupported)
    );
    Ok(())
}

#[tokio::test]
async fn openai_maps_all_http_and_transport_error_classes() -> TestResult {
    let cases = [
        (
            401,
            json!({"error": {"message": "bad key"}}),
            ProviderError::Auth,
        ),
        (
            403,
            json!({"error": {"message": "forbidden"}}),
            ProviderError::Auth,
        ),
        (
            429,
            json!({"error": {"message": "slow down"}}),
            ProviderError::RateLimit,
        ),
        (
            404,
            json!({"error": {"code": "model_not_found"}}),
            ProviderError::ModelNotFound,
        ),
        (
            400,
            json!({"error": {"code": "model_not_found", "message": "model does not exist"}}),
            ProviderError::ModelNotFound,
        ),
        (
            500,
            json!({"error": {"message": "internal"}}),
            ProviderError::Unavailable,
        ),
        (
            503,
            json!({"error": {"message": "busy"}}),
            ProviderError::Unavailable,
        ),
        (
            408,
            json!({"error": {"message": "request timeout"}}),
            ProviderError::Timeout,
        ),
    ];

    for (status, body, expected) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&server)
            .await;

        let provider = OpenAiCompatibleProvider::new(
            format!("{}/v1", server.uri()),
            Some("test-model".to_owned()),
            None,
            None,
            Duration::from_secs(5),
        )?;
        assert_eq!(
            provider.complete(sample_chat_request(false)).await,
            Err(expected),
            "status {status} should map to {expected:?}"
        );
    }

    // Unparseable 200 body -> InvalidResponse.
    let bad_body_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json"))
        .mount(&bad_body_server)
        .await;
    let bad_body_provider = OpenAiCompatibleProvider::new(
        format!("{}/v1", bad_body_server.uri()),
        Some("test-model".to_owned()),
        None,
        None,
        Duration::from_secs(5),
    )?;
    assert_eq!(
        bad_body_provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::InvalidResponse)
    );

    // Timeout -> Timeout.
    let slow_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(250))
                .set_body_json(json!({"choices": [{"message": {"content": "late"}}]})),
        )
        .mount(&slow_server)
        .await;
    let fast_timeout_provider = OpenAiCompatibleProvider::new(
        format!("{}/v1", slow_server.uri()),
        Some("test-model".to_owned()),
        None,
        None,
        Duration::from_millis(50),
    )?;
    assert_eq!(
        fast_timeout_provider
            .complete(sample_chat_request(false))
            .await,
        Err(ProviderError::Timeout)
    );

    // Connection refused -> Unavailable.
    let closed_provider = OpenAiCompatibleProvider::new(
        closed_local_base_url()?,
        Some("test-model".to_owned()),
        Some("embed-model".to_owned()),
        None,
        Duration::from_secs(2),
    )?;
    assert_eq!(
        closed_provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::Unavailable)
    );
    assert_eq!(
        closed_provider.embed(&["memory".to_owned()]).await,
        Err(ProviderError::Unavailable)
    );

    // Embedding batch length mismatch -> InvalidResponse.
    let bad_embed_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{ "index": 0, "embedding": [1.0, 2.0] }]
        })))
        .mount(&bad_embed_server)
        .await;
    let bad_embed_provider = OpenAiCompatibleProvider::new(
        format!("{}/v1", bad_embed_server.uri()),
        None,
        Some("embed-model".to_owned()),
        None,
        Duration::from_secs(5),
    )?;
    assert_eq!(
        bad_embed_provider
            .embed(&["one".to_owned(), "two".to_owned()])
            .await,
        Err(ProviderError::InvalidResponse)
    );

    // Empty choices -> InvalidResponse; embedding 404 -> ModelNotFound.
    let edge_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "choices": [] })))
        .mount(&edge_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({
            "error": { "code": "model_not_found" }
        })))
        .mount(&edge_server)
        .await;
    let edge_provider = OpenAiCompatibleProvider::new(
        format!("{}/v1", edge_server.uri()),
        Some("chat-m".to_owned()),
        Some("missing-embed".to_owned()),
        None,
        Duration::from_secs(5),
    )?;
    assert_eq!(
        edge_provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::InvalidResponse)
    );
    assert_eq!(
        edge_provider.embed(&["hello".to_owned()]).await,
        Err(ProviderError::ModelNotFound)
    );

    Ok(())
}

// --- Anthropic tests ---

#[tokio::test]
async fn anthropic_complete_maps_system_json_hint_headers_and_usage() -> TestResult {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header("x-api-key", "test-anthropic-key"))
        .and(header(
            "anthropic-version",
            aworld_mind::providers::anthropic::DEFAULT_API_VERSION,
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "msg_01",
            "type": "message",
            "role": "assistant",
            "content": [
                { "type": "text", "text": "{\"thought\":\"Greet Kai\"," },
                { "type": "text", "text": "\"action\":{\"type\":\"say\",\"text\":\"Hi Kai!\"}}" }
            ],
            "usage": {
                "input_tokens": 33,
                "output_tokens": 19
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let provider = AnthropicProvider::new(
        server.uri(),
        "claude-sonnet-4-5",
        ApiKey::new("test-anthropic-key".to_owned()),
        Duration::from_secs(5),
    )?;

    let completion = provider.complete(sample_chat_request(true)).await?;
    assert_eq!(
        completion.text,
        "{\"thought\":\"Greet Kai\",\"action\":{\"type\":\"say\",\"text\":\"Hi Kai!\"}}"
    );
    assert_eq!(
        completion.usage,
        TokenUsage {
            input_tokens: 33,
            output_tokens: 19,
        }
    );

    let received = server
        .received_requests()
        .await
        .ok_or("wiremock did not record requests")?;
    assert_eq!(received.len(), 1);
    assert!(!received[0].headers.contains_key("authorization"));
    let body: serde_json::Value = serde_json::from_slice(&received[0].body)?;
    assert_eq!(body["model"], json!("claude-sonnet-4-5"));
    assert_eq!(body["max_tokens"], json!(128));
    assert_eq!(body["temperature"], json!(0.25));
    let system_prompt = body["system"]
        .as_str()
        .ok_or("expected top-level system prompt")?;
    assert!(system_prompt.contains("You are Mira in the Plaza."));
    assert!(system_prompt.contains("valid JSON only"));
    assert_eq!(
        body["messages"],
        json!([{ "role": "user", "content": "Say hello to Kai." }])
    );
    Ok(())
}

#[tokio::test]
async fn anthropic_handles_v1_base_url_missing_usage_and_unsupported_embed() -> TestResult {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .and(header_exists("x-api-key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": [
                { "type": "text", "text": "abcd" }
            ]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let provider = AnthropicProvider::new(
        format!("{}/v1/", server.uri()),
        "claude-haiku-4-5",
        ApiKey::new("test-anthropic-key".to_owned()),
        Duration::from_secs(5),
    )?;

    // embed() must return Unsupported without sending any HTTP request.
    assert_eq!(
        provider.embed(&["memory".to_owned()]).await,
        Err(ProviderError::Unsupported)
    );

    let request = CompletionRequest {
        messages: vec![Message::user("12345")], // 5 chars -> ceil(5/4) = 2
        max_tokens: 16,
        temperature: None,
        json_output: false,
    };
    let completion = provider.complete(request).await?;
    assert_eq!(completion.text, "abcd");
    assert_eq!(
        completion.usage,
        TokenUsage {
            input_tokens: 2,
            output_tokens: 1,
        }
    );

    let received = server
        .received_requests()
        .await
        .ok_or("wiremock did not record requests")?;
    assert_eq!(received.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&received[0].body)?;
    assert!(body.get("system").is_none());
    assert!(body.get("temperature").is_none());
    Ok(())
}

#[tokio::test]
async fn anthropic_maps_all_http_and_transport_error_classes() -> TestResult {
    let cases = [
        (
            401,
            json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid key"}}),
            ProviderError::Auth,
        ),
        (
            403,
            json!({"type": "error", "error": {"type": "permission_error", "message": "denied"}}),
            ProviderError::Auth,
        ),
        (
            429,
            json!({"type": "error", "error": {"type": "rate_limit_error", "message": "limit"}}),
            ProviderError::RateLimit,
        ),
        (
            404,
            json!({"type": "error", "error": {"type": "not_found_error", "message": "unknown model"}}),
            ProviderError::ModelNotFound,
        ),
        (
            529,
            json!({"type": "error", "error": {"type": "overloaded_error", "message": "overloaded"}}),
            ProviderError::Unavailable,
        ),
        (
            500,
            json!({"type": "error", "error": {"type": "api_error", "message": "internal"}}),
            ProviderError::Unavailable,
        ),
        (
            400,
            json!({"type": "error", "error": {"type": "invalid_request_error", "message": "bad req"}}),
            ProviderError::InvalidResponse,
        ),
    ];

    for (status, body, expected) in cases {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(&server)
            .await;

        let provider = AnthropicProvider::new(
            server.uri(),
            "claude-sonnet-4-5",
            ApiKey::new("test-key".to_owned()),
            Duration::from_secs(5),
        )?;
        assert_eq!(
            provider.complete(sample_chat_request(false)).await,
            Err(expected),
            "status {status} should map to {expected:?}"
        );
    }

    // Unparseable 200 body -> InvalidResponse.
    let bad_body_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{broken json"))
        .mount(&bad_body_server)
        .await;
    let bad_body_provider = AnthropicProvider::new(
        bad_body_server.uri(),
        "claude-sonnet-4-5",
        ApiKey::new("test-key".to_owned()),
        Duration::from_secs(5),
    )?;
    assert_eq!(
        bad_body_provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::InvalidResponse)
    );

    // Response with no text content block -> InvalidResponse.
    let empty_content_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": []
        })))
        .mount(&empty_content_server)
        .await;
    let empty_content_provider = AnthropicProvider::new(
        empty_content_server.uri(),
        "claude-sonnet-4-5",
        ApiKey::new("test-key".to_owned()),
        Duration::from_secs(5),
    )?;
    assert_eq!(
        empty_content_provider
            .complete(sample_chat_request(false))
            .await,
        Err(ProviderError::InvalidResponse)
    );

    // Timeout -> Timeout.
    let slow_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_millis(250))
                .set_body_json(json!({"content": [{"type": "text", "text": "late"}]})),
        )
        .mount(&slow_server)
        .await;
    let fast_timeout_provider = AnthropicProvider::new(
        slow_server.uri(),
        "claude-sonnet-4-5",
        ApiKey::new("test-key".to_owned()),
        Duration::from_millis(50),
    )?;
    assert_eq!(
        fast_timeout_provider
            .complete(sample_chat_request(false))
            .await,
        Err(ProviderError::Timeout)
    );

    // Connection refused -> Unavailable.
    let closed_provider = AnthropicProvider::new(
        closed_local_base_url()?,
        "claude-sonnet-4-5",
        ApiKey::new("test-key".to_owned()),
        Duration::from_secs(2),
    )?;
    assert_eq!(
        closed_provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::Unavailable)
    );

    Ok(())
}

// --- Provider-neutral interchangeability (pre-MVP-17 agent think-step stand-in) ---

async fn run_neutral_think_step<P: LlmProvider + ?Sized>(
    provider: &P,
) -> Result<(String, String), ProviderError> {
    let request = CompletionRequest {
        messages: vec![
            Message::system(
                "You are an agent in A-WORLD. Reply with JSON {\"thought\": \"...\", \"action\": {\"type\": \"say\", \"text\": \"...\"}}.",
            ),
            Message::user("Location: Plaza. Kai says: \"Found any new maps?\""),
        ],
        max_tokens: 120,
        temperature: Some(0.3),
        json_output: true,
    };
    let completion = provider.complete(request).await?;
    let parsed: serde_json::Value =
        serde_json::from_str(&completion.text).map_err(|_| ProviderError::InvalidResponse)?;
    let thought = parsed["thought"]
        .as_str()
        .ok_or(ProviderError::InvalidResponse)?
        .to_owned();
    let speech = parsed["action"]["text"]
        .as_str()
        .ok_or(ProviderError::InvalidResponse)?
        .to_owned();
    Ok((thought, speech))
}

#[tokio::test]
async fn same_think_step_passes_unchanged_with_mock_openai_and_anthropic() -> TestResult {
    let expected_json = r#"{"thought":"Kai asked about maps","action":{"type":"say","text":"Yes, a harbor chart!"}}"#;

    let mock_provider = MockProvider::with_completions([Ok(Completion {
        text: expected_json.to_owned(),
        usage: TokenUsage {
            input_tokens: 15,
            output_tokens: 12,
        },
        latency: Duration::from_millis(1),
    })]);

    let openai_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "choices": [{ "message": { "role": "assistant", "content": expected_json } }],
            "usage": { "prompt_tokens": 15, "completion_tokens": 12 }
        })))
        .mount(&openai_server)
        .await;
    let openai_config = ProviderConfig {
        kind: ProviderKind::OpenAiCompatible,
        base_url: format!("{}/v1", openai_server.uri()),
        chat_model: Some("gpt-4o-mini".to_owned()),
        embedding_model: None,
        keychain_id: None,
    };
    let openai_provider = build_provider(
        &openai_config,
        Some(ApiKey::new("openai-key".to_owned())),
        Duration::from_secs(5),
    )?;

    let anthropic_server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "content": [{ "type": "text", "text": expected_json }],
            "usage": { "input_tokens": 15, "output_tokens": 12 }
        })))
        .mount(&anthropic_server)
        .await;
    let anthropic_config = ProviderConfig {
        kind: ProviderKind::Anthropic,
        base_url: anthropic_server.uri(),
        chat_model: Some("claude-sonnet-4-5".to_owned()),
        embedding_model: None,
        keychain_id: None,
    };
    let anthropic_provider = build_provider(
        &anthropic_config,
        Some(ApiKey::new("anthropic-key".to_owned())),
        Duration::from_secs(5),
    )?;

    let providers: [&dyn LlmProvider; 3] = [
        &mock_provider,
        openai_provider.as_ref(),
        anthropic_provider.as_ref(),
    ];

    for provider in providers {
        let (thought, speech) = run_neutral_think_step(provider).await?;
        assert_eq!(thought, "Kai asked about maps");
        assert_eq!(speech, "Yes, a harbor chart!");
    }
    Ok(())
}

// --- Anthropic config validation without separate embedding provider ---

#[test]
fn agent_config_rejects_anthropic_chat_without_separate_embedding_provider() {
    // 1. JSON missing the `embedding` field altogether is rejected.
    let missing_embedding_json = json!({
        "chat": {
            "kind": "anthropic",
            "base_url": "https://api.anthropic.com",
            "chat_model": "claude-sonnet-4-5",
            "keychain_id": "anthropic-key"
        }
    });
    assert!(serde_json::from_value::<AgentProviderConfig>(missing_embedding_json).is_err());

    let anthropic_chat = ProviderConfig {
        kind: ProviderKind::Anthropic,
        base_url: "https://api.anthropic.com".to_owned(),
        chat_model: Some("claude-sonnet-4-5".to_owned()),
        embedding_model: None,
        keychain_id: Some("anthropic-key".to_owned()),
    };

    // 2. Reusing Anthropic as the embedding provider is rejected with a clear error.
    let same_anthropic_for_embed = AgentProviderConfig {
        chat: anthropic_chat.clone(),
        embedding: anthropic_chat.clone(),
        fallback: None,
    };
    let err = same_anthropic_for_embed.validate();
    assert!(err.is_err());
    if let Err(validation) = err {
        assert_eq!(validation.field, "embedding.kind");
        assert!(validation.reason.contains("anthropic"));
        assert!(validation.reason.contains("separate embedding provider"));
    }

    // 3. Separate OpenAI-compatible embedding provider with no embedding_model is rejected.
    let missing_embed_model = AgentProviderConfig {
        chat: anthropic_chat.clone(),
        embedding: ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: "http://localhost:11434/v1".to_owned(),
            chat_model: Some("llama3.2".to_owned()),
            embedding_model: None,
            keychain_id: None,
        },
        fallback: None,
    };
    assert_eq!(
        missing_embed_model.validate().err().map(|e| e.field),
        Some("embedding.embedding_model".to_owned())
    );

    // 4. Anthropic chat paired with a separate OpenAI-compatible embedding provider is accepted.
    let valid = AgentProviderConfig {
        chat: anthropic_chat,
        embedding: ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: "http://localhost:11434/v1".to_owned(),
            chat_model: None,
            embedding_model: Some("nomic-embed-text".to_owned()),
            keychain_id: None,
        },
        fallback: None,
    };
    assert_eq!(valid.validate(), Ok(()));
}

// --- Secret / API key redaction ---

struct CaptureSubscriber {
    buf: std::sync::Arc<std::sync::Mutex<String>>,
}

struct CaptureVisitor<'a>(&'a mut String);

impl tracing::field::Visit for CaptureVisitor<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        use std::fmt::Write;
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl tracing::Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if let Ok(mut buf) = self.buf.lock() {
            let mut visitor = CaptureVisitor(&mut buf);
            event.record(&mut visitor);
            buf.push('\n');
        }
    }

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}
}

#[tokio::test]
async fn api_key_never_appears_in_debug_display_logs_or_errors() -> TestResult {
    use tracing::instrument::WithSubscriber;

    let sentinel = "sk-sentinel-never-leak-9f8e7d6c5b4a";
    let key = ApiKey::new(sentinel.to_owned());

    assert!(!format!("{key:?}").contains(sentinel));
    assert!(!format!("{key}").contains(sentinel));

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_string(format!("upstream echoed bad key: {sentinel}")),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_string(format!("upstream echoed bad key: {sentinel}")),
        )
        .mount(&server)
        .await;

    let openai = OpenAiCompatibleProvider::new(
        format!("{}/v1", server.uri()),
        Some("gpt-4o-mini".to_owned()),
        None,
        Some(key.clone()),
        Duration::from_secs(5),
    )?;
    let anthropic = AnthropicProvider::new(
        server.uri(),
        "claude-sonnet-4-5",
        key,
        Duration::from_secs(5),
    )?;

    assert!(!format!("{openai:?}").contains(sentinel));
    assert!(!format!("{anthropic:?}").contains(sentinel));

    // Even if upstream echoes the key in an error body, neither ProviderError nor tracing logs
    // may ever expose it.
    let logs = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let subscriber = CaptureSubscriber {
        buf: std::sync::Arc::clone(&logs),
    };
    let (openai_res, anthropic_res) = async {
        let o = openai.complete(sample_chat_request(false)).await;
        let a = anthropic.complete(sample_chat_request(false)).await;
        (o, a)
    }
    .with_subscriber(subscriber)
    .await;

    let openai_err = openai_res.err().ok_or("expected openai auth error")?;
    let anthropic_err = anthropic_res.err().ok_or("expected anthropic auth error")?;
    for err in [openai_err, anthropic_err] {
        assert!(!format!("{err:?}").contains(sentinel));
        assert!(!format!("{err}").contains(sentinel));
    }

    let captured_logs = logs
        .lock()
        .map_err(|_| "captured log lock poisoned")?
        .clone();
    assert!(
        !captured_logs.is_empty(),
        "expected provider error logs to be emitted"
    );
    assert!(!captured_logs.contains(sentinel));

    // Invalid header value containing the sentinel key must not leak in ProviderInitError.
    let malformed_key = ApiKey::new(format!("{sentinel}\r\ninjected"));
    let init_err = AnthropicProvider::new(
        server.uri(),
        "claude-sonnet-4-5",
        malformed_key,
        Duration::from_secs(5),
    )
    .err()
    .ok_or("expected invalid api key error")?;
    assert!(matches!(init_err, ProviderInitError::InvalidApiKey));
    assert!(!format!("{init_err:?}").contains(sentinel));
    assert!(!format!("{init_err}").contains(sentinel));

    Ok(())
}

#[tokio::test]
async fn providers_never_follow_redirects_with_keys_or_prompts() -> TestResult {
    let target = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(&target)
        .await;

    let redirector = MockServer::start().await;
    for route in ["/v1/messages", "/v1/chat/completions"] {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(
                ResponseTemplate::new(307)
                    .insert_header("location", format!("{}{route}", target.uri())),
            )
            .mount(&redirector)
            .await;
    }

    let anthropic = AnthropicProvider::new(
        redirector.uri(),
        "claude-sonnet-4-5",
        ApiKey::new("redirect-sentinel-anthropic".to_owned()),
        Duration::from_secs(5),
    )?;
    assert!(
        anthropic
            .complete(sample_chat_request(false))
            .await
            .is_err()
    );

    let openai = OpenAiCompatibleProvider::new(
        format!("{}/v1/", redirector.uri()),
        Some("gpt-4o-mini".to_owned()),
        None,
        Some(ApiKey::new("redirect-sentinel-openai".to_owned())),
        Duration::from_secs(5),
    )?;
    assert!(openai.complete(sample_chat_request(false)).await.is_err());

    let forwarded = target
        .received_requests()
        .await
        .ok_or("wiremock did not record requests")?;
    assert!(
        forwarded.is_empty(),
        "redirect target received {} request(s)",
        forwarded.len()
    );
    Ok(())
}

#[tokio::test]
async fn listing_provider_lists_models_without_configured_ones_and_sends_the_key() -> TestResult {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/models"))
        .and(header("authorization", "Bearer sk-listing"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"data": [{"id": "model-b"}, {"id": "model-a"}]})),
        )
        .expect(1)
        .mount(&server)
        .await;

    let provider = OpenAiCompatibleProvider::for_listing(
        format!("{}/v1", server.uri()),
        Some(ApiKey::new("sk-listing".to_owned())),
        Duration::from_secs(5),
    )?;
    assert_eq!(provider.test_connection().await?, ["model-b", "model-a"]);
    // Not usable for inference: no model is configured.
    assert!(provider.complete(sample_chat_request(false)).await.is_err());
    Ok(())
}

#[test]
fn listing_provider_still_validates_the_url() {
    assert!(
        OpenAiCompatibleProvider::for_listing("ftp://nope", None, Duration::from_secs(1)).is_err()
    );
}

// --- Response size limit ---

/// Provider response bodies larger than this are refused (`providers::MAX_RESPONSE_BYTES`).
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// `json` padded with trailing spaces (still valid JSON) to exactly `len` bytes.
fn padded_json(json: &serde_json::Value, len: usize) -> Vec<u8> {
    let mut body = json.to_string().into_bytes();
    assert!(body.len() <= len);
    body.resize(len, b' ');
    body
}

#[tokio::test]
async fn oversized_response_bodies_are_refused_at_the_limit() -> TestResult {
    let chat = json!({"choices": [{"message": {"content": "Hello"}}]});
    let embed = json!({"data": [{"index": 0, "embedding": [0.1, 0.2]}]});
    let models = json!({"data": [{"id": "chat:test"}, {"id": "embed:test"}]});

    // Exactly at the limit still works.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(padded_json(&chat, MAX_RESPONSE_BYTES), "application/json"),
        )
        .mount(&server)
        .await;
    let provider = local_provider(format!("{}/v1/", server.uri()))?;
    assert_eq!(
        provider.complete(sample_chat_request(false)).await?.text,
        "Hello"
    );

    // One byte over the limit is refused on every OpenAI-compatible endpoint.
    let over = MAX_RESPONSE_BYTES + 1;
    let server = MockServer::start().await;
    for (verb, endpoint, response) in [
        ("POST", "/v1/chat/completions", &chat),
        ("POST", "/v1/embeddings", &embed),
        ("GET", "/v1/models", &models),
    ] {
        Mock::given(method(verb))
            .and(path(endpoint))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(padded_json(response, over), "application/json"),
            )
            .mount(&server)
            .await;
    }
    let provider = local_provider(format!("{}/v1/", server.uri()))?;
    assert_eq!(
        provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::InvalidResponse)
    );
    assert_eq!(
        provider.embed(&["hello".to_owned()]).await,
        Err(ProviderError::InvalidResponse)
    );
    assert!(matches!(
        provider.test_connection().await,
        Err(ConnectionTestError::Provider(
            ProviderError::InvalidResponse
        ))
    ));

    // The same limit applies to Anthropic.
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            padded_json(
                &json!({"content": [{"type": "text", "text": "Hello"}]}),
                over,
            ),
            "application/json",
        ))
        .mount(&server)
        .await;
    let provider = AnthropicProvider::new(
        server.uri(),
        "claude-sonnet-4-5",
        ApiKey::new("test-anthropic-key".to_owned()),
        Duration::from_secs(5),
    )?;
    assert_eq!(
        provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::InvalidResponse)
    );
    Ok(())
}

#[tokio::test]
async fn an_unbounded_chunked_response_is_refused_without_reading_it_all() -> TestResult {
    use std::io::{Read, Write};

    // A server that sends no Content-Length and streams far more than the limit.
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let base_url = format!("http://{}/v1/", listener.local_addr()?);
    let server = std::thread::spawn(move || -> std::io::Result<usize> {
        let (mut stream, _) = listener.accept()?;
        // Never block the test forever if the client stops reading without closing.
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut request = [0_u8; 8192];
        let _ = stream.read(&mut request)?;
        stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n",
        )?;
        let chunk = vec![b' '; 1024 * 1024];
        let mut sent = 0;
        for _ in 0..64 {
            if stream
                .write_all(format!("{:x}\r\n", chunk.len()).as_bytes())
                .and_then(|()| stream.write_all(&chunk))
                .and_then(|()| stream.write_all(b"\r\n"))
                .is_err()
            {
                break;
            }
            sent += chunk.len();
        }
        let _ = stream.write_all(b"0\r\n\r\n");
        Ok(sent)
    });

    let provider = local_provider(base_url)?;
    assert_eq!(
        provider.complete(sample_chat_request(false)).await,
        Err(ProviderError::InvalidResponse)
    );
    drop(provider);
    // Join off the runtime thread so the client can close its side of the connection.
    let sent = tokio::task::spawn_blocking(move || server.join())
        .await?
        .map_err(|_| "server thread panicked")??;
    assert!(
        sent < 64 * 1024 * 1024,
        "the client kept reading after the limit ({sent} bytes sent)"
    );
    Ok(())
}
