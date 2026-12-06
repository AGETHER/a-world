//! A-MIND: reasoning.
//!
//! Responsibility (ARCHITECTURE §2/§8): the `LlmProvider` trait, provider implementations,
//! prompt assembly and parsing model output into actions. It stores no state and knows
//! nothing about transport.

pub mod mock;
pub mod persona;
pub mod provider;
pub mod providers;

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

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-mind");
    }
}
