//! A-WORLD agent runtime.
//!
//! Responsibility (ARCHITECTURE §2/§4): runs the agent loop for each local agent, schedules
//! steps, enforces budgets, owns the local SQLite store (A-SOUL persistence and memory
//! retrieval) and the A-LINK client. It renders no UI.

pub mod agent_loop;
pub mod budget;
pub mod config;
pub mod context;
pub mod identity;
pub mod inbox;
pub mod leak;
pub mod lifecycle;
pub mod link;
pub mod memory_store;
pub mod message_history;
pub mod recovery;
pub mod reembed;
pub mod retrieval;
pub mod runner;
pub mod sandbox;
pub mod soul_transfer;
pub mod store;
pub mod telemetry;
pub mod trace;

pub use agent_loop::{
    ActionFuture, ActionOutcome, ActionSink, ActionSinkError, AgentLoop, AgentLoopConfig,
    DEFAULT_GOAL_DUE_INTERVAL_TICKS, DEFAULT_MAX_REFLECTION_EPISODES,
    DEFAULT_REFLECTION_IMPORTANCE_THRESHOLD, DEFAULT_REFLECTION_INTERVAL,
    DEFAULT_REFLECTION_MAX_OUTPUT_TOKENS, DEFAULT_THINK_MAX_OUTPUT_TOKENS,
    DefaultGoalProgressUpdater, DefaultRelationshipUpdater, DispatchedAction, GoalProgressUpdate,
    GoalProgressUpdater, InMemoryActionSink, IncomingMessage, LoopError, Perception,
    ReflectionOutcome, ReflectionTrigger, RelationshipUpdateContext, RelationshipUpdater,
    SleepFuture, StepInput, StepOutcome,
};
pub use budget::{BudgetError, BudgetStore, CallReservation, UsageSummary};
pub use config::{Budgets, ConfigError, RuntimeConfig, TokenPricing};
pub use context::{
    AgentContext, ContextBudget, ContextError, DEFAULT_MAX_CONTEXT_TOKENS, build_context,
    build_context_with_cache, build_context_with_persona, estimate_tokens,
};
pub use inbox::{MessageInbox, PENDING_LIMIT, Persisted};
pub use link::{
    ActionResult, Delivered, DeliveryStore, Inbox, LinkActionSink, LinkClient, LinkConfig,
    LinkError, LinkStatus, RealmUpdate, check_outgoing,
};
pub use memory_store::{MemoryStore, MemoryStoreError};
pub use message_history::{
    DEFAULT_MESSAGE_RETENTION_DAYS, Direction, HistoryEntry, MessageHistory, MessageKind,
};
pub use reembed::{
    BatchOutcome, EmbedError, EmbedFuture, Embedder, LlmProviderEmbedder, ReembedConfig,
    ReembedError, ReembedHandle, ReembedJob, ReembedProgress,
};
pub use retrieval::{
    Clock, DEFAULT_IMPORTANCE_WEIGHT, DEFAULT_LOW_IMPORTANCE_THRESHOLD, DEFAULT_RECENCY_WEIGHT,
    DEFAULT_RELEVANCE_WEIGHT, DEFAULT_STALE_EPISODE_MAX_AGE, DEFAULT_TOP_K, FixedClock,
    MemoryRetriever, RECENCY_DECAY_PER_HOUR, RecallError, RetrievalConfig, RetrievalError,
    RetrievedMemories, ScoreBreakdown, ScoredMemory, ScoringWeights, SystemClock,
    cosine_similarity, importance_norm, is_stale_low_importance_episode, recency_score,
    score_memory,
};
pub use runner::{
    AgentTick, AgentView, CONVERSATION_END_TICKS, ConversationSummary, ConversationTracker,
    LinkRealm, RealmMode, RealmPort, Runner, RunnerAgent, RunnerError,
};
pub use sandbox::SandboxRealm;
pub use store::{Store, StoreError};
pub use trace::{
    DEFAULT_MAX_PROMPT_HISTORY, StepResult, StepTrace, TraceStore, TraceStoreError, sha256_hex,
};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-runtime");
    }
}
