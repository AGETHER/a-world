//! Data shapes exchanged with the UI. Rust is the source of truth; `src/bindings.ts` is
//! generated from these types by tauri-specta (ROADMAP D16). Times are RFC 3339 strings and
//! IDs are strings, so the UI never parses binary formats.

use serde::{Deserialize, Serialize};
use specta::Type;

/// A failed command. `message` is meant for the user and never contains secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CommandError {
    /// Stable machine-readable code (`not_found`, `invalid`, `storage`, `keychain`, `conflict`).
    pub code: String,
    /// What went wrong.
    pub message: String,
    /// The field at fault, when one input caused it.
    pub field: Option<String>,
}

impl CommandError {
    /// A new error.
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            field: None,
        }
    }

    /// The same error, blamed on `field`.
    pub fn on(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }
}

/// Basic information shown by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AppInfo {
    /// Product name.
    pub name: String,
    /// App version.
    pub version: String,
}

/// One agent in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AgentSummary {
    /// Local agent ID.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Short bio.
    pub bio: String,
    /// Emoji or color code.
    pub avatar: Option<String>,
    /// Lifecycle state (`born`, `awake`, `paused`, `asleep`, `retired`).
    pub state: String,
    /// Public key (A-LINK identity).
    pub public_key: String,
    /// Birth time.
    pub born_at: String,
}

/// Big Five scores, 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BigFiveDto {
    /// Openness.
    pub openness: u8,
    /// Conscientiousness.
    pub conscientiousness: u8,
    /// Extraversion.
    pub extraversion: u8,
    /// Agreeableness.
    pub agreeableness: u8,
    /// Neuroticism.
    pub neuroticism: u8,
}

/// A goal as shown and entered in the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct GoalDto {
    /// Goal text.
    pub text: String,
    /// `low`, `medium` or `high`.
    pub priority: String,
    /// `active`, `paused`, `done` or `dropped` (ignored on input).
    pub status: String,
}

/// Simulated drive levels (labelled as such in the UI, PROJECT_RULES §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct DrivesDto {
    /// Simulated social drive.
    pub social: u8,
    /// Simulated curiosity drive.
    pub curiosity: u8,
    /// Simulated rest drive.
    pub rest: u8,
}

/// Provider IDs and models an agent uses. Never contains secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MindDto {
    /// Chat provider ID (a provider profile in settings).
    pub provider: String,
    /// Chat model.
    pub chat_model: String,
    /// Embedding model.
    pub embedding_model: String,
}

/// Everything the profile screen shows about an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct AgentDetail {
    /// List fields.
    pub summary: AgentSummary,
    /// Personality scores.
    pub big_five: BigFiveDto,
    /// Values.
    pub values: Vec<String>,
    /// Speaking style.
    pub style: String,
    /// Goals the user set (editable).
    pub goals: Vec<GoalDto>,
    /// Sub-goals the agent derived from the user's goals (read-only).
    pub sub_goals: Vec<GoalDto>,
    /// Simulated drives.
    pub drives: DrivesDto,
    /// Provider configuration.
    pub mind: MindDto,
    /// Soul version (increments on every edit).
    pub soul_version: u32,
    /// Reason of the latest lifecycle event.
    pub state_reason: Option<String>,
    /// Time of the latest lifecycle event.
    pub state_since: Option<String>,
    /// Location observed in the latest trace.
    pub location: Option<String>,
}

/// Editable soul fields and the version the user started editing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AgentEdit {
    /// Version of the soul when editing began.
    pub expected_soul_version: u32,
    /// Short bio.
    pub bio: String,
    /// Emoji or color code.
    pub avatar: Option<String>,
    /// Big Five scores.
    pub big_five: BigFiveDto,
    /// Up to five values.
    pub values: Vec<String>,
    /// Speaking style.
    pub style: String,
    /// One to three goals.
    pub goals: Vec<GoalDto>,
}

/// Input of `create_agent`: the wizard's four steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AgentDraft {
    /// Step 1: name, unique per device.
    pub name: String,
    /// Step 1: short bio.
    pub bio: String,
    /// Step 1: emoji or color code.
    pub avatar: Option<String>,
    /// Step 2: Big Five.
    pub big_five: BigFiveDto,
    /// Step 2: up to 5 values.
    pub values: Vec<String>,
    /// Step 2: speaking style.
    pub style: String,
    /// Step 3: 1 to 3 goals.
    pub goals: Vec<GoalDto>,
    /// Step 4: provider and models.
    pub mind: MindDto,
    /// Step 4: optional fallback chat provider.
    pub fallback: Option<FallbackDraft>,
}

/// An optional fallback chat provider and the user's consent (AGENT_LIFECYCLE §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FallbackDraft {
    /// Provider profile ID; must differ from the primary.
    pub provider: String,
    /// Chat model on that provider.
    pub chat_model: String,
    /// The user ticked the consent box that private agent data will be sent there.
    pub consent: bool,
}

/// A memory in the memory browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct MemoryView {
    /// Memory ID.
    pub id: String,
    /// `episode`, `reflection`, `relationship` or `fact`.
    pub kind: String,
    /// Text.
    pub content: String,
    /// Importance, 1 to 10.
    pub importance: u8,
    /// Creation time.
    pub created_at: String,
}

/// One agent-loop step in the trace inspector (prompt text is loaded separately).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct TraceView {
    /// Step number.
    pub step_id: u32,
    /// Realm tick.
    pub tick: u32,
    /// Action as JSON.
    pub action: String,
    /// Result as JSON.
    pub result: String,
    /// Input tokens.
    pub input_tokens: u32,
    /// Output tokens.
    pub output_tokens: u32,
    /// Latency in milliseconds.
    pub latency_ms: u32,
    /// Provider used.
    pub provider: String,
    /// Time of the step.
    pub created_at: String,
}

/// A recalled memory reference with its current content, when still available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RecalledMemoryView {
    /// Memory ID recorded in the trace.
    pub id: String,
    /// Memory kind, when available.
    pub kind: Option<String>,
    /// Current memory content, when available.
    pub content: Option<String>,
}

/// The full inspection view of one recorded step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct TraceDetail {
    /// Action, result, timing, and token usage.
    pub view: TraceView,
    /// Serialized perception snapshot.
    pub perception: String,
    /// Recalled memories in trace order.
    pub recalled: Vec<RecalledMemoryView>,
    /// Stored digest of the original prompt.
    pub prompt_hash: String,
    /// Stored prompt with secrets masked, when available.
    pub prompt: Option<String>,
    /// Raw model output with secrets masked, when available.
    pub raw_output: Option<String>,
}

/// Budget use in the current hour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct UsageView {
    /// Chat calls this hour.
    pub calls_this_hour: u32,
    /// Chat calls left this hour.
    pub calls_remaining_this_hour: u32,
    /// When the hourly window resets.
    pub window_resets_at: String,
}

/// Per-agent default budgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BudgetsDto {
    /// Chat calls per hour.
    pub calls_per_hour: u32,
    /// Output tokens per step.
    pub max_output_tokens_per_step: u32,
    /// Context tokens per step.
    pub max_context_tokens: u32,
}

/// App settings (PRODUCT_SPEC F6, without providers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SettingsDto {
    /// A-LINK URL of the realm server.
    pub realm_url: String,
    /// Run agents in the offline sandbox.
    pub sandbox: bool,
    /// Wake agents that were awake when the app closed.
    pub resume_awake_on_startup: bool,
    /// Default budgets for new agents.
    pub budgets: BudgetsDto,
    /// Days local message history is kept.
    pub message_retention_days: u32,
}
