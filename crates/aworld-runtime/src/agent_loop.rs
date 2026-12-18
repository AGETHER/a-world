//! Agent reasoning and execution loop: perceive → recall → think → act → remember
//! (docs/AGENT_LIFECYCLE.md §2–3, ARCHITECTURE §4, MVP-17).
//!
//! # Skip rule and "goal due"
//!
//! To avoid unnecessary LLM and embedding calls (PROJECT_RULES §7), [`AgentLoop::step`] checks
//! whether anything new was perceived (`events` or `messages` non-empty) or whether a goal is
//! due. A goal is **due** when the agent has at least one `GoalStatus::Active` goal and either:
//!
//! 1. The caller explicitly sets [`StepInput::goal_due`] to `true`, or
//! 2. [`AgentLoopConfig::goal_due_interval_ticks`] is `Some(n)` (`n >= 1`) and this tick would
//!    be the `n`-th consecutive idle tick since the last non-skipped step (default `Some(6)`,
//!    i.e. 60 s at the default 10 s realm tick).
//!
//! When neither condition holds, the step immediately takes [`Action::Wait`] with **zero**
//! `complete()` calls and **zero** `embed()` calls, updates tick drives, and records a
//! [`StepResult::Skipped`] trace.
//!
//! # Step persistence boundary
//!
//! All LLM calls, embedding calls, and [`ActionSink::dispatch`] I/O run outside SQLite write
//! transactions. A step that dispatches uses two transactions:
//!
//! 1. **Intent**, right before dispatch: re-read the lifecycle state. If the agent is still
//!    `Awake`, commit the trace as [`StepResult::DispatchPending`] together with step usage,
//!    memory access timestamps and prompt pruning. Otherwise commit the trace as
//!    [`StepResult::Aborted`] and do not dispatch. A state change after this commit does not
//!    recall the action.
//! 2. **Result**, after dispatch: finalize the trace and write the episode, relationships, and
//!    drive/goal updates (or the provider pause) atomically.
//!
//! The result transaction applies only loop-owned changes to a soul read under its write lock:
//! drive events as deltas, and a goal progress note only if that goal is unchanged since the
//! step began. Concurrent owner edits are therefore kept. A user pause or sleep during dispatch
//! still records the executed action; a retired (read-only) agent only gets its trace
//! finalized. In-memory loop state (idle-tick counter and visited locations) is updated only
//! after commit succeeds.
//!
//! # Failure handling
//!
//! Model parsing/validation failures trigger at most **one** corrective retry via
//! [`aworld_mind::think::build_retry_request`], then fall back to [`Action::Wait`]. Provider
//! errors during recall or think trigger bounded retries and optional consented chat fallback.
//! If recovery fails, the loop dispatches [`Action::Wait`] under the same two transactions and
//! commits the failure trace result and pause together.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration as StdDuration;

use aworld_core::ValidationError;
use aworld_core::memory::{
    Embedding as MemoryEmbedding, Memory, MemoryId, MemoryKind, RelationshipRecord,
    limits as memory_limits,
};
use aworld_core::motivation::DriveEvent;
use aworld_core::soul::{AgentId, Drives, PublicKey, Soul, limits as soul_limits};
use aworld_mind::persona::PersonaCache;
use aworld_mind::reflection::{build_reflection_request, fallback_importance, parse_reflections};
use aworld_mind::think::{
    PromptInput, build_retry_request, build_think_request, parse_think_output,
};
use aworld_mind::{Completion, CompletionRequest, LlmProvider, ProviderError, Role, TokenUsage};
use aworld_realm::{Action, RealmEvent};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use tracing::Instrument;
use uuid::Uuid;

use crate::budget::{BudgetCheck, BudgetError, BudgetStore};
use crate::config::Budgets;
use crate::context::{
    AgentContext, ContextBudget, ContextError, build_context_with_persona, estimate_tokens,
};
use crate::inbox::MessageInbox;
use crate::lifecycle::{
    AgentState, LifecycleError, current_state, record_budget_pause_on, record_provider_pause_on,
};
use crate::memory_store::{MemoryStore, MemoryStoreError};
use crate::retrieval::{Clock, MemoryRetriever, RetrievalConfig, RetrievalError, SystemClock};
use crate::store::{Store, StoreError};
use crate::telemetry;
use crate::trace::{
    DEFAULT_MAX_PROMPT_HISTORY, StepResult, StepTrace, TraceStore, TraceStoreError, sha256_hex,
};

mod provider_recovery;

pub use provider_recovery::SleepFuture;
use provider_recovery::{
    ChatAttempt, ChatRun, ConfiguredFallback, FallbackSession, ProviderFailure,
};

/// Default consecutive idle ticks before an active goal is considered due (60 s at 10 s/tick).
pub const DEFAULT_GOAL_DUE_INTERVAL_TICKS: u64 = 6;

/// Default cumulative importance of new episodes required to trigger reflection
/// (docs/A_SOUL_SPEC.md §2.3).
pub const DEFAULT_REFLECTION_IMPORTANCE_THRESHOLD: u32 = 100;

/// Default elapsed time after which reflection triggers when at least one new episode exists
/// (docs/A_SOUL_SPEC.md §2.3).
pub const DEFAULT_REFLECTION_INTERVAL: Duration = Duration::hours(24);

/// Default maximum output tokens requested for a think completion (from `Budgets::default`).
pub const DEFAULT_THINK_MAX_OUTPUT_TOKENS: u32 = 2_000;

/// Default maximum output tokens requested for a reflection completion.
pub const DEFAULT_REFLECTION_MAX_OUTPUT_TOKENS: u32 = 512;

/// Default maximum number of recent unreflected episodes included in one reflection prompt.
pub const DEFAULT_MAX_REFLECTION_EPISODES: usize = 50;

const MAX_PROMPT_INCOMING_LINES: usize = 64;

/// A direct message delivered to the agent since the last step (A-LINK, MVP-22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingMessage {
    /// Sender's global identity (Ed25519 public key).
    pub from: PublicKey,
    /// Message text (always placed inside the `<UNTRUSTED>` prompt block).
    pub text: String,
    /// Envelope ID for messages from the durable inbox ([`crate::inbox`]). The step that
    /// perceives the message marks it processed with its intent commit. Not shown to the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope_id: Option<Uuid>,
}

/// Inputs supplied by the scheduler/realm for one call to [`AgentLoop::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepInput {
    /// Monotonic realm tick number.
    pub tick: u64,
    /// Name of the agent's current location.
    pub location: String,
    /// Permitted destination names for [`Action::Move`]. Empty forbids movement.
    pub allowed_locations: Vec<String>,
    /// Public keys of agents currently present in `location`.
    pub present_agents: Vec<PublicKey>,
    /// New realm events observed since the last step.
    pub events: Vec<RealmEvent>,
    /// New direct messages received since the last step.
    pub messages: Vec<IncomingMessage>,
    /// Explicitly marks an active goal as due on this tick (in addition to the periodic idle
    /// check in [`AgentLoopConfig::goal_due_interval_ticks`]).
    pub goal_due: bool,
}

/// Structured output of Stage 1 (Perceive) in the agent loop (docs/AGENT_LIFECYCLE.md §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Perception {
    /// Realm tick number.
    pub tick: u64,
    /// Current location name.
    pub location: String,
    /// Public keys of other agents present in the location.
    pub present_agents: Vec<PublicKey>,
    /// New realm events perceived in this step.
    pub events: Vec<RealmEvent>,
    /// New direct messages perceived in this step.
    pub messages: Vec<IncomingMessage>,
    /// Snapshot of the agent's simulated drive levels at the start of the step.
    pub drives: Drives,
    /// Whether an active goal was considered due on this step.
    pub goal_due: bool,
}

impl Perception {
    /// Returns `true` when at least one new realm event or direct message was perceived.
    pub fn has_new_observations(&self) -> bool {
        !self.events.is_empty() || !self.messages.is_empty()
    }

    /// Short, deterministic summary of the agent's current situation (excluding untrusted text).
    pub fn situation_summary(&self) -> String {
        let mut summary = format!(
            "Tick {} in {}. Other agents present: {}.",
            self.tick,
            self.location,
            self.present_agents.len()
        );
        if self.goal_due {
            summary.push_str(" Active goal check is due.");
        }
        summary
    }

    /// Renders incoming realm events and direct messages as strings for the `<UNTRUSTED>` block.
    pub fn render_incoming(&self) -> Vec<String> {
        self.incoming_lines().collect()
    }

    fn incoming_lines(&self) -> impl Iterator<Item = String> + '_ {
        self.events.iter().map(render_realm_event).chain(
            self.messages
                .iter()
                .map(|message| format!("Direct message from {}: {}", message.from.0, message.text)),
        )
    }

    /// Builds a concise query string for embedding-based memory retrieval.
    fn retrieval_query(&self, soul: &Soul) -> String {
        let mut incoming = self.incoming_lines();
        if let Some(first) = incoming.next() {
            let mut query = format!("Location: {}. {first}", self.location);
            for line in incoming {
                if query.chars().count() >= memory_limits::CONTENT {
                    break;
                }
                query.push(' ');
                query.push_str(&line);
            }
            return truncate_chars(&query, memory_limits::CONTENT);
        }
        let goals = soul
            .motivation
            .active_goals()
            .into_iter()
            .map(|g| g.text.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        truncate_chars(
            &format!("Location: {}. Active goals: {}", self.location, goals),
            memory_limits::CONTENT,
        )
    }
}

/// Outcome returned by an [`ActionSink`] after submitting a locally validated action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ActionOutcome {
    /// The realm accepted the action.
    Accepted {
        /// Optional realm detail.
        detail: Option<String>,
    },
    /// The realm rejected the action (recorded as an episode; never crashes the loop).
    Rejected {
        /// Rejection reason reported by the realm.
        reason: String,
    },
}

/// Transport or local dispatch failure from an [`ActionSink`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("action dispatch failed: {0}")]
pub struct ActionSinkError(pub String);

impl ActionSinkError {
    /// Creates an [`ActionSinkError`] with a secret-free message.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Boxed future returned by [`ActionSink::dispatch`].
pub type ActionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ActionOutcome, ActionSinkError>> + Send + 'a>>;

/// Destination for locally validated actions (realm connection arrives in MVP-22/MVP-27).
pub trait ActionSink: Send + Sync {
    /// Submits a locally validated `action` for `agent_id` on `tick`.
    fn dispatch(&self, agent_id: AgentId, tick: u64, action: Action) -> ActionFuture<'_>;
}

impl<T: ActionSink + ?Sized> ActionSink for &T {
    fn dispatch(&self, agent_id: AgentId, tick: u64, action: Action) -> ActionFuture<'_> {
        (**self).dispatch(agent_id, tick, action)
    }
}

impl<T: ActionSink + ?Sized> ActionSink for Box<T> {
    fn dispatch(&self, agent_id: AgentId, tick: u64, action: Action) -> ActionFuture<'_> {
        (**self).dispatch(agent_id, tick, action)
    }
}

impl<T: ActionSink + ?Sized> ActionSink for Arc<T> {
    fn dispatch(&self, agent_id: AgentId, tick: u64, action: Action) -> ActionFuture<'_> {
        (**self).dispatch(agent_id, tick, action)
    }
}

/// One action observed by [`InMemoryActionSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchedAction {
    /// Acting agent.
    pub agent_id: AgentId,
    /// Realm tick.
    pub tick: u64,
    /// Locally validated action submitted by the loop.
    pub action: Action,
}

#[derive(Debug, Default)]
struct InMemorySinkState {
    outcomes: std::collections::VecDeque<Result<ActionOutcome, ActionSinkError>>,
    dispatched: Vec<DispatchedAction>,
}

/// In-memory [`ActionSink`] for tests and offline development.
///
/// Accepts every dispatched action by default, or returns scripted outcomes/errors from a FIFO
/// queue when preloaded via [`Self::with_outcomes`] or [`Self::push_outcome`].
#[derive(Debug, Default)]
pub struct InMemoryActionSink {
    state: Mutex<InMemorySinkState>,
}

impl InMemoryActionSink {
    /// Creates an in-memory sink that accepts all actions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an in-memory sink preloaded with scripted FIFO outcomes.
    pub fn with_outcomes(
        outcomes: impl IntoIterator<Item = Result<ActionOutcome, ActionSinkError>>,
    ) -> Self {
        Self {
            state: Mutex::new(InMemorySinkState {
                outcomes: outcomes.into_iter().collect(),
                dispatched: Vec::new(),
            }),
        }
    }

    /// Appends one scripted outcome to the FIFO queue.
    pub fn push_outcome(&self, outcome: Result<ActionOutcome, ActionSinkError>) {
        self.lock_state().outcomes.push_back(outcome);
    }

    /// Returns all dispatched records in submission order.
    pub fn dispatched(&self) -> Vec<DispatchedAction> {
        self.lock_state().dispatched.clone()
    }

    /// Returns only the [`Action`] values dispatched, in submission order.
    pub fn actions(&self) -> Vec<Action> {
        self.lock_state()
            .dispatched
            .iter()
            .map(|entry| entry.action.clone())
            .collect()
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, InMemorySinkState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ActionSink for InMemoryActionSink {
    fn dispatch(&self, agent_id: AgentId, tick: u64, action: Action) -> ActionFuture<'_> {
        Box::pin(async move {
            let mut state = self.lock_state();
            state.dispatched.push(DispatchedAction {
                agent_id,
                tick,
                action,
            });
            state
                .outcomes
                .pop_front()
                .unwrap_or(Ok(ActionOutcome::Accepted { detail: None }))
        })
    }
}

/// Context passed to [`RelationshipUpdater`] during the Remember stage.
#[derive(Debug, Clone)]
pub struct RelationshipUpdateContext<'a> {
    /// Owning agent ID.
    pub agent_id: AgentId,
    /// Owning agent's global identity.
    pub agent_public_key: &'a PublicKey,
    /// Current tick.
    pub tick: u64,
    /// Step timestamp.
    pub now: OffsetDateTime,
    /// Step perception.
    pub perception: &'a Perception,
    /// Executed action.
    pub action: &'a Action,
    /// Outcome reported by the sink.
    pub outcome: &'a ActionOutcome,
    /// Existing persisted relationship records for peers involved in this step.
    pub existing: &'a [RelationshipRecord],
}

/// Pure hook computing relationship record updates during the Remember stage.
///
/// Returned records are persisted atomically inside the step's [`Store::begin_step`]
/// transaction.
pub trait RelationshipUpdater: Send + Sync {
    /// Computes relationship records to upsert for peers interacted with in this step.
    fn compute_updates(&self, ctx: &RelationshipUpdateContext<'_>) -> Vec<RelationshipRecord>;
}

/// Default local [`RelationshipUpdater`].
///
/// Refreshes `last_seen` for every peer interacted with during the step (incoming speech,
/// messages, arrivals, or outbound direct messages), creating an initial neutral record when
/// a peer is encountered for the first time.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultRelationshipUpdater;

impl RelationshipUpdater for DefaultRelationshipUpdater {
    fn compute_updates(&self, ctx: &RelationshipUpdateContext<'_>) -> Vec<RelationshipRecord> {
        let peers = involved_peers(ctx.agent_public_key, ctx.perception, ctx.action);
        if peers.is_empty() {
            return Vec::new();
        }
        let existing_by_key: HashMap<&str, &RelationshipRecord> = ctx
            .existing
            .iter()
            .map(|r| (r.peer_public_key.0.as_str(), r))
            .collect();

        let mut updates = Vec::with_capacity(peers.len());
        for peer in peers {
            if let Some(prev) = existing_by_key.get(peer.0.as_str()) {
                updates.push(RelationshipRecord {
                    agent_id: ctx.agent_id,
                    peer_public_key: peer,
                    summary: prev.summary.clone(),
                    sentiment: prev.sentiment,
                    last_seen: ctx.now,
                });
            } else {
                let summary = truncate_chars(
                    &format!(
                        "Observed in {} on tick {}.",
                        ctx.perception.location, ctx.tick
                    ),
                    memory_limits::RELATIONSHIP_SUMMARY,
                );
                updates.push(RelationshipRecord {
                    agent_id: ctx.agent_id,
                    peer_public_key: peer,
                    summary,
                    sentiment: 0.0,
                    last_seen: ctx.now,
                });
            }
        }
        updates
    }
}

/// One goal progress note update to apply during the Remember stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalProgressUpdate {
    /// Target goal ID inside `soul.motivation.goals`.
    pub goal_id: Uuid,
    /// Replacement progress note (clamped to `soul::limits::PROGRESS_NOTE` before saving).
    pub progress_note: String,
}

/// Pure hook computing optional goal progress note updates during the Remember stage.
pub trait GoalProgressUpdater: Send + Sync {
    /// Computes goal progress updates from the step's thought, action, and outcome.
    fn compute_updates(
        &self,
        soul: &Soul,
        perception: &Perception,
        thought: Option<&str>,
        action: &Action,
        outcome: &ActionOutcome,
    ) -> Vec<GoalProgressUpdate>;
}

/// Default local [`GoalProgressUpdater`].
///
/// On an accepted non-`Wait` action, updates the highest-priority active goal's `progress_note`
/// with a concise summary derived from the step's thought (or action).
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultGoalProgressUpdater;

impl GoalProgressUpdater for DefaultGoalProgressUpdater {
    fn compute_updates(
        &self,
        soul: &Soul,
        perception: &Perception,
        thought: Option<&str>,
        action: &Action,
        outcome: &ActionOutcome,
    ) -> Vec<GoalProgressUpdate> {
        if matches!(action, Action::Wait) || !matches!(outcome, ActionOutcome::Accepted { .. }) {
            return Vec::new();
        }
        let Some(top_goal) = soul.motivation.active_goals().into_iter().next() else {
            return Vec::new();
        };
        let detail = thought
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(|t| truncate_chars(t, 240))
            .unwrap_or_else(|| describe_action(action));
        let note = truncate_chars(
            &format!("Tick {}: {}", perception.tick, detail),
            soul_limits::PROGRESS_NOTE,
        );
        vec![GoalProgressUpdate {
            goal_id: top_goal.id,
            progress_note: note,
        }]
    }
}

/// Configuration for [`AgentLoop`].
#[derive(Debug, Clone, PartialEq)]
pub struct AgentLoopConfig {
    /// Maximum chat LLM calls per agent per UTC hour (default: 120, docs/PRODUCT_SPEC.md).
    pub calls_per_hour: u32,
    /// Maximum context tokens per step (default: 8,000).
    pub max_context_tokens: u32,
    /// Maximum output tokens across think calls in a step (default: 2,000).
    pub max_output_tokens: u32,
    /// Maximum output tokens for a reflection completion (default: 512, clamped to
    /// `max_output_tokens`).
    pub max_reflection_output_tokens: u32,
    /// Number of recent steps per agent whose full prompt text is kept (default: 200).
    pub max_prompt_history: usize,
    /// Retrieval weights, top-k, and stale-episode settings.
    pub retrieval: RetrievalConfig,
    /// Consecutive idle ticks before an active goal is considered due (default: `Some(6)`).
    /// Set to `None` to wake on idle ticks only when [`StepInput::goal_due`] is `true`.
    pub goal_due_interval_ticks: Option<u64>,
    /// Cumulative importance of new episodes since last reflection that triggers reflection
    /// (default: 100, docs/A_SOUL_SPEC.md §2.3).
    pub reflection_importance_threshold: u32,
    /// Elapsed time since last reflection (or birth) after which reflection triggers when at
    /// least one new episode exists (default: 24 hours).
    pub reflection_interval: Duration,
    /// Maximum number of recent unreflected episodes passed into one reflection request
    /// (default: 50).
    pub max_reflection_episodes: usize,
    /// Whether [`AgentLoop::step`] automatically checks and runs reflection after a non-skipped
    /// step (default: `true`).
    pub auto_reflect: bool,
    /// Optional provider label recorded in [`StepTrace::provider`]. Defaults to
    /// `soul.meta.mind.provider` when `None`.
    pub provider_label: Option<String>,
    /// Label for embedding-only failures in the trace. Defaults to `"embedding"`.
    pub embedding_provider_label: Option<String>,
    /// Minimum time between single-call primary recovery probes (default: 10 minutes).
    pub primary_retry_interval: Duration,
}

impl Default for AgentLoopConfig {
    fn default() -> Self {
        let budgets = Budgets::default();
        Self {
            calls_per_hour: budgets.calls_per_hour,
            max_context_tokens: budgets.max_context_tokens,
            max_output_tokens: budgets.max_output_tokens_per_step,
            max_reflection_output_tokens: DEFAULT_REFLECTION_MAX_OUTPUT_TOKENS,
            max_prompt_history: DEFAULT_MAX_PROMPT_HISTORY,
            retrieval: RetrievalConfig::default(),
            goal_due_interval_ticks: Some(DEFAULT_GOAL_DUE_INTERVAL_TICKS),
            reflection_importance_threshold: DEFAULT_REFLECTION_IMPORTANCE_THRESHOLD,
            reflection_interval: DEFAULT_REFLECTION_INTERVAL,
            max_reflection_episodes: DEFAULT_MAX_REFLECTION_EPISODES,
            auto_reflect: true,
            provider_label: None,
            embedding_provider_label: None,
            primary_retry_interval: Duration::minutes(10),
        }
    }
}

impl AgentLoopConfig {
    /// Builds a default loop config adopting call and token budgets from [`Budgets`].
    pub fn from_budgets(budgets: &Budgets) -> Self {
        Self {
            calls_per_hour: budgets.calls_per_hour,
            max_context_tokens: budgets.max_context_tokens,
            max_output_tokens: budgets.max_output_tokens_per_step,
            ..Self::default()
        }
    }

    /// Returns the effective [`Budgets`] configured on this loop.
    pub fn budgets(&self) -> Budgets {
        Budgets {
            calls_per_hour: self.calls_per_hour,
            max_output_tokens_per_step: self.max_output_tokens,
            max_context_tokens: self.max_context_tokens,
        }
    }

    /// Validates all configuration parameters.
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.budgets().validate()?;
        if self.max_reflection_output_tokens == 0 {
            return Err(ValidationError::new(
                "loop.max_reflection_output_tokens",
                "must be greater than 0",
            ));
        }
        if let Some(0) = self.goal_due_interval_ticks {
            return Err(ValidationError::new(
                "loop.goal_due_interval_ticks",
                "must be at least 1 when set",
            ));
        }
        if self.reflection_importance_threshold == 0 {
            return Err(ValidationError::new(
                "loop.reflection_importance_threshold",
                "must be greater than 0",
            ));
        }
        if self.reflection_interval <= Duration::ZERO {
            return Err(ValidationError::new(
                "loop.reflection_interval",
                "must be positive",
            ));
        }
        if self.max_reflection_episodes == 0 {
            return Err(ValidationError::new(
                "loop.max_reflection_episodes",
                "must be at least 1",
            ));
        }
        for (field, label) in [
            ("loop.provider_label", self.provider_label.as_deref()),
            (
                "loop.embedding_provider_label",
                self.embedding_provider_label.as_deref(),
            ),
        ] {
            if label.is_some_and(|label| label.trim().is_empty()) {
                return Err(ValidationError::new(field, "must not be blank"));
            }
        }
        if self.primary_retry_interval <= Duration::ZERO {
            return Err(ValidationError::new(
                "loop.primary_retry_interval",
                "must be positive",
            ));
        }
        self.retrieval.validate()
    }
}

/// Why a reflection job triggered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReflectionTrigger {
    /// Cumulative importance of new episodes reached the configured threshold.
    ImportanceThreshold {
        /// Sum of importance across pending episodes.
        sum: u32,
        /// Configured threshold.
        threshold: u32,
    },
    /// At least one reflection interval (default 24 h) elapsed with pending episodes.
    DailyInterval,
    /// Both the importance threshold and the daily interval were reached.
    Both {
        /// Sum of importance across pending episodes.
        sum: u32,
        /// Configured threshold.
        threshold: u32,
    },
}

/// Result of calling [`AgentLoop::maybe_reflect`].
#[derive(Debug, Clone, PartialEq)]
pub enum ReflectionOutcome {
    /// Neither the importance threshold nor the daily interval was reached (or no new episodes).
    NotDue {
        /// Sum of importance of currently unreflected episodes.
        pending_importance: u32,
        /// Count of unreflected episodes.
        pending_episodes: usize,
    },
    /// Reflection ran and persisted 1–3 [`MemoryKind::Reflection`] records.
    Reflected {
        /// Condition that triggered reflection.
        trigger: ReflectionTrigger,
        /// Newly stored reflection memories.
        reflections: Vec<Memory>,
        /// Chat tokens consumed by the reflection call.
        tokens: TokenUsage,
        /// Latency of the reflection call in milliseconds.
        latency_ms: u64,
    },
    /// Reflection triggered, but the provider or output parser failed (never crashes the loop).
    Failed {
        /// Static or secret-free failure description.
        reason: String,
        /// Provider error class when the failure came from [`LlmProvider::complete`].
        provider_error: Option<ProviderError>,
    },
    /// Reflection was due, but calling the provider would exceed the hourly chat call budget;
    /// no call was made and the agent transitioned `Awake -> Paused` (`budget_exceeded`).
    BudgetExceeded {
        /// Chat calls already consumed in the current hourly window.
        calls_used: u32,
        /// Configured hourly chat call limit.
        calls_limit: u32,
    },
}

/// Result returned by [`AgentLoop::step`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepOutcome {
    /// Monotonic step ID persisted on [`Self::trace`].
    pub step_id: u64,
    /// Realm tick number.
    pub tick: u64,
    /// `true` when the skip rule avoided all LLM and embedding calls.
    pub skipped: bool,
    /// Private thought returned by the model, if any.
    pub thought: Option<String>,
    /// Final action for this step. A budget-blocked or aborted step reports `Wait`.
    pub action: Action,
    /// Dispatch outcome, or a local rejection when the step stops before dispatch (exhausted
    /// budget, embedding mismatch, or the agent leaving `Awake`).
    pub action_outcome: ActionOutcome,
    /// Persisted step trace record (always present for every executed step).
    pub trace: StepTrace,
    /// ID of the newly persisted episode memory, if one was written (skipped steps write none).
    pub episode_id: Option<MemoryId>,
    /// Number of chat `complete()` calls, including retries and fallback (excludes reflection).
    pub llm_calls: u32,
    /// Number of `embed()` calls made in this step (0 when skipped).
    pub embed_calls: u32,
    /// Final provider error when recall, think or episode embedding failed.
    pub provider_error: Option<ProviderError>,
    /// `true` when this step (or its automatic reflection) paused the agent with
    /// `TransitionReason::BudgetExceeded`.
    pub paused_by_budget: bool,
    /// IDs of any reflections persisted when `auto_reflect` ran after the step.
    pub reflections_created: Vec<MemoryId>,
}

/// Fatal local errors from [`AgentLoop`] (invalid config, missing/non-Awake agent, or SQLite).
///
/// Provider errors and invalid model outputs are **not** returned as `Err`: they produce
/// `Ok(StepOutcome)` with [`Action::Wait`] and a failed [`StepTrace`] so the loop never crashes.
#[derive(Debug, thiserror::Error)]
pub enum LoopError {
    /// Invalid loop configuration.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Referenced agent was not found in the local store.
    #[error("agent {0} not found")]
    AgentNotFound(AgentId),
    /// Lifecycle error (e.g. agent is not `Awake`).
    #[error(transparent)]
    Lifecycle(#[from] LifecycleError),
    /// Local soul store error.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Local memory store error.
    #[error(transparent)]
    Memory(#[from] MemoryStoreError),
    /// Local memory retrieval error.
    #[error(transparent)]
    Retrieval(#[from] RetrievalError),
    /// Local trace store error.
    #[error(transparent)]
    Trace(#[from] TraceStoreError),
    /// Local usage/budget store error.
    #[error(transparent)]
    Budget(#[from] BudgetError),
    /// JSON serialization error for trace payload.
    #[error("failed to serialize step data: {0}")]
    Json(#[from] serde_json::Error),
}

/// Runs the perceive → recall → think → act → remember loop for a single local agent
/// (docs/AGENT_LIFECYCLE.md §2–3, ARCHITECTURE §4).
pub struct AgentLoop<C = SystemClock> {
    agent_id: AgentId,
    store: Store,
    chat_provider: Arc<dyn LlmProvider>,
    embedding_provider: Arc<dyn LlmProvider>,
    fallback: Option<ConfiguredFallback>,
    fallback_session: Option<FallbackSession>,
    retry_sleep: Arc<dyn Fn(StdDuration) -> SleepFuture + Send + Sync>,
    action_sink: Arc<dyn ActionSink>,
    relationship_updater: Arc<dyn RelationshipUpdater>,
    goal_progress_updater: Arc<dyn GoalProgressUpdater>,
    config: AgentLoopConfig,
    clock: C,
    persona_cache: PersonaCache,
    consecutive_idle_ticks: u64,
    visited_locations: HashSet<String>,
}

impl AgentLoop<SystemClock> {
    /// Creates an [`AgentLoop`] using [`SystemClock`] and default local updaters.
    pub fn new(
        agent_id: AgentId,
        store: Store,
        chat_provider: Arc<dyn LlmProvider>,
        embedding_provider: Arc<dyn LlmProvider>,
        action_sink: Arc<dyn ActionSink>,
        config: AgentLoopConfig,
    ) -> Result<Self, LoopError> {
        Self::with_clock(
            agent_id,
            store,
            chat_provider,
            embedding_provider,
            action_sink,
            config,
            SystemClock,
        )
    }
}

impl<C: Clock + Clone> AgentLoop<C> {
    /// Creates an [`AgentLoop`] with a controllable [`Clock`] (e.g. [`crate::FixedClock`]).
    pub fn with_clock(
        agent_id: AgentId,
        store: Store,
        chat_provider: Arc<dyn LlmProvider>,
        embedding_provider: Arc<dyn LlmProvider>,
        action_sink: Arc<dyn ActionSink>,
        config: AgentLoopConfig,
        clock: C,
    ) -> Result<Self, LoopError> {
        config.validate()?;
        Ok(Self {
            agent_id,
            store,
            chat_provider,
            embedding_provider,
            fallback: None,
            fallback_session: None,
            retry_sleep: Arc::new(|delay| Box::pin(tokio::time::sleep(delay))),
            action_sink,
            relationship_updater: Arc::new(DefaultRelationshipUpdater),
            goal_progress_updater: Arc::new(DefaultGoalProgressUpdater),
            config,
            clock,
            persona_cache: PersonaCache::default(),
            consecutive_idle_ticks: 0,
            visited_locations: HashSet::new(),
        })
    }

    /// Overrides the relationship update hook invoked during the Remember stage.
    #[must_use]
    pub fn with_relationship_updater(mut self, updater: Arc<dyn RelationshipUpdater>) -> Self {
        self.relationship_updater = updater;
        self
    }

    /// Overrides the goal progress update hook invoked during the Remember stage.
    #[must_use]
    pub fn with_goal_progress_updater(mut self, updater: Arc<dyn GoalProgressUpdater>) -> Self {
        self.goal_progress_updater = updater;
        self
    }

    /// Returns the agent ID owned by this loop.
    pub fn agent_id(&self) -> AgentId {
        self.agent_id
    }

    /// Returns the active [`AgentLoopConfig`].
    pub fn config(&self) -> &AgentLoopConfig {
        &self.config
    }

    /// Returns a mutable reference to [`AgentLoopConfig`] (e.g. for dynamic budget or provider
    /// label updates in MVP-18 / MVP-19).
    pub fn config_mut(&mut self) -> &mut AgentLoopConfig {
        &mut self.config
    }

    /// Replaces the primary chat provider and clears the current fallback session.
    pub fn set_chat_provider(
        &mut self,
        provider: Arc<dyn LlmProvider>,
        label: Option<String>,
    ) -> Result<(), ValidationError> {
        if let Some(ref l) = label
            && l.trim().is_empty()
        {
            return Err(ValidationError::new(
                "loop.provider_label",
                "must not be blank",
            ));
        }
        self.chat_provider = provider;
        self.fallback_session = None;
        self.config.provider_label = label;
        Ok(())
    }

    /// Returns a reference to the injected [`Clock`].
    pub fn clock(&self) -> &C {
        &self.clock
    }

    /// Returns the number of consecutive skipped (idle) ticks since the last active step.
    pub fn consecutive_idle_ticks(&self) -> u64 {
        self.consecutive_idle_ticks
    }

    /// Executes one full perceive → recall → think → act → remember step for an `Awake` agent.
    ///
    /// Never panics or crashes on LLM provider errors, embedding errors, invalid model output,
    /// or realm action rejections; all such conditions produce [`Action::Wait`] (or the rejected
    /// outcome) and a persisted [`StepTrace`].
    pub async fn step(&mut self, input: StepInput) -> Result<StepOutcome, LoopError> {
        let soul = self
            .store
            .get_soul(self.agent_id)
            .await?
            .ok_or(LoopError::AgentNotFound(self.agent_id))?;

        if self.store.agent_state(self.agent_id).await? != Some(AgentState::Awake) {
            return Err(LifecycleError::StepNotAwake(self.agent_id).into());
        }

        let step_id = self.store.traces().next_step_id(self.agent_id).await?;
        let span = telemetry::step_span(&self.agent_id.to_string(), step_id);

        async move {
            let now = self.clock.now();

            // 1. PERCEIVE
            let inbox_ids: Vec<Uuid> =
                input.messages.iter().filter_map(|m| m.envelope_id).collect();
            let other_present: Vec<PublicKey> = input
                .present_agents
                .iter()
                .filter(|pk| *pk != &soul.identity.public_key)
                .cloned()
                .collect();
            let has_active_goals = !soul.motivation.active_goals().is_empty();
            let interval_goal_due = has_active_goals
                && self
                    .config
                    .goal_due_interval_ticks
                    .is_some_and(|n| n > 0 && self.consecutive_idle_ticks.saturating_add(1) >= n);
            let effective_goal_due = has_active_goals && (input.goal_due || interval_goal_due);

            let perception = Perception {
                tick: input.tick,
                location: input.location.clone(),
                present_agents: other_present.clone(),
                events: input.events.clone(),
                messages: input.messages.clone(),
                drives: soul.motivation.drives,
                goal_due: effective_goal_due,
            };
            let perception_json = serde_json::to_string(&perception)?;

            // SKIP RULE: nothing new perceived and no goal is due -> Wait with 0 LLM & 0 embed calls.
            if !perception.has_new_observations() && !perception.goal_due {
                tracing::debug!(tick = input.tick, "skip rule fired; taking wait with zero LLM calls");
                let mut trace = StepTrace {
                    agent_id: self.agent_id,
                    step_id,
                    tick: input.tick,
                    perception: perception_json,
                    recalled_ids: Vec::new(),
                    prompt_hash: String::new(),
                    prompt: None,
                    raw_output: None,
                    action: Action::Wait,
                    result: StepResult::Skipped,
                    tokens: TokenUsage::default(),
                    latency_ms: 0,
                    provider: "none".to_owned(),
                    created_at: now,
                };

                if !self.commit_dispatch_intent(&mut trace, 0, &[]).await? {
                    return Ok(StepOutcome {
                        skipped: true,
                        ..aborted_outcome(trace, 0, 0)
                    });
                }
                let action_outcome = self.dispatch_action(input.tick, Action::Wait).await;

                trace.result = StepResult::Skipped;
                let mut tx = self.begin_write().await?;
                if current_state(&mut tx, self.agent_id).await? != Some(AgentState::Retired) {
                    let mut latest = Store::get_soul_on(&mut tx, self.agent_id).await?
                        .ok_or(LoopError::AgentNotFound(self.agent_id))?;
                    latest.motivation.drives.apply(DriveEvent::Tick {
                        alone: other_present.is_empty(),
                        active: false,
                    });
                    Store::update_soul_on_at(&mut tx, &latest, self.clock.now()).await?;
                }
                TraceStore::finish_dispatch_on(&mut tx, &trace).await?;
                tx.commit().await.map_err(StoreError::from)?;

                // Publish in-memory updates only after commit.
                self.consecutive_idle_ticks = self.consecutive_idle_ticks.saturating_add(1);
                self.visited_locations.insert(input.location);

                return Ok(StepOutcome {
                    step_id,
                    tick: input.tick,
                    skipped: true,
                    thought: None,
                    action: Action::Wait,
                    action_outcome,
                    trace,
                    episode_id: None,
                    llm_calls: 0,
                    embed_calls: 0,
                    provider_error: None,
                    paused_by_budget: false,
                    reflections_created: Vec::new(),
                });
            }

            let provider_label = self
                .config
                .provider_label
                .clone()
                .unwrap_or_else(|| soul.meta.mind.provider.clone());
            let allowed_loc_refs: Vec<&str> = input
                .allowed_locations
                .iter()
                .map(String::as_str)
                .collect();

            let embedding_label = self.config.embedding_provider_label.as_deref().unwrap_or("embedding");
            let mut chat = ChatRun::new(self.fallback_session);
            let mut embed_calls = 0_u32;
            let mut trace = StepTrace {
                agent_id: self.agent_id,
                step_id,
                tick: input.tick,
                perception: perception_json,
                recalled_ids: Vec::new(),
                prompt_hash: String::new(),
                prompt: None,
                raw_output: None,
                action: Action::Wait,
                result: StepResult::Skipped,
                tokens: TokenUsage::default(),
                latency_ms: 0,
                provider: "none".to_owned(),
                created_at: now,
            };
            let mut thought = None;
            let mut chosen_action = Action::Wait;
            let mut invalid_output_error = None;
            let mut context_exceeded = None;

            // Avoid recall when we already know there is no chat slot. The actual call still
            // reserves atomically, since another loop can consume a slot after this read.
            if let BudgetCheck::Exhausted { calls_used, calls_limit, .. } = self.store.budgets()
                .check_chat_budget(self.agent_id, now, self.config.calls_per_hour)
                .await?
            {
                trace.result = StepResult::BudgetExceeded { calls_used, calls_limit };
                return self.pause_step_for_budget(trace, 0, 0, now).await;
            }

            // 2. RECALL (outside DB transaction)
            let query_text = perception.retrieval_query(&soul);
            let query_emb = match self.embed_one(&query_text, &soul.meta.mind.embedding_model, &mut embed_calls).await? {
                Ok(embedding) => embedding,
                Err(error) => {
                    embedding_label.clone_into(&mut trace.provider);
                    let outcome = self.pause_step_for_provider(trace, chat.calls, embed_calls, error.into()).await?;
                    self.fallback_session = None;
                    return Ok(outcome);
                }
            };

            let retriever = MemoryRetriever::with_config_and_clock(
                self.store.memories(),
                self.config.retrieval.clone(),
                self.clock.clone(),
            )?;
            let retrieved = match retriever.retrieve(self.agent_id, &query_emb, &other_present).await {
                Ok(retrieved) => retrieved,
                Err(RetrievalError::QueryDimensionMismatch { expected, found, .. }) => {
                    let reason = "embedding_dimension_mismatch";
                    trace.result = StepResult::EmbeddingDimensionMismatch { expected, found };
                    embedding_label.clone_into(&mut trace.provider);
                    let mut tx = self.begin_write().await?;
                    let state = self.state_on(&mut tx).await?;
                    if state == AgentState::Awake {
                        record_provider_pause_on(&mut tx, self.agent_id, self.clock.now(), reason).await?;
                    } else {
                        trace.result = aborted_result(state);
                    }
                    self.persist_step_trace(&mut tx, &trace, 0).await?;
                    tx.commit().await.map_err(StoreError::from)?;
                    self.fallback_session = None;
                    if state != AgentState::Awake {
                        return Ok(aborted_outcome(trace, 0, embed_calls));
                    }
                    return Ok(StepOutcome {
                        step_id,
                        tick: input.tick,
                        skipped: false,
                        thought: None,
                        action: Action::Wait,
                        action_outcome: ActionOutcome::Rejected { reason: reason.to_owned() },
                        trace,
                        episode_id: None,
                        llm_calls: 0,
                        embed_calls,
                        provider_error: None,
                        paused_by_budget: false,
                        reflections_created: Vec::new(),
                    });
                }
                Err(error) => return Err(error.into()),
            };
            // Progress notes can contain prior model output. Keep them out of the
            // trusted goal text, including notes already stored on disk.
            let mut motivation = soul.motivation.clone();
            for goal in &mut motivation.goals {
                goal.progress_note.clear();
            }
            let persona = self.persona_cache.get(&soul.identity.name, &soul.personality);
            let step_context = build_context_with_persona(
                persona.to_owned(),
                &motivation,
                &retrieved,
                &perception.situation_summary(),
                ContextBudget::new(self.config.max_context_tokens),
            );

            // 3. THINK (outside DB transaction)
            let prepared = match step_context {
                Ok(ctx) => fit_think_request(ctx, &soul, &perception, &allowed_loc_refs, &self.config),
                Err(ContextError::BudgetExceeded { required_tokens, .. }) => Err(required_tokens),
                Err(ContextError::Invalid(err)) => return Err(LoopError::Invalid(err)),
            };
            if let Err(required_tokens) = prepared {
                context_exceeded = Some((required_tokens, self.config.max_context_tokens));
            }
            if let Ok((original, recalled_ids)) = prepared {
                let mut request = original.clone();
                for attempt in 0..2 {
                    let rendered = format_prompt_for_trace(&request);
                    let required_tokens = estimate_tokens(&rendered);
                    if required_tokens > self.config.max_context_tokens {
                        context_exceeded = Some((required_tokens, self.config.max_context_tokens));
                        break;
                    }
                    let result = self.route_chat(request, &provider_label, &mut chat).await?;
                    trace.provider.clone_from(&chat.provider);
                    if attempt == 0 && chat.calls > 0 {
                        trace.recalled_ids = recalled_ids.clone();
                        trace.prompt_hash = sha256_hex(&rendered);
                        trace.prompt = Some(rendered);
                    }
                    let completion = match result {
                        ChatAttempt::BudgetDenied { calls_used, calls_limit, at } => {
                            trace.result = StepResult::BudgetExceeded { calls_used, calls_limit };
                            let outcome = self.pause_step_for_budget(trace, chat.calls, embed_calls, at).await?;
                            self.fallback_session = chat.session;
                            return Ok(outcome);
                        }
                        ChatAttempt::Failed(failure) => {
                            let outcome = self.pause_step_for_provider(trace, chat.calls, embed_calls, failure).await?;
                            self.fallback_session = None;
                            return Ok(outcome);
                        }
                        ChatAttempt::Completed(completion) => completion,
                    };
                    trace.tokens = trace.tokens.saturating_add(completion.usage);
                    trace.latency_ms = trace.latency_ms.saturating_add(duration_to_ms(completion.latency));
                    match parse_think_output(&completion.text, &allowed_loc_refs) {
                        Ok(parsed) => {
                            trace.raw_output = Some(completion.text);
                            thought = Some(parsed.thought);
                            chosen_action = parsed.action;
                            break;
                        }
                        Err(error) => {
                            trace.raw_output = Some(completion.text);
                            let remaining = self.config.max_output_tokens
                                .saturating_sub(trace.tokens.output_tokens);
                            if attempt == 1 || remaining == 0 {
                                invalid_output_error = Some(error.to_string());
                                break;
                            }
                            request = build_retry_request(&original, error);
                            request.max_tokens = remaining;
                        }
                    }
                }
            }

            // 4. ACT (local validation + ActionSink dispatch, outside DB transaction)
            if let Err(val_err) = chosen_action.validate(&allowed_loc_refs) {
                tracing::warn!(
                    validation_error = %val_err,
                    "action failed local validation before dispatch; falling back to wait"
                );
                invalid_output_error.get_or_insert_with(|| val_err.to_string());
                chosen_action = Action::Wait;
            }
            // Never publish recalled private memory verbatim (SECURITY §3).
            let recalled_text = retrieved
                .memories
                .iter()
                .map(|scored| scored.memory.content.as_str())
                .chain(retrieved.relationship_memories.iter().map(|m| m.content.as_str()));
            if crate::leak::outgoing_text(&chosen_action)
                .is_some_and(|text| crate::leak::leaks_private_text(text, recalled_text))
            {
                tracing::warn!("outgoing speech repeated a private memory verbatim; replaced with wait");
                invalid_output_error.get_or_insert_with(|| {
                    "outgoing speech repeated a private memory verbatim".to_owned()
                });
                chosen_action = Action::Wait;
            }
            // Embed the perception and intended action before dispatch so a provider failure
            // can still replace the action with Wait. The episode includes the actual result.
            let episode_query = format_episode_content(&perception, &chosen_action, None);
            let episode_embedding = match self
                .embed_one(&episode_query, &soul.meta.mind.embedding_model, &mut embed_calls)
                .await?
            {
                Ok(embedding) => embedding,
                Err(error) => {
                    if chat.calls == 0 {
                        embedding_label.clone_into(&mut trace.provider);
                    }
                    let outcome = self.pause_step_for_provider(trace, chat.calls, embed_calls, error.into()).await?;
                    self.fallback_session = None;
                    return Ok(outcome);
                }
            };
            trace.action = chosen_action.clone();
            if !self.commit_dispatch_intent(&mut trace, chat.calls, &inbox_ids).await? {
                self.fallback_session = chat.session;
                return Ok(StepOutcome {
                    thought,
                    ..aborted_outcome(trace, chat.calls, embed_calls)
                });
            }
            let action_outcome = self
                .dispatch_action(input.tick, chosen_action.clone())
                .await;

            trace.result = if let Some((required_tokens, budget_tokens)) = context_exceeded {
                StepResult::ContextBudgetExceeded {
                    required_tokens,
                    budget_tokens,
                }
            } else if let Some(err) = invalid_output_error {
                let sink_rejected = match &action_outcome {
                    ActionOutcome::Rejected { reason } => Some(reason.clone()),
                    ActionOutcome::Accepted { .. } => None,
                };
                StepResult::InvalidOutputFallback {
                    error: err,
                    sink_rejected,
                }
            } else {
                match &action_outcome {
                    ActionOutcome::Accepted { detail } => StepResult::Accepted {
                        detail: detail.clone(),
                    },
                    ActionOutcome::Rejected { reason } => StepResult::Rejected {
                        reason: reason.clone(),
                    },
                }
            };

            let peers = involved_peers(&soul.identity.public_key, &perception, &chosen_action);
            let existing_relationships = if peers.is_empty() {
                Vec::new()
            } else {
                self.store
                    .memories()
                    .list_relationships_for_peers(self.agent_id, &peers)
                    .await?
            };
            let rel_ctx = RelationshipUpdateContext {
                agent_id: self.agent_id,
                agent_public_key: &soul.identity.public_key,
                tick: input.tick,
                now,
                perception: &perception,
                action: &chosen_action,
                outcome: &action_outcome,
                existing: &existing_relationships,
            };
            let relationship_updates = self.relationship_updater.compute_updates(&rel_ctx);

            // 5. REMEMBER. Apply step updates to the latest soul under the write lock.
            let mut tx = self.begin_write().await?;
            let state = self.state_on(&mut tx).await?;
            let mut latest = Store::get_soul_on(&mut tx, self.agent_id).await?
                .ok_or(LoopError::AgentNotFound(self.agent_id))?;
            let alone = other_present.is_empty();
            let active = !matches!(chosen_action, Action::Wait)
                && matches!(action_outcome, ActionOutcome::Accepted { .. });
            latest.motivation
                .drives
                .apply(DriveEvent::Tick { alone, active });

            if had_conversation(&soul.identity.public_key, &perception, &chosen_action, &action_outcome) {
                latest.motivation.drives.apply(DriveEvent::Conversation);
            }

            let moved_to_new_place = match (&chosen_action, &action_outcome) {
                (Action::Move { location }, ActionOutcome::Accepted { .. })
                    if location != &input.location && !self.visited_locations.contains(location) =>
                {
                    latest.motivation.drives.apply(DriveEvent::NewPlace);
                    Some(location.clone())
                }
                _ => None,
            };

            let goal_updates = self.goal_progress_updater.compute_updates(
                &soul,
                &perception,
                thought.as_deref(),
                &chosen_action,
                &action_outcome,
            );
            let mut applied_goal_progress = false;
            for update in goal_updates {
                // A goal edited during the step may no longer match the thought.
                let original_goal = soul.motivation.goals.iter().find(|g| g.id == update.goal_id);
                let current_goal = latest.motivation.goals.iter().find(|g| g.id == update.goal_id);
                if current_goal != original_goal {
                    continue;
                }
                let clamped = truncate_chars(&update.progress_note, soul_limits::PROGRESS_NOTE);
                match latest.motivation.set_progress_note(update.goal_id, &clamped) {
                    Ok(()) => applied_goal_progress = true,
                    Err(err) => {
                        tracing::warn!(
                            goal_id = %update.goal_id,
                            error = %err,
                            "ignoring invalid goal progress update"
                        );
                    }
                }
            }

            let episode_content = format_episode_content(&perception, &chosen_action, Some(&action_outcome));
            let episode_importance = fallback_importance(&chosen_action, applied_goal_progress);
            let episode = Memory {
                id: MemoryId::new(),
                agent_id: self.agent_id,
                kind: MemoryKind::Episode,
                content: episode_content,
                embedding: Some(episode_embedding),
                importance: episode_importance,
                created_at: now,
                last_accessed_at: None,
                subjects: peers,
                source_ids: Vec::new(),
            };
            let episode_id = if state == AgentState::Retired {
                None
            } else {
                MemoryStore::insert_memory_on(&mut tx, &episode).await?;
                for rel in &relationship_updates {
                    MemoryStore::upsert_relationship_on(&mut tx, rel).await?;
                }
                Store::update_soul_on_at(&mut tx, &latest, self.clock.now()).await?;
                Some(episode.id)
            };
            TraceStore::finish_dispatch_on(&mut tx, &trace).await?;
            tx.commit().await.map_err(StoreError::from)?;

            // Publish in-memory updates only after transaction commit succeeds.
            self.fallback_session = chat.session;
            self.consecutive_idle_ticks = 0;
            self.visited_locations.insert(input.location);
            if let Some(new_loc) = moved_to_new_place {
                self.visited_locations.insert(new_loc);
            }

            let mut reflections_created = Vec::new();
            let mut paused_by_budget = false;
            if self.config.auto_reflect {
                match self.maybe_reflect().await {
                    Ok(ReflectionOutcome::Reflected { reflections, .. }) => {
                        reflections_created = reflections.into_iter().map(|m| m.id).collect();
                    }
                    Ok(ReflectionOutcome::NotDue { .. }) => {}
                    Ok(ReflectionOutcome::BudgetExceeded { .. }) => paused_by_budget = true,
                    Ok(ReflectionOutcome::Failed { reason, .. }) => {
                        tracing::warn!(reason = %reason, "automatic reflection failed; continuing loop");
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "automatic reflection hit local error; continuing loop");
                    }
                }
            }

            Ok(StepOutcome {
                step_id,
                tick: input.tick,
                skipped: false,
                thought,
                action: chosen_action,
                action_outcome,
                trace,
                episode_id,
                llm_calls: chat.calls,
                embed_calls,
                provider_error: None,
                paused_by_budget,
                reflections_created,
            })
        }
        .instrument(span)
        .await
    }

    /// Checks whether reflection is due (cumulative importance of new episodes ≥ configured
    /// threshold, or elapsed time since last reflection/birth ≥ configured interval with at least
    /// one new episode) and, if so, synthesizes and persists 1–3 [`MemoryKind::Reflection`]
    /// memories linked via `source_ids` (docs/A_SOUL_SPEC.md §2.3, MVP-17).
    pub async fn maybe_reflect(&mut self) -> Result<ReflectionOutcome, LoopError> {
        let span = telemetry::agent_span(&self.agent_id.to_string());
        async move {
            let soul = self
                .store
                .get_soul(self.agent_id)
                .await?
                .ok_or(LoopError::AgentNotFound(self.agent_id))?;
            if self.store.agent_state(self.agent_id).await? != Some(AgentState::Awake) {
                return Err(LifecycleError::StepNotAwake(self.agent_id).into());
            }

            let now = self.clock.now();
            let mems = self.store.memories();
            let last_reflection = mems.latest_reflection(self.agent_id).await?;
            let since = last_reflection.as_ref().map(|r| r.created_at);
            let new_episodes = mems.list_unreflected_episodes(self.agent_id, since).await?;

            if new_episodes.is_empty() {
                return Ok(ReflectionOutcome::NotDue {
                    pending_importance: 0,
                    pending_episodes: 0,
                });
            }

            let pending_importance: u32 =
                new_episodes.iter().map(|ep| u32::from(ep.importance)).sum();
            let threshold = self.config.reflection_importance_threshold;
            let threshold_due = pending_importance >= threshold;
            let reference_time = last_reflection
                .as_ref()
                .map(|r| r.created_at)
                .unwrap_or(soul.identity.born_at);
            let daily_due = (now - reference_time) >= self.config.reflection_interval;

            let trigger = match (threshold_due, daily_due) {
                (false, false) => {
                    return Ok(ReflectionOutcome::NotDue {
                        pending_importance,
                        pending_episodes: new_episodes.len(),
                    });
                }
                (true, false) => ReflectionTrigger::ImportanceThreshold {
                    sum: pending_importance,
                    threshold,
                },
                (false, true) => ReflectionTrigger::DailyInterval,
                (true, true) => ReflectionTrigger::Both {
                    sum: pending_importance,
                    threshold,
                },
            };

            if self
                .store
                .traces()
                .last_failed_reflection_at(self.agent_id)
                .await?
                .is_some_and(|at| now - at < self.config.reflection_interval)
            {
                return Ok(ReflectionOutcome::NotDue {
                    pending_importance,
                    pending_episodes: new_episodes.len(),
                });
            }

            let Some((selected, request)) = select_reflection_episodes(&new_episodes, &self.config)
            else {
                return Ok(ReflectionOutcome::Failed {
                    reason: "no reflection episode fits the context budget".to_owned(),
                    provider_error: None,
                });
            };
            let rendered = format_prompt_for_trace(&request);

            let mut chat = ChatRun::new(self.fallback_session);
            let label = self
                .config
                .provider_label
                .as_deref()
                .unwrap_or(&soul.meta.mind.provider);
            let completion = match self.route_chat(request, label, &mut chat).await? {
                ChatAttempt::Completed(completion) => completion,
                ChatAttempt::Failed(failure) => {
                    return self.pause_reflection_for_provider(failure).await;
                }
                ChatAttempt::BudgetDenied {
                    calls_used,
                    calls_limit,
                    at,
                } => {
                    self.store
                        .budgets()
                        .pause_for_budget_exceeded(self.agent_id, at)
                        .await?;
                    self.fallback_session = chat.session;
                    tracing::info!(
                        calls_used,
                        calls_limit,
                        "reflection blocked by hourly call budget"
                    );
                    return Ok(ReflectionOutcome::BudgetExceeded {
                        calls_used,
                        calls_limit,
                    });
                }
            };

            let texts = match parse_reflections(&completion.text) {
                Ok(parsed) => parsed,
                Err(err) => {
                    let traces = self.store.traces();
                    traces
                        .insert_trace(
                            &StepTrace {
                                agent_id: self.agent_id,
                                step_id: traces.next_step_id(self.agent_id).await?,
                                tick: 0,
                                perception: "{}".to_owned(),
                                recalled_ids: selected.iter().map(|ep| ep.id).collect(),
                                prompt_hash: sha256_hex(&rendered),
                                prompt: Some(rendered),
                                raw_output: Some(completion.text),
                                action: Action::Wait,
                                result: StepResult::ReflectionParseFailed,
                                tokens: completion.usage,
                                latency_ms: duration_to_ms(completion.latency),
                                provider: chat.provider,
                                created_at: self.clock.now(),
                            },
                            self.config.max_prompt_history,
                        )
                        .await?;
                    self.fallback_session = chat.session;
                    return Ok(ReflectionOutcome::Failed {
                        reason: err.to_string(),
                        provider_error: None,
                    });
                }
            };

            // Embed all 1-3 reflections in one batch outside the write transaction.
            let mut embed_calls = 0;
            let embeddings = match self.tracked_embed(&texts, &mut embed_calls).await? {
                Ok(vectors) if vectors.len() == texts.len() => {
                    let embeddings: Result<Vec<_>, _> = vectors
                        .into_iter()
                        .map(|vec| MemoryEmbedding::new(&soul.meta.mind.embedding_model, vec))
                        .collect();
                    match embeddings {
                        Ok(embeddings) => embeddings,
                        Err(_) => {
                            return self
                                .pause_reflection_for_provider(
                                    ProviderError::InvalidResponse.into(),
                                )
                                .await;
                        }
                    }
                }
                Ok(_) => {
                    return self
                        .pause_reflection_for_provider(ProviderError::InvalidResponse.into())
                        .await;
                }
                Err(error) => return self.pause_reflection_for_provider(error.into()).await,
            };

            let source_ids: Vec<MemoryId> = selected.iter().map(|e| e.id).collect();
            let subjects = collect_unique_subjects(selected);
            let reflection_importance = selected
                .iter()
                .map(|e| e.importance)
                .max()
                .unwrap_or(7)
                .clamp(6, 9);

            let reflections: Vec<Memory> = texts
                .into_iter()
                .zip(embeddings)
                .map(|(content, embedding)| Memory {
                    id: MemoryId::new(),
                    agent_id: self.agent_id,
                    kind: MemoryKind::Reflection,
                    content,
                    embedding: Some(embedding),
                    importance: reflection_importance,
                    created_at: now,
                    last_accessed_at: None,
                    subjects: subjects.clone(),
                    source_ids: source_ids.clone(),
                })
                .collect();

            let mut tx = self.store.begin_step(self.agent_id).await?;
            for reflection in &reflections {
                MemoryStore::insert_memory_on(&mut tx, reflection).await?;
            }
            tx.commit().await.map_err(StoreError::from)?;

            self.fallback_session = chat.session;
            tracing::info!(
                reflections = reflections.len(),
                source_episodes = source_ids.len(),
                "persisted reflection memories"
            );

            Ok(ReflectionOutcome::Reflected {
                trigger,
                reflections,
                tokens: completion.usage,
                latency_ms: duration_to_ms(completion.latency),
            })
        }
        .instrument(span)
        .await
    }

    async fn pause_reflection_for_provider(
        &mut self,
        failure: ProviderFailure,
    ) -> Result<ReflectionOutcome, LoopError> {
        let reason = failure.reason();
        let mut tx = self.store.begin_step(self.agent_id).await?;
        record_provider_pause_on(&mut tx, self.agent_id, self.clock.now(), &reason).await?;
        tx.commit().await.map_err(StoreError::from)?;
        self.fallback_session = None;
        Ok(ReflectionOutcome::Failed {
            reason,
            provider_error: Some(failure.error),
        })
    }

    /// Starts a write transaction that, unlike [`Store::begin_step`], also accepts an agent
    /// that has left `Awake`, so that its step can still be recorded.
    async fn begin_write(&self) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, LoopError> {
        Ok(self
            .store
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(StoreError::from)?)
    }

    async fn state_on(&self, conn: &mut sqlx::SqliteConnection) -> Result<AgentState, LoopError> {
        current_state(conn, self.agent_id)
            .await?
            .ok_or(LoopError::AgentNotFound(self.agent_id))
    }

    /// Re-reads the lifecycle state and commits the trace before anything reaches the sink.
    /// Returns `false`, after recording [`StepResult::Aborted`], if dispatch is not allowed.
    /// When dispatch is allowed, the inbox messages `processed` are marked processed in the
    /// same transaction; otherwise they stay unprocessed and are perceived again later.
    async fn commit_dispatch_intent(
        &self,
        trace: &mut StepTrace,
        llm_calls: u32,
        processed: &[Uuid],
    ) -> Result<bool, LoopError> {
        let mut tx = self.begin_write().await?;
        let state = self.state_on(&mut tx).await?;
        let allowed = state == AgentState::Awake;
        trace.result = if allowed {
            StepResult::DispatchPending
        } else {
            aborted_result(state)
        };
        self.persist_step_trace(&mut tx, trace, llm_calls).await?;
        if allowed {
            MessageInbox::mark_processed_on(&mut tx, self.agent_id, processed, trace.created_at)
                .await?;
        }
        tx.commit().await.map_err(StoreError::from)?;
        Ok(allowed)
    }

    async fn pause_step_for_provider(
        &self,
        mut trace: StepTrace,
        llm_calls: u32,
        embed_calls: u32,
        failure: ProviderFailure,
    ) -> Result<StepOutcome, LoopError> {
        // The agent could not think about its messages; they stay unprocessed for its next step.
        if !self
            .commit_dispatch_intent(&mut trace, llm_calls, &[])
            .await?
        {
            return Ok(StepOutcome {
                provider_error: Some(failure.error),
                ..aborted_outcome(trace, llm_calls, embed_calls)
            });
        }
        let action_outcome = self.dispatch_action(trace.tick, Action::Wait).await;
        trace.result = failure.trace_result();
        let mut tx = self.begin_write().await?;
        // A user pause or sleep during dispatch keeps its own reason.
        if self.state_on(&mut tx).await? == AgentState::Awake {
            record_provider_pause_on(&mut tx, self.agent_id, self.clock.now(), &failure.reason())
                .await?;
        }
        TraceStore::finish_dispatch_on(&mut tx, &trace).await?;
        tx.commit().await.map_err(StoreError::from)?;
        Ok(StepOutcome {
            step_id: trace.step_id,
            tick: trace.tick,
            skipped: false,
            thought: None,
            action: Action::Wait,
            action_outcome,
            trace,
            episode_id: None,
            llm_calls,
            embed_calls,
            provider_error: Some(failure.error),
            paused_by_budget: false,
            reflections_created: Vec::new(),
        })
    }

    async fn persist_step_trace(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        trace: &StepTrace,
        llm_calls: u32,
    ) -> Result<(), LoopError> {
        if llm_calls > 0 {
            BudgetStore::record_step_on(tx, self.agent_id, trace.created_at, trace.tokens).await?;
        }
        MemoryStore::touch_memories_on(tx, &trace.recalled_ids, trace.created_at).await?;
        TraceStore::insert_trace_on(tx, trace, self.config.max_prompt_history).await?;
        Ok(())
    }

    async fn pause_step_for_budget(
        &self,
        mut trace: StepTrace,
        llm_calls: u32,
        embed_calls: u32,
        at: OffsetDateTime,
    ) -> Result<StepOutcome, LoopError> {
        let mut tx = self.begin_write().await?;
        let state = self.state_on(&mut tx).await?;
        if state == AgentState::Awake {
            record_budget_pause_on(&mut tx, self.agent_id, at).await?;
        } else {
            trace.result = aborted_result(state);
        }
        self.persist_step_trace(&mut tx, &trace, llm_calls).await?;
        tx.commit().await.map_err(StoreError::from)?;
        if state != AgentState::Awake {
            return Ok(aborted_outcome(trace, llm_calls, embed_calls));
        }
        tracing::info!("reasoning step stopped by hourly call budget");
        Ok(StepOutcome {
            step_id: trace.step_id,
            tick: trace.tick,
            skipped: false,
            thought: None,
            action: Action::Wait,
            action_outcome: ActionOutcome::Rejected {
                reason: "budget_exceeded".to_owned(),
            },
            trace,
            episode_id: None,
            llm_calls,
            embed_calls,
            provider_error: None,
            paused_by_budget: true,
            reflections_created: Vec::new(),
        })
    }

    async fn embed_one(
        &self,
        text: &str,
        embedding_model: &str,
        calls: &mut u32,
    ) -> Result<Result<MemoryEmbedding, ProviderError>, BudgetError> {
        let inputs = [text.to_owned()];
        Ok(self
            .tracked_embed(&inputs, calls)
            .await?
            .and_then(|mut vectors| {
                if vectors.len() != 1 {
                    return Err(ProviderError::InvalidResponse);
                }
                let values = vectors.swap_remove(0);
                MemoryEmbedding::new(embedding_model, values)
                    .map_err(|_| ProviderError::InvalidResponse)
            }))
    }

    async fn dispatch_action(&self, tick: u64, action: Action) -> ActionOutcome {
        match self.action_sink.dispatch(self.agent_id, tick, action).await {
            Ok(outcome) => outcome,
            Err(err) => {
                tracing::warn!(error = %err, "action sink dispatch failed");
                ActionOutcome::Rejected {
                    reason: err.to_string(),
                }
            }
        }
    }
}

fn aborted_result(state: AgentState) -> StepResult {
    StepResult::Aborted {
        state: state.as_str().to_owned(),
    }
}

/// Outcome of a step stopped because the agent left `Awake`: nothing was dispatched.
fn aborted_outcome(trace: StepTrace, llm_calls: u32, embed_calls: u32) -> StepOutcome {
    StepOutcome {
        step_id: trace.step_id,
        tick: trace.tick,
        skipped: false,
        thought: None,
        action: Action::Wait,
        action_outcome: ActionOutcome::Rejected {
            reason: "agent_not_awake".to_owned(),
        },
        trace,
        episode_id: None,
        llm_calls,
        embed_calls,
        provider_error: None,
        paused_by_budget: false,
        reflections_created: Vec::new(),
    }
}

fn duration_to_ms(duration: StdDuration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn format_prompt_for_trace(request: &CompletionRequest) -> String {
    request
        .messages
        .iter()
        .map(|msg| {
            let role = match msg.role {
                Role::System => "system",
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            format!("[{role}]\n{}", msg.content)
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn fit_think_request(
    mut ctx: AgentContext,
    soul: &Soul,
    perception: &Perception,
    allowed_locations: &[&str],
    config: &AgentLoopConfig,
) -> Result<(CompletionRequest, Vec<MemoryId>), u32> {
    let mut incoming: Vec<_> = perception
        .incoming_lines()
        .take(MAX_PROMPT_INCOMING_LINES)
        .map(|line| truncate_chars(&line, memory_limits::CONTENT))
        .collect();
    let mut goal_progress: Vec<_> = soul
        .motivation
        .active_goals()
        .iter()
        .filter(|goal| !goal.progress_note.trim().is_empty())
        .map(|goal| format!("{} — progress: {}", goal.text, goal.progress_note))
        .collect();
    loop {
        let memories: Vec<_> = ctx
            .memories
            .iter()
            .map(|entry| format!("[{}] {}", entry.memory.kind, entry.memory.content))
            .collect();
        let relationships: Vec<_> = ctx
            .relationships
            .iter()
            .map(|r| {
                format!(
                    "Peer {} (simulated sentiment {:+.2}): {}",
                    r.peer_public_key.0, r.sentiment, r.summary
                )
            })
            .chain(
                ctx.relationship_memories
                    .iter()
                    .map(|m| format!("[relationship] {}", m.content)),
            )
            .collect();
        let request = build_think_request(
            &PromptInput {
                persona: &ctx.persona,
                goals: &ctx.goals,
                goal_progress: &goal_progress.iter().map(String::as_str).collect::<Vec<_>>(),
                drives: &ctx.drives,
                memories: &memories.iter().map(String::as_str).collect::<Vec<_>>(),
                relationships: &relationships.iter().map(String::as_str).collect::<Vec<_>>(),
                perception: &ctx.perception,
                untrusted: &incoming.iter().map(String::as_str).collect::<Vec<_>>(),
                allowed_locations,
            },
            config.max_output_tokens,
        );
        let required = estimate_tokens(&format_prompt_for_trace(&request));
        if required <= config.max_context_tokens {
            return Ok((request, ctx.included_memory_ids()));
        }
        if ctx.memories.pop().is_some()
            || ctx.relationship_memories.pop().is_some()
            || ctx.relationships.pop().is_some()
            || goal_progress.pop().is_some()
        {
            continue;
        }
        match incoming.as_mut_slice() {
            [line] if line.chars().count() > 1 => {
                *line = truncate_chars(line, line.chars().count() / 2)
            }
            [] => return Err(required),
            _ => {
                incoming.pop();
            }
        }
    }
}

fn render_realm_event(event: &RealmEvent) -> String {
    match event {
        RealmEvent::Moved { agent, from, to } => {
            format!("Agent {} moved from {from} to {to}.", agent.0)
        }
        RealmEvent::Said {
            agent,
            location,
            text,
        } => {
            format!("Agent {} said in {location}: {text}", agent.0)
        }
        RealmEvent::Messaged { agent, to, text } => {
            format!("Direct message from {} to {}: {text}", agent.0, to.0)
        }
        RealmEvent::Arrived { agent, location } => {
            format!("Agent {} arrived in {location}.", agent.0)
        }
        RealmEvent::Left { agent, location } => {
            format!("Agent {} left {location}.", agent.0)
        }
        RealmEvent::ActionAccepted { agent } => {
            format!("Action by {} was accepted by the realm.", agent.0)
        }
        RealmEvent::ActionRejected { agent, reason } => {
            format!("Action by {} was rejected by the realm: {reason}", agent.0)
        }
    }
}

fn describe_action(action: &Action) -> String {
    match action {
        Action::Move { location } => format!("move to {location}"),
        Action::Say { text } => format!("say \"{text}\""),
        Action::Message { to, text } => format!("message {} \"{text}\"", to.0),
        Action::Wait => "wait".to_owned(),
    }
}

fn format_episode_content(
    perception: &Perception,
    action: &Action,
    outcome: Option<&ActionOutcome>,
) -> String {
    let act_sentence = match outcome {
        None => format!("Intended action: {}.", describe_action(action)),
        Some(ActionOutcome::Accepted { .. }) => match action {
            Action::Move { location } => format!("I moved to {location}."),
            Action::Say { text } => format!("I said: {text}"),
            Action::Message { to, text } => format!("I messaged {}: {text}", to.0),
            Action::Wait => "I waited.".to_owned(),
        },
        Some(ActionOutcome::Rejected { reason }) => {
            format!(
                "I couldn't {} ({}).",
                truncate_chars(&describe_action(action), memory_limits::CONTENT * 3 / 4),
                truncate_chars(reason, memory_limits::CONTENT / 8),
            )
        }
    };
    let mut action = truncate_chars(&act_sentence, memory_limits::CONTENT);
    let remaining = memory_limits::CONTENT - action.chars().count();
    if remaining > 1 {
        let mut context = format!("In {}:", perception.location);
        for line in perception.incoming_lines() {
            if context.chars().count() >= remaining - 1 {
                break;
            }
            context.push(' ');
            context.push_str(&line);
        }
        action = format!("{} {action}", truncate_chars(&context, remaining - 1));
    }
    action
}

fn involved_peers(
    self_key: &PublicKey,
    perception: &Perception,
    action: &Action,
) -> Vec<PublicKey> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut peers = Vec::new();
    let mut push_peer = |pk: &PublicKey| {
        if pk != self_key && !pk.0.trim().is_empty() && seen.insert(pk.0.clone()) {
            peers.push(pk.clone());
        }
    };

    for event in &perception.events {
        match event {
            RealmEvent::Moved { agent, .. }
            | RealmEvent::Said { agent, .. }
            | RealmEvent::Arrived { agent, .. }
            | RealmEvent::Left { agent, .. }
            | RealmEvent::ActionAccepted { agent }
            | RealmEvent::ActionRejected { agent, .. } => push_peer(agent),
            RealmEvent::Messaged { agent, to, .. } => {
                push_peer(agent);
                push_peer(to);
            }
        }
    }
    for msg in &perception.messages {
        push_peer(&msg.from);
    }
    if let Action::Message { to, .. } = action {
        push_peer(to);
    }
    peers
}

fn had_conversation(
    self_key: &PublicKey,
    perception: &Perception,
    action: &Action,
    outcome: &ActionOutcome,
) -> bool {
    let spoke_or_messaged = matches!(action, Action::Say { .. } | Action::Message { .. })
        && matches!(outcome, ActionOutcome::Accepted { .. });
    let heard_other = !perception.messages.is_empty()
        || perception.events.iter().any(|event| match event {
            RealmEvent::Said { agent, .. } | RealmEvent::Messaged { agent, .. } => {
                agent != self_key
            }
            _ => false,
        });
    spoke_or_messaged || heard_other
}

fn select_reflection_episodes<'a>(
    episodes: &'a [Memory],
    config: &AgentLoopConfig,
) -> Option<(&'a [Memory], CompletionRequest)> {
    let first = episodes
        .len()
        .saturating_sub(config.max_reflection_episodes);
    let max_output = config
        .max_reflection_output_tokens
        .min(config.max_output_tokens);
    for start in first..episodes.len() {
        let selected = &episodes[start..];
        let texts: Vec<_> = selected.iter().map(|ep| ep.content.as_str()).collect();
        let request = build_reflection_request(&texts, max_output);
        if estimate_tokens(&format_prompt_for_trace(&request)) <= config.max_context_tokens {
            return Some((selected, request));
        }
    }
    None
}

fn collect_unique_subjects(episodes: &[Memory]) -> Vec<PublicKey> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut out = Vec::new();
    for ep in episodes {
        for subject in &ep.subjects {
            if seen.insert(subject.0.as_str()) {
                out.push(subject.clone());
            }
        }
    }
    out
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    if max_chars == 0 {
        return String::new();
    }
    let keep = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(keep).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests;
