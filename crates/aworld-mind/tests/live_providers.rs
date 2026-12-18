//! Opt-in live API integration tests for OpenAI-compatible, Anthropic, and Ollama endpoints.
//!
//! These tests are `#[ignore]`d, so a normal `cargo test` never reports them as passed. Run them
//! with `-- --ignored`; each still skips without network calls unless its variable is set:
//! `AWORLD_TEST_OPENAI_KEY`, `AWORLD_TEST_ANTHROPIC_KEY`, or `AWORLD_TEST_OLLAMA_URL`.

use std::env;

use aworld_mind::{
    AnthropicProvider, ApiKey, CompletionRequest, DEFAULT_LOCAL_TIMEOUT, DEFAULT_TIMEOUT,
    LlmProvider, LocalModelPreset, Message, OpenAiCompatibleProvider,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[tokio::test]
#[ignore = "calls a live provider: set its AWORLD_TEST_* variables and run with --ignored"]
async fn live_openai_compatible_complete_and_embed_opt_in() -> TestResult {
    let Some(api_key) = non_empty_env("AWORLD_TEST_OPENAI_KEY") else {
        return Ok(());
    };

    let base_url = non_empty_env("AWORLD_TEST_OPENAI_BASE_URL")
        .unwrap_or_else(|| "https://api.openai.com/v1".to_owned());
    let chat_model =
        non_empty_env("AWORLD_TEST_OPENAI_MODEL").unwrap_or_else(|| "gpt-4o-mini".to_owned());
    let embed_model = non_empty_env("AWORLD_TEST_OPENAI_EMBED_MODEL")
        .unwrap_or_else(|| "text-embedding-3-small".to_owned());

    let provider = OpenAiCompatibleProvider::new(
        base_url,
        Some(chat_model),
        Some(embed_model),
        Some(ApiKey::new(api_key)),
        DEFAULT_TIMEOUT,
    )?;

    let completion = provider
        .complete(CompletionRequest {
            messages: vec![
                Message::system("Reply with a short JSON object containing {\"ok\": true}."),
                Message::user("Ping"),
            ],
            max_tokens: 32,
            temperature: Some(0.0),
            json_output: true,
        })
        .await?;
    assert!(!completion.text.trim().is_empty());
    assert!(completion.usage.total_tokens() > 0);

    let embeddings = provider
        .embed(&["A-WORLD live embedding check".to_owned()])
        .await?;
    assert_eq!(embeddings.len(), 1);
    assert!(!embeddings[0].is_empty());
    Ok(())
}

#[tokio::test]
#[ignore = "calls a live provider: set its AWORLD_TEST_* variables and run with --ignored"]
async fn live_anthropic_complete_opt_in() -> TestResult {
    let Some(api_key) = non_empty_env("AWORLD_TEST_ANTHROPIC_KEY") else {
        return Ok(());
    };

    let base_url = non_empty_env("AWORLD_TEST_ANTHROPIC_BASE_URL")
        .unwrap_or_else(|| "https://api.anthropic.com".to_owned());
    let model = non_empty_env("AWORLD_TEST_ANTHROPIC_MODEL")
        .unwrap_or_else(|| "claude-3-5-haiku-latest".to_owned());

    let provider = AnthropicProvider::new(base_url, model, ApiKey::new(api_key), DEFAULT_TIMEOUT)?;

    let completion = provider
        .complete(CompletionRequest {
            messages: vec![
                Message::system("Reply with a short JSON object containing {\"ok\": true}."),
                Message::user("Ping"),
            ],
            max_tokens: 32,
            temperature: Some(0.0),
            json_output: true,
        })
        .await?;
    assert!(!completion.text.trim().is_empty());
    assert!(completion.usage.total_tokens() > 0);
    Ok(())
}

#[tokio::test]
#[ignore = "calls a live provider: set its AWORLD_TEST_* variables and run with --ignored"]
async fn live_ollama_lists_models_and_runs_chat_and_embeddings_opt_in() -> TestResult {
    let Some(base_url) = non_empty_env("AWORLD_TEST_OLLAMA_URL") else {
        return Ok(());
    };
    let chat_model =
        non_empty_env("AWORLD_TEST_OLLAMA_CHAT_MODEL").unwrap_or_else(|| "llama3.2:1b".to_owned());
    let embedding_model = non_empty_env("AWORLD_TEST_OLLAMA_EMBED_MODEL")
        .unwrap_or_else(|| "nomic-embed-text:latest".to_owned());
    let mut config = LocalModelPreset::Ollama.config(Some(chat_model), Some(embedding_model));
    config.base_url = base_url;
    let provider = OpenAiCompatibleProvider::from_config(&config, None, DEFAULT_LOCAL_TIMEOUT)?;

    let models = provider.test_connection().await?;
    assert!(models.len() >= 2);
    let completion = provider
        .complete(CompletionRequest {
            messages: vec![Message::user("Say hello in one sentence.")],
            max_tokens: 32,
            temperature: Some(0.0),
            json_output: false,
        })
        .await?;
    assert!(!completion.text.trim().is_empty());

    let embeddings = provider
        .embed(&["A-WORLD local embedding check".to_owned()])
        .await?;
    assert_eq!(embeddings.len(), 1);
    assert!(!embeddings[0].is_empty());
    Ok(())
}
