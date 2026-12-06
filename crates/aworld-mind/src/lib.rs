//! A-MIND: reasoning.
//!
//! Responsibility (ARCHITECTURE §2/§8): the `LlmProvider` trait, provider implementations,
//! prompt assembly and parsing model output into actions. It stores no state and knows
//! nothing about transport.

pub mod mock;
pub mod persona;
pub mod provider;
pub mod providers;
pub mod reflection;
pub mod think;

pub use mock::{MockCall, MockEmbeddingBatch, MockProvider};
pub use provider::{
    AgentProviderConfig, Completion, CompletionRequest, Embedding, FallbackProviderConfig,
    LlmProvider, Message, ProviderConfig, ProviderError, ProviderFuture, ProviderKind, Role,
    TokenUsage,
};
pub use providers::{
    AnthropicProvider, ApiKey, ApiKeyResolver, ConnectionTestError, DEFAULT_LOCAL_TIMEOUT,
    DEFAULT_TIMEOUT, LocalModelPreset, OpenAiCompatibleProvider, ProviderInitError, build_provider,
    build_provider_with_resolver,
};

use serde_json::Value;

fn json_request(
    system: impl Into<String>,
    user: impl Into<String>,
    max_tokens: u32,
) -> CompletionRequest {
    CompletionRequest {
        messages: vec![Message::system(system), Message::user(user)],
        max_tokens,
        temperature: None,
        json_output: true,
    }
}

fn untrusted_block(data: Value) -> String {
    // JSON preserves record boundaries. Escape angle brackets so input cannot close the block.
    let data = data
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e");
    format!("<UNTRUSTED>\n{data}\n</UNTRUSTED>")
}

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-mind");
    }
}
