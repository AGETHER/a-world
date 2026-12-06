//! Opt-in live API integration tests for real OpenAI-compatible and Anthropic endpoints (MVP-15).
//!
//! These tests skip immediately without making any network calls unless `AWORLD_TEST_OPENAI_KEY`
//! or `AWORLD_TEST_ANTHROPIC_KEY` is set in the environment.

use std::env;

use aworld_mind::{
    AnthropicProvider, ApiKey, CompletionRequest, DEFAULT_TIMEOUT, LlmProvider, Message,
    OpenAiCompatibleProvider,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

#[tokio::test]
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
