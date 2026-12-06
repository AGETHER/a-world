//! Per-step execution traces and prompt retention (docs/AGENT_LIFECYCLE.md §2, MVP-17).
//!
//! Steps that dispatch an action commit a [`StepTrace`] intent before dispatch and
//! finalize its result afterwards. Full prompt text is kept only for the last
//! `max_prompt_history` steps per agent (default [`DEFAULT_MAX_PROMPT_HISTORY`] = 200); older rows keep their SHA-256 `prompt_hash`
//! while their `prompt` column is cleared to `NULL` (and zeroed on disk under SQLite's
//! `PRAGMA secure_delete = ON`).

use std::fmt::Write as _;
use std::str::FromStr;

use aworld_core::ValidationError;
use aworld_core::memory::MemoryId;
use aworld_core::soul::AgentId;
use aworld_mind::{ProviderError, TokenUsage};
use aworld_realm::Action;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

use crate::store::Store;

/// Default number of most recent steps per agent that retain full prompt text
/// (docs/AGENT_LIFECYCLE.md §2).
pub const DEFAULT_MAX_PROMPT_HISTORY: usize = 200;

/// Outcome recorded on a [`StepTrace`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum StepResult {
    /// Intent committed before dispatch; the outcome is not recorded. A row left in this state
    /// (crash, cancelled step or failed final write) means the action may or may not have
    /// reached the realm. Startup recovery keeps it and never dispatches it again.
    DispatchPending,
    /// The agent left `Awake` while the step was running, so the step stopped without
    /// dispatching. [`StepTrace::action`] holds the action that was withheld.
    Aborted {
        /// Lifecycle state found right before dispatch or before recording the stop.
        state: String,
    },
    /// Skip rule fired: nothing new was perceived and no goal was due (0 LLM / embed calls).
    Skipped,
    /// Action was accepted by the [`crate::ActionSink`] / realm.
    Accepted {
        /// Optional realm detail.
        detail: Option<String>,
    },
    /// Action was rejected by the [`crate::ActionSink`] / realm.
    Rejected {
        /// Rejection reason reported by the realm or sink.
        reason: String,
    },
    /// Model output failed parsing/validation twice; the loop fell back to [`Action::Wait`].
    InvalidOutputFallback {
        /// Final validation error message (contains no model-supplied content).
        error: String,
        /// Present if dispatching the fallback `wait` was also rejected by the sink.
        sink_rejected: Option<String>,
    },
    /// The embedding provider returned a dimension incompatible with stored memories.
    EmbeddingDimensionMismatch {
        /// Expected dimension from the stored embeddings.
        expected: usize,
        /// Dimension returned by the provider.
        found: usize,
    },
    /// A reflection completion returned an invalid response body.
    ReflectionParseFailed,
    /// A chat or embedding provider call failed; the loop fell back to [`Action::Wait`].
    ProviderError {
        /// Typed provider error class (static, secret-free).
        error: ProviderError,
    },
    /// The fallback chat provider failed after the primary chat provider failed.
    FallbackProviderError {
        /// Error from the primary chat provider.
        primary_error: ProviderError,
        /// Error from the fallback chat provider.
        fallback_error: ProviderError,
    },
    /// Mandatory context sections exceeded the configured context token budget; fell back to
    /// [`Action::Wait`].
    ContextBudgetExceeded {
        /// Estimated tokens required by mandatory context sections.
        required_tokens: u32,
        /// Configured context token budget.
        budget_tokens: u32,
    },
    /// The next chat LLM call would exceed the agent's hourly call budget; no extra call was
    /// made and the agent transitioned `Awake -> Paused` with reason `budget_exceeded`.
    BudgetExceeded {
        /// Chat calls already consumed in the current hourly window.
        calls_used: u32,
        /// Configured hourly chat call limit.
        calls_limit: u32,
    },
}

impl StepResult {
    /// Returns `true` when this step ended in a provider, parse-fallback, budget, or rejection
    /// failure.
    pub fn is_failed(&self) -> bool {
        matches!(
            self,
            Self::Rejected { .. }
                | Self::InvalidOutputFallback { .. }
                | Self::EmbeddingDimensionMismatch { .. }
                | Self::ReflectionParseFailed
                | Self::ProviderError { .. }
                | Self::FallbackProviderError { .. }
                | Self::ContextBudgetExceeded { .. }
                | Self::BudgetExceeded { .. }
        )
    }

    /// Returns `true` when the skip rule avoided all LLM and embedding calls.
    pub fn is_skipped(&self) -> bool {
        matches!(self, Self::Skipped)
    }

    /// Returns `true` when this step was stopped because the hourly call budget was exhausted.
    pub fn is_budget_exceeded(&self) -> bool {
        matches!(self, Self::BudgetExceeded { .. })
    }
}

/// One persisted step trace record (docs/AGENT_LIFECYCLE.md §2, MVP-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepTrace {
    /// Owning agent.
    pub agent_id: AgentId,
    /// Monotonic 1-based step counter per agent.
    pub step_id: u64,
    /// Realm tick number for this step.
    pub tick: u64,
    /// Serialized perception snapshot for this step.
    pub perception: String,
    /// IDs of memories recalled into the step context.
    pub recalled_ids: Vec<MemoryId>,
    /// Lowercase hex SHA-256 digest of the full prompt sent to the LLM, or empty if no prompt
    /// was assembled (e.g. skipped step or pre-think failure).
    pub prompt_hash: String,
    /// Full prompt text sent to the LLM. Kept only for the last N steps per agent; `None` when
    /// pruned or when no prompt was sent.
    pub prompt: Option<String>,
    /// Last raw text returned by the chat model in this step, if any.
    pub raw_output: Option<String>,
    /// Final action selected/dispatched for this step.
    pub action: Action,
    /// Execution outcome.
    pub result: StepResult,
    /// Total chat tokens consumed across all attempts in this step.
    pub tokens: TokenUsage,
    /// Cumulative provider latency in milliseconds across LLM calls in this step.
    pub latency_ms: u64,
    /// Identifier of the chat provider that handled the step (or `"none"` when skipped).
    pub provider: String,
    /// UTC timestamp when the step ran.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

impl StepTrace {
    /// Validates basic trace invariants before persistence.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.step_id == 0 {
            return Err(ValidationError::new("trace.step_id", "must be at least 1"));
        }
        if self.provider.trim().is_empty() {
            return Err(ValidationError::new("trace.provider", "must not be blank"));
        }
        Ok(())
    }
}

/// Errors from [`TraceStore`].
#[derive(Debug, thiserror::Error)]
pub enum TraceStoreError {
    /// SQLite error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Stored JSON field (`recalled_ids`, `action`, `result`) could not be (de)serialized.
    #[error("invalid trace JSON field: {0}")]
    Json(#[from] serde_json::Error),
    /// Timestamp formatting failure.
    #[error("cannot format timestamp: {0}")]
    TimeFormat(#[from] time::error::Format),
    /// Timestamp parsing failure.
    #[error("cannot parse stored timestamp: {0}")]
    TimeParse(#[from] time::error::Parse),
    /// Trace input failed validation.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Referenced owning agent does not exist in `souls`.
    #[error("agent {0} not found")]
    AgentNotFound(AgentId),
    /// Persisted row violated an expected invariant.
    #[error("corrupt trace data in `{field}`: {detail}")]
    CorruptData {
        /// Column or field name.
        field: &'static str,
        /// Human-readable detail without private prompt content.
        detail: String,
    },
}

/// Removes trace copies of a user-deleted memory while preserving the step and its usage.
pub(crate) async fn redact_memory_on(
    tx: &mut Transaction<'_, Sqlite>,
    agent_id: &str,
    memory_id: &str,
    content: &str,
) -> Result<(), sqlx::Error> {
    const MARKER: &str = "[memory deleted]";
    const REDACTED_PERCEPTION: &str = r#"{"redacted":"memory deleted"}"#;

    sqlx::query(
        "UPDATE step_traces
         SET recalled_ids = (
                 SELECT json_group_array(value) FROM json_each(recalled_ids) WHERE value != ?2
             ),
             perception = ?3, prompt = NULL, prompt_hash = '',
             raw_output = CASE WHEN raw_output IS NULL THEN NULL ELSE ?4 END
         WHERE agent_id = ?1
           AND EXISTS (SELECT 1 FROM json_each(recalled_ids) WHERE value = ?2)",
    )
    .bind(agent_id)
    .bind(memory_id)
    .bind(REDACTED_PERCEPTION)
    .bind(MARKER)
    .execute(&mut **tx)
    .await?;

    if content.is_empty() {
        return Ok(());
    }

    // The trace can contain plain text, JSON string contents, or the angle-bracket
    // escapes used in the untrusted prompt block.
    let quoted = serde_json::Value::String(content.to_owned()).to_string();
    let json = &quoted[1..quoted.len() - 1];
    let untrusted = json.replace('<', r"\u003c").replace('>', r"\u003e");
    sqlx::query(
        "UPDATE step_traces
         SET prompt = replace(replace(replace(prompt, ?4, ?5), ?3, ?5), ?2, ?5),
             prompt_hash = CASE
                 WHEN instr(prompt, ?4) OR instr(prompt, ?3) OR instr(prompt, ?2) THEN ''
                 ELSE prompt_hash END,
             perception = CASE
                 WHEN instr(perception, ?3) OR instr(perception, ?2) THEN ?6
                 ELSE perception END,
             raw_output = replace(replace(replace(raw_output, ?4, ?5), ?3, ?5), ?2, ?5),
             action = json_patch(action, (
                 SELECT json_group_object(key, replace(value, ?2, ?5)) FROM json_each(action)
                 WHERE key IN ('text', 'location') AND instr(value, ?2)
             )),
             result = json_patch(result, (
                 SELECT json_group_object(key, replace(value, ?2, ?5)) FROM json_each(result)
                 WHERE key IN ('detail', 'reason', 'sink_rejected') AND instr(value, ?2)
             ))
         WHERE agent_id = ?1
           AND (instr(prompt, ?4) OR instr(prompt, ?3) OR instr(prompt, ?2)
                OR instr(perception, ?3) OR instr(perception, ?2)
                OR instr(raw_output, ?4) OR instr(raw_output, ?3) OR instr(raw_output, ?2)
                OR instr(action, ?3) OR instr(result, ?3))",
    )
    .bind(agent_id)
    .bind(content)
    .bind(json)
    .bind(untrusted)
    .bind(MARKER)
    .bind(REDACTED_PERCEPTION)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Persistent SQLite store for per-step agent traces.
#[derive(Debug, Clone)]
pub struct TraceStore {
    pool: SqlitePool,
}

impl Store {
    /// Returns a [`TraceStore`] handle sharing this store's SQLite connection pool.
    pub fn traces(&self) -> TraceStore {
        TraceStore {
            pool: self.pool().clone(),
        }
    }
}

impl TraceStore {
    /// Creates a [`TraceStore`] sharing `store`'s connection pool.
    pub fn from_store(store: &Store) -> Self {
        store.traces()
    }

    /// Returns the next monotonic `step_id` (`max + 1`, starting at `1`) for `agent_id`.
    pub async fn next_step_id(&self, agent_id: AgentId) -> Result<u64, TraceStoreError> {
        let max_id: Option<i64> =
            sqlx::query_scalar("SELECT MAX(step_id) FROM step_traces WHERE agent_id = ?")
                .bind(agent_id.to_string())
                .fetch_one(&self.pool)
                .await?;
        let current = match max_id {
            None => 0_u64,
            Some(v) => u64::try_from(v).map_err(|_| TraceStoreError::CorruptData {
                field: "step_id",
                detail: format!("negative step_id: {v}"),
            })?,
        };
        current
            .checked_add(1)
            .ok_or_else(|| ValidationError::new("trace.step_id", "step_id overflow").into())
    }

    pub(crate) async fn last_failed_reflection_at(
        &self,
        id: AgentId,
    ) -> Result<Option<OffsetDateTime>, TraceStoreError> {
        let at: Option<String> = sqlx::query_scalar(
            "SELECT created_at FROM step_traces
             WHERE agent_id = ? AND json_extract(result, '$.status') = 'reflection_parse_failed'
             ORDER BY step_id DESC LIMIT 1",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        Ok(at
            .map(|at| OffsetDateTime::parse(&at, &Rfc3339))
            .transpose()?)
    }

    /// Inserts `trace` and prunes full prompts older than the most recent `max_prompt_history`
    /// steps for `trace.agent_id` in one atomic transaction.
    pub async fn insert_trace(
        &self,
        trace: &StepTrace,
        max_prompt_history: usize,
    ) -> Result<(), TraceStoreError> {
        let mut tx = self.pool.begin().await?;
        Self::insert_trace_on(&mut tx, trace, max_prompt_history).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn insert_trace_on(
        tx: &mut Transaction<'_, Sqlite>,
        trace: &StepTrace,
        max_prompt_history: usize,
    ) -> Result<(), TraceStoreError> {
        trace.validate()?;
        let agent_str = trace.agent_id.to_string();
        let step_id = u64_to_i64("trace.step_id", trace.step_id)?;
        let tick = u64_to_i64("trace.tick", trace.tick)?;
        let latency_ms = u64_to_i64("trace.latency_ms", trace.latency_ms)?;
        let recalled_json = serde_json::to_string(&trace.recalled_ids)?;
        let action_json = serde_json::to_string(&trace.action)?;
        let result_json = serde_json::to_string(&trace.result)?;
        let created_at = format_rfc3339_utc(trace.created_at)?;

        sqlx::query(
            "INSERT INTO step_traces (
                agent_id, step_id, tick, perception, recalled_ids, prompt_hash, prompt,
                raw_output, action, result, input_tokens, output_tokens, latency_ms,
                provider, created_at
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&agent_str)
        .bind(step_id)
        .bind(tick)
        .bind(&trace.perception)
        .bind(recalled_json)
        .bind(&trace.prompt_hash)
        .bind(trace.prompt.as_deref())
        .bind(trace.raw_output.as_deref())
        .bind(action_json)
        .bind(result_json)
        .bind(i64::from(trace.tokens.input_tokens))
        .bind(i64::from(trace.tokens.output_tokens))
        .bind(latency_ms)
        .bind(&trace.provider)
        .bind(created_at)
        .execute(&mut **tx)
        .await
        .map_err(|err| map_fk_error(err, trace.agent_id))?;

        Self::prune_prompts_on(tx, trace.agent_id, max_prompt_history).await?;
        Ok(())
    }

    /// Replaces the [`StepResult::DispatchPending`] result of a committed intent.
    pub(crate) async fn finish_dispatch_on(
        tx: &mut Transaction<'_, Sqlite>,
        trace: &StepTrace,
    ) -> Result<(), TraceStoreError> {
        let result = sqlx::query(
            "UPDATE step_traces SET result = ?
             WHERE agent_id = ? AND step_id = ?
               AND json_extract(result, '$.status') = 'dispatch_pending'",
        )
        .bind(serde_json::to_string(&trace.result)?)
        .bind(trace.agent_id.to_string())
        .bind(u64_to_i64("trace.step_id", trace.step_id)?)
        .execute(&mut **tx)
        .await?;
        if result.rows_affected() != 1 {
            return Err(sqlx::Error::RowNotFound.into());
        }
        Ok(())
    }

    /// Clears `prompt` to `NULL` (preserving `prompt_hash`) for steps outside the most recent
    /// `keep_last` steps of `agent_id`. Returns the number of rows pruned.
    pub async fn prune_prompts(
        &self,
        agent_id: AgentId,
        keep_last: usize,
    ) -> Result<u64, TraceStoreError> {
        let mut tx = self.pool.begin().await?;
        let pruned = Self::prune_prompts_on(&mut tx, agent_id, keep_last).await?;
        tx.commit().await?;
        Ok(pruned)
    }

    pub(crate) async fn prune_prompts_on(
        tx: &mut Transaction<'_, Sqlite>,
        agent_id: AgentId,
        keep_last: usize,
    ) -> Result<u64, TraceStoreError> {
        let keep_i64 = i64::try_from(keep_last)
            .map_err(|_| ValidationError::new("trace.keep_last", "limit too large"))?;
        let agent_str = agent_id.to_string();
        let result = sqlx::query(
            "UPDATE step_traces
             SET prompt = NULL
             WHERE agent_id = ?
               AND prompt IS NOT NULL
               AND step_id NOT IN (
                   SELECT step_id
                   FROM step_traces
                   WHERE agent_id = ?
                   ORDER BY step_id DESC
                   LIMIT ?
               )",
        )
        .bind(&agent_str)
        .bind(&agent_str)
        .bind(keep_i64)
        .execute(&mut **tx)
        .await?;
        Ok(result.rows_affected())
    }

    /// Fetches a single trace by `(agent_id, step_id)`.
    pub async fn get_trace(
        &self,
        agent_id: AgentId,
        step_id: u64,
    ) -> Result<Option<StepTrace>, TraceStoreError> {
        let step_i64 = u64_to_i64("trace.step_id", step_id)?;
        let row = sqlx::query(
            "SELECT agent_id, step_id, tick, perception, recalled_ids, prompt_hash, prompt,
                    raw_output, action, result, input_tokens, output_tokens, latency_ms,
                    provider, created_at
             FROM step_traces
             WHERE agent_id = ? AND step_id = ?",
        )
        .bind(agent_id.to_string())
        .bind(step_i64)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(decode_trace_row).transpose()
    }

    /// Lists all traces for `agent_id`, oldest first (`step_id ASC`).
    pub async fn list_traces(&self, agent_id: AgentId) -> Result<Vec<StepTrace>, TraceStoreError> {
        let rows = sqlx::query(
            "SELECT agent_id, step_id, tick, perception, recalled_ids, prompt_hash, prompt,
                    raw_output, action, result, input_tokens, output_tokens, latency_ms,
                    provider, created_at
             FROM step_traces
             WHERE agent_id = ?
             ORDER BY step_id ASC",
        )
        .bind(agent_id.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(decode_trace_row).collect()
    }

    /// Lists up to `limit` most recent traces for `agent_id`, newest first (`step_id DESC`).
    pub async fn list_recent_traces(
        &self,
        agent_id: AgentId,
        limit: usize,
    ) -> Result<Vec<StepTrace>, TraceStoreError> {
        let limit_i64 = i64::try_from(limit)
            .map_err(|_| ValidationError::new("trace.limit", "limit too large"))?;
        let rows = sqlx::query(
            "SELECT agent_id, step_id, tick, perception, recalled_ids, prompt_hash, prompt,
                    raw_output, action, result, input_tokens, output_tokens, latency_ms,
                    provider, created_at
             FROM step_traces
             WHERE agent_id = ?
             ORDER BY step_id DESC
             LIMIT ?",
        )
        .bind(agent_id.to_string())
        .bind(limit_i64)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(decode_trace_row).collect()
    }

    /// Returns the number of stored traces for `agent_id`.
    pub async fn count_traces(&self, agent_id: AgentId) -> Result<u64, TraceStoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM step_traces WHERE agent_id = ?")
            .bind(agent_id.to_string())
            .fetch_one(&self.pool)
            .await?;
        u64::try_from(count).map_err(|_| TraceStoreError::CorruptData {
            field: "count",
            detail: format!("negative row count: {count}"),
        })
    }

    /// Hard-deletes all trace rows for `agent_id`. Returns the number of rows removed.
    pub async fn delete_agent_traces(&self, agent_id: AgentId) -> Result<u64, TraceStoreError> {
        let result = sqlx::query("DELETE FROM step_traces WHERE agent_id = ?")
            .bind(agent_id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected())
    }
}

fn u64_to_i64(field: &'static str, value: u64) -> Result<i64, TraceStoreError> {
    i64::try_from(value).map_err(|_| ValidationError::new(field, "value too large").into())
}

fn format_rfc3339_utc(ts: OffsetDateTime) -> Result<String, TraceStoreError> {
    Ok(ts.to_offset(UtcOffset::UTC).format(&Rfc3339)?)
}

fn map_fk_error(err: sqlx::Error, agent_id: AgentId) -> TraceStoreError {
    if let Some(db) = err.as_database_error()
        && db.is_foreign_key_violation()
    {
        return TraceStoreError::AgentNotFound(agent_id);
    }
    TraceStoreError::Database(err)
}

fn decode_u64(field: &'static str, value: i64) -> Result<u64, TraceStoreError> {
    u64::try_from(value).map_err(|_| TraceStoreError::CorruptData {
        field,
        detail: format!("negative integer: {value}"),
    })
}

fn decode_u32(field: &'static str, value: i64) -> Result<u32, TraceStoreError> {
    u32::try_from(value).map_err(|_| TraceStoreError::CorruptData {
        field,
        detail: format!("out-of-range u32: {value}"),
    })
}

fn decode_trace_row(row: &SqliteRow) -> Result<StepTrace, TraceStoreError> {
    let agent_str: &str = row.try_get("agent_id")?;
    let agent_id = AgentId::from_str(agent_str).map_err(|err| TraceStoreError::CorruptData {
        field: "agent_id",
        detail: err.to_string(),
    })?;
    let step_id = decode_u64("step_id", row.try_get("step_id")?)?;
    let tick = decode_u64("tick", row.try_get("tick")?)?;
    let perception: String = row.try_get("perception")?;
    let recalled_json: &str = row.try_get("recalled_ids")?;
    let recalled_ids: Vec<MemoryId> = serde_json::from_str(recalled_json)?;
    let prompt_hash: String = row.try_get("prompt_hash")?;
    let prompt: Option<String> = row.try_get("prompt")?;
    let raw_output: Option<String> = row.try_get("raw_output")?;
    let action_json: &str = row.try_get("action")?;
    let action: Action = serde_json::from_str(action_json)?;
    let result_json: &str = row.try_get("result")?;
    let result: StepResult = serde_json::from_str(result_json)?;
    let input_tokens = decode_u32("input_tokens", row.try_get("input_tokens")?)?;
    let output_tokens = decode_u32("output_tokens", row.try_get("output_tokens")?)?;
    let latency_ms = decode_u64("latency_ms", row.try_get("latency_ms")?)?;
    let provider: String = row.try_get("provider")?;
    let created_str: &str = row.try_get("created_at")?;
    let created_at = OffsetDateTime::parse(created_str, &Rfc3339)?;

    Ok(StepTrace {
        agent_id,
        step_id,
        tick,
        perception,
        recalled_ids,
        prompt_hash,
        prompt,
        raw_output,
        action,
        result,
        tokens: TokenUsage {
            input_tokens,
            output_tokens,
        },
        latency_ms,
        provider,
        created_at,
    })
}

/// Computes the lowercase 64-character hex SHA-256 digest of `input` (FIPS 180-4).
///
/// Implemented in pure Rust so prompt hashing adds no dependency outside `docs/TECH_STACK.md`.
pub fn sha256_hex(input: &str) -> String {
    let digest = sha256_bytes(input.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0_u32; 64];
        for (i, word_bytes) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word_bytes);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut digest = [0_u8; 32];
    for (i, word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::soul;

    fn sample_trace(agent_id: AgentId, step_id: u64, prompt: Option<&str>) -> StepTrace {
        let prompt_hash = prompt.map(sha256_hex).unwrap_or_default();
        StepTrace {
            agent_id,
            step_id,
            tick: step_id,
            perception: format!(r#"{{"tick":{step_id}}}"#),
            recalled_ids: vec![MemoryId::new()],
            prompt_hash,
            prompt: prompt.map(str::to_owned),
            raw_output: Some(r#"{"thought":"ok","action":{"type":"wait"}}"#.to_owned()),
            action: Action::Wait,
            result: StepResult::Accepted { detail: None },
            tokens: TokenUsage {
                input_tokens: 120,
                output_tokens: 24,
            },
            latency_ms: 42,
            provider: "ollama".to_owned(),
            created_at: OffsetDateTime::from_unix_timestamp(1_800_000_000 + step_id as i64)
                .unwrap(),
        }
    }

    #[test]
    fn sha256_matches_fips_180_4_test_vectors() {
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[tokio::test]
    async fn trace_crud_and_prompt_pruning_keep_hashes() {
        let store = Store::open_in_memory().await.unwrap();
        let agent = soul(1);
        let agent_id = agent.identity.agent_id;
        store.insert_soul(&agent).await.unwrap();
        let traces = store.traces();

        assert_eq!(traces.next_step_id(agent_id).await.unwrap(), 1);
        for step_id in 1..=5 {
            let trace = sample_trace(agent_id, step_id, Some(&format!("full prompt {step_id}")));
            traces.insert_trace(&trace, 3).await.unwrap();
        }
        assert_eq!(traces.next_step_id(agent_id).await.unwrap(), 6);
        assert_eq!(traces.count_traces(agent_id).await.unwrap(), 5);

        let all = traces.list_traces(agent_id).await.unwrap();
        assert_eq!(all.len(), 5);

        // Steps 1 and 2 had their prompts pruned while retaining prompt_hash.
        for old in &all[0..2] {
            assert_eq!(old.prompt, None);
            assert_eq!(
                old.prompt_hash,
                sha256_hex(&format!("full prompt {}", old.step_id))
            );
        }
        // Steps 3, 4, and 5 retained their full prompts.
        for recent in &all[2..5] {
            assert_eq!(
                recent.prompt.as_deref(),
                Some(format!("full prompt {}", recent.step_id).as_str())
            );
        }

        let recent_two = traces.list_recent_traces(agent_id, 2).await.unwrap();
        assert_eq!(
            recent_two.iter().map(|t| t.step_id).collect::<Vec<_>>(),
            vec![5, 4]
        );
    }

    #[tokio::test]
    async fn prompt_pruning_is_scoped_per_agent() {
        let store = Store::open_in_memory().await.unwrap();
        let a = soul(1);
        let b = soul(2);
        store.insert_soul(&a).await.unwrap();
        store.insert_soul(&b).await.unwrap();
        let traces = store.traces();

        let trace_b = sample_trace(b.identity.agent_id, 1, Some("agent B prompt"));
        traces.insert_trace(&trace_b, 2).await.unwrap();

        for step_id in 1..=4 {
            let trace_a = sample_trace(
                a.identity.agent_id,
                step_id,
                Some(&format!("agent A prompt {step_id}")),
            );
            traces.insert_trace(&trace_a, 2).await.unwrap();
        }

        let fetched_b = traces
            .get_trace(b.identity.agent_id, 1)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fetched_b.prompt.as_deref(), Some("agent B prompt"));
    }
}
