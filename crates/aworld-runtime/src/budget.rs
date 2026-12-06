//! Per-agent token usage counters, call budget enforcement, hourly window resets, and
//! desktop usage summary API (docs/PRODUCT_SPEC.md, docs/AGENT_LIFECYCLE.md §1/§3/§5,
//! PROJECT_RULES §7, MVP-18).
//!
//! # Counting and window semantics
//!
//! - **Chat completions (`LlmProvider::complete`)** count against `Budgets::calls_per_hour`
//!   (default 120). This includes normal think calls, parse-error
//!   retries inside a step, reflection calls, and (in MVP-19) fallback chat provider calls and
//!   primary-recovery probes.
//! - **Embeddings (`LlmProvider::embed`)** are tracked separately (`embed_calls_*`) and do not
//!   consume the chat `calls_per_hour` budget.
//! - **Pre-call enforcement:** callers reserve a slot via [`BudgetStore::try_reserve_chat_call`]
//!   *before* invoking `LlmProvider::complete`. The reservation commits in SQLite before any
//!   network/LLM I/O runs so neither concurrency nor app restarts can exceed or reset a window.
//!   When a reservation is denied, no provider call is made and the agent transitions
//!   `Awake -> Paused` with [`TransitionReason::BudgetExceeded`] (never triggering fallback).
//! - **Windows:** hourly call windows align to UTC clock hours (`HH:00:00Z`–`HH+1:00:00Z`);
//!   daily token totals align to UTC calendar days (`YYYY-MM-DD`).
//! - **Window reset:** [`BudgetStore::reset_budget_windows`] resumes agents paused with
//!   `budget_exceeded` once the UTC hour has advanced past the hour in which they were paused.
//!   User-paused agents (`user_pause`) are never resumed by a budget window reset.

use std::str::FromStr;

use aworld_core::ValidationError;
use aworld_core::soul::AgentId;
use aworld_mind::TokenUsage;
use serde::{Deserialize, Serialize};
use sqlx::{Row, Sqlite, SqlitePool, Transaction};
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime, UtcOffset};

use crate::config::{Budgets, TokenPricing};
use crate::identity::SecretStore;
use crate::lifecycle::{
    AgentState, LifecycleError, TransitionReason, is_paused_by_budget_on, record_budget_pause_on,
};
use crate::store::{Store, StoreError};

/// Read-only check of an agent's hourly chat call budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BudgetCheck {
    Available,
    Exhausted { calls_used: u32, calls_limit: u32 },
}

/// Result of atomically reserving one chat completion slot before calling a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallReservation {
    /// One chat call slot was reserved and persisted; the caller may invoke the provider.
    Allowed {
        /// Chat calls now used in the current UTC hour (including this reservation).
        calls_used: u32,
        /// Configured hourly chat call limit.
        calls_limit: u32,
        /// Start of the next UTC hour when the window resets.
        window_resets_at: OffsetDateTime,
    },
    /// Reservation denied because another call would exceed `calls_limit`; do not call the
    /// provider.
    Denied {
        /// Chat calls already used in the current UTC hour.
        calls_used: u32,
        /// Configured hourly chat call limit.
        calls_limit: u32,
        /// Start of the next UTC hour when the window resets.
        window_resets_at: OffsetDateTime,
    },
}

/// Cumulative token counts (`u64` so daily/hourly totals cannot overflow `u32`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenTotals {
    /// Cumulative input/prompt tokens.
    pub input_tokens: u64,
    /// Cumulative output/completion tokens.
    pub output_tokens: u64,
}

impl TokenTotals {
    /// Returns `input_tokens + output_tokens` (saturating).
    pub fn total_tokens(self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

/// Average input and output tokens per active reasoning step today.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct PerStepAverage {
    /// Average input tokens per active step today (`0.0` when `steps_today == 0`).
    pub input_tokens: f64,
    /// Average output tokens per active step today (`0.0` when `steps_today == 0`).
    pub output_tokens: f64,
}

/// Optional cost estimate computed from user-entered [`TokenPricing`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CostEstimate {
    /// Estimated cost of chat tokens consumed in the current UTC hour.
    pub this_hour: f64,
    /// Estimated cost of chat tokens consumed in the current UTC day.
    pub today: f64,
    /// User-entered per-1k pricing used to compute these estimates.
    pub pricing: TokenPricing,
}

/// Serde-serializable per-agent usage and budget summary for the desktop app (MVP-18).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageSummary {
    /// Owning agent.
    pub agent_id: AgentId,
    /// UTC timestamp at which this summary was computed.
    #[serde(with = "time::serde::rfc3339")]
    pub as_of: OffsetDateTime,
    /// Start of the current UTC hourly budget window (`HH:00:00Z`).
    #[serde(with = "time::serde::rfc3339")]
    pub window_start: OffsetDateTime,
    /// Start of the next UTC hourly window when the hourly call counter resets.
    #[serde(with = "time::serde::rfc3339")]
    pub window_resets_at: OffsetDateTime,
    /// Chat completion calls consumed in the current UTC hour (enforced against
    /// `budgets.calls_per_hour`). Includes retries, reflections, and fallback calls.
    pub calls_this_hour: u32,
    /// Remaining chat calls in the current UTC hour.
    pub calls_remaining_this_hour: u32,
    /// Embedding calls made in the current UTC hour (tracked separately).
    pub embed_calls_this_hour: u32,
    /// Chat tokens consumed in the current UTC hour.
    pub tokens_this_hour: TokenTotals,
    /// Chat completion calls made in the current UTC day.
    pub calls_today: u32,
    /// Embedding calls made in the current UTC day.
    pub embed_calls_today: u32,
    /// Chat tokens consumed in the current UTC day.
    pub tokens_today: TokenTotals,
    /// Number of active reasoning steps (steps that made at least one chat call) today.
    pub steps_today: u32,
    /// Per-step average input/output tokens across active reasoning steps today.
    pub per_step_average: PerStepAverage,
    /// Token usage of the most recently persisted step trace, if any.
    pub last_step_tokens: Option<TokenUsage>,
    /// Budget limits applied to this agent.
    pub budgets: Budgets,
    /// Cost estimate computed from optional user-entered [`TokenPricing`]. `None` when no
    /// pricing is configured.
    pub estimated_cost: Option<CostEstimate>,
    /// `true` when the agent's latest lifecycle state is `Paused` with reason `budget_exceeded`.
    pub paused_by_budget: bool,
}

/// Outcome of running the hourly budget window reset job across all local agents.
#[derive(Debug, Default)]
pub struct BudgetResetReport {
    /// Agents transitioned `Paused -> Awake` with `TransitionReason::BudgetReset`.
    pub resumed: Vec<AgentId>,
    /// Budget-paused agents still inside the same UTC hour (left `Paused`).
    pub still_in_window: Vec<AgentId>,
    /// Budget-paused agents eligible to resume whose lifecycle transition failed (e.g. missing
    /// or corrupt signing key).
    pub failed: Vec<(AgentId, LifecycleError)>,
}

/// Errors returned by [`BudgetStore`] and usage summary functions.
#[derive(Debug, thiserror::Error)]
pub enum BudgetError {
    /// SQLite error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Local store error.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Lifecycle transition error.
    #[error(transparent)]
    Lifecycle(#[from] LifecycleError),
    /// Invalid budget or pricing parameter.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Referenced owning agent does not exist in `souls`.
    #[error("agent {0} not found")]
    AgentNotFound(AgentId),
    /// Timestamp formatting error.
    #[error("cannot format timestamp: {0}")]
    TimeFormat(#[from] time::error::Format),
    /// Timestamp parsing error.
    #[error("cannot parse stored timestamp: {0}")]
    TimeParse(#[from] time::error::Parse),
    /// Stored usage row violated an expected invariant.
    #[error("corrupt usage data in `{field}`: {detail}")]
    CorruptData {
        /// Column or field name.
        field: &'static str,
        /// Human-readable detail without secrets.
        detail: String,
    },
}

/// Truncates `ts` to the start of its UTC clock hour (`HH:00:00Z`).
pub fn truncate_to_utc_hour(ts: OffsetDateTime) -> OffsetDateTime {
    let utc = ts.to_offset(UtcOffset::UTC);
    let secs = utc.unix_timestamp();
    let hour_secs = secs - secs.rem_euclid(3_600);
    OffsetDateTime::from_unix_timestamp(hour_secs).unwrap_or(utc)
}

/// Returns `(window_start, window_resets_at)` for the UTC clock hour containing `ts`.
pub fn utc_hour_bounds(ts: OffsetDateTime) -> (OffsetDateTime, OffsetDateTime) {
    let start = truncate_to_utc_hour(ts);
    (start, start + Duration::hours(1))
}

/// Formats `ts` as a UTC calendar date (`YYYY-MM-DD`).
pub fn format_utc_day(ts: OffsetDateTime) -> String {
    let date = ts.to_offset(UtcOffset::UTC).date();
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// Persistent SQLite store for per-agent call budgets and token usage counters.
#[derive(Debug, Clone)]
pub struct BudgetStore {
    pool: SqlitePool,
}

impl Store {
    /// Returns a [`BudgetStore`] handle sharing this store's SQLite connection pool.
    pub fn budgets(&self) -> BudgetStore {
        BudgetStore::new(self.pool().clone())
    }
}

impl BudgetStore {
    pub(crate) fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Performs a read-only check of whether `agent_id` has room for another chat completion in
    /// the UTC hour containing `now`.
    pub(crate) async fn check_chat_budget(
        &self,
        agent_id: AgentId,
        now: OffsetDateTime,
        calls_per_hour: u32,
    ) -> Result<BudgetCheck, BudgetError> {
        validate_calls_per_hour(calls_per_hour)?;
        let hour_key = format_rfc3339_utc(truncate_to_utc_hour(now))?;
        let calls_used = self.fetch_hourly_chat_calls(agent_id, &hour_key).await?;
        Ok(if calls_used >= calls_per_hour {
            BudgetCheck::Exhausted {
                calls_used,
                calls_limit: calls_per_hour,
            }
        } else {
            BudgetCheck::Available
        })
    }

    /// Atomically checks `calls_per_hour` and reserves one chat completion slot in SQLite
    /// *before* invoking `LlmProvider::complete`.
    ///
    /// Both primary and fallback chat providers (MVP-19) must reserve through this method so an
    /// agent can never exceed its call budget within an hourly window, even across retries,
    /// reflections, fallbacks, or process restarts.
    pub async fn try_reserve_chat_call(
        &self,
        agent_id: AgentId,
        now: OffsetDateTime,
        calls_per_hour: u32,
    ) -> Result<CallReservation, BudgetError> {
        validate_calls_per_hour(calls_per_hour)?;
        let (window_start, window_resets_at) = utc_hour_bounds(now);
        let hour_key = format_rfc3339_utc(window_start)?;
        let day_key = format_utc_day(now);
        let agent_str = agent_id.to_string();

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT chat_calls FROM agent_usage_hourly WHERE agent_id = ? AND hour_start = ?",
        )
        .bind(&agent_str)
        .bind(&hour_key)
        .fetch_optional(&mut *tx)
        .await?;

        let calls_used = match current {
            None => 0_u32,
            Some(v) => decode_u32("agent_usage_hourly.chat_calls", v)?,
        };

        if calls_used >= calls_per_hour {
            tx.commit().await?;
            return Ok(CallReservation::Denied {
                calls_used,
                calls_limit: calls_per_hour,
                window_resets_at,
            });
        }

        sqlx::query(
            "INSERT INTO agent_usage_hourly (agent_id, hour_start, chat_calls)
             VALUES (?, ?, 1)
             ON CONFLICT(agent_id, hour_start)
             DO UPDATE SET chat_calls = chat_calls + 1",
        )
        .bind(&agent_str)
        .bind(&hour_key)
        .execute(&mut *tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;

        sqlx::query(
            "INSERT INTO agent_usage_daily (agent_id, day, chat_calls)
             VALUES (?, ?, 1)
             ON CONFLICT(agent_id, day)
             DO UPDATE SET chat_calls = chat_calls + 1",
        )
        .bind(&agent_str)
        .bind(&day_key)
        .execute(&mut *tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;

        tx.commit().await?;

        Ok(CallReservation::Allowed {
            calls_used: calls_used.saturating_add(1),
            calls_limit: calls_per_hour,
            window_resets_at,
        })
    }

    /// Persists provider-reported chat token usage into both hourly and daily counters.
    ///
    /// Call this after every successful completion, using the same timestamp as its reservation
    /// so requests that complete after a UTC boundary stay in the window they used.
    pub async fn record_chat_tokens(
        &self,
        agent_id: AgentId,
        now: OffsetDateTime,
        usage: TokenUsage,
    ) -> Result<(), BudgetError> {
        let (window_start, _) = utc_hour_bounds(now);
        let hour_key = format_rfc3339_utc(window_start)?;
        let day_key = format_utc_day(now);
        let agent_str = agent_id.to_string();
        let input_i64 = i64::from(usage.input_tokens);
        let output_i64 = i64::from(usage.output_tokens);
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "INSERT INTO agent_usage_hourly (agent_id, hour_start, input_tokens, output_tokens)
             VALUES (?, ?, ?, ?)
             ON CONFLICT(agent_id, hour_start)
             DO UPDATE SET input_tokens = input_tokens + excluded.input_tokens,
                           output_tokens = output_tokens + excluded.output_tokens",
        )
        .bind(&agent_str)
        .bind(&hour_key)
        .bind(input_i64)
        .bind(output_i64)
        .execute(&mut *tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;

        sqlx::query(
            "INSERT INTO agent_usage_daily (
                 agent_id, day, input_tokens, output_tokens
             ) VALUES (?, ?, ?, ?)
             ON CONFLICT(agent_id, day)
             DO UPDATE SET input_tokens = input_tokens + excluded.input_tokens,
                           output_tokens = output_tokens + excluded.output_tokens",
        )
        .bind(&agent_str)
        .bind(&day_key)
        .bind(input_i64)
        .bind(output_i64)
        .execute(&mut *tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;

        tx.commit().await?;
        Ok(())
    }

    /// Persists one embedding (`LlmProvider::embed`) call in hourly and daily counters.
    ///
    /// Embedding calls are tracked separately from `calls_per_hour` so visibility is preserved
    /// without counting recall/memory embeddings against the chat LLM call budget.
    pub async fn record_embed_call(
        &self,
        agent_id: AgentId,
        now: OffsetDateTime,
    ) -> Result<(), BudgetError> {
        let (window_start, _) = utc_hour_bounds(now);
        let hour_key = format_rfc3339_utc(window_start)?;
        let day_key = format_utc_day(now);
        let agent_str = agent_id.to_string();

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "INSERT INTO agent_usage_hourly (agent_id, hour_start, embed_calls)
             VALUES (?, ?, 1)
             ON CONFLICT(agent_id, hour_start)
             DO UPDATE SET embed_calls = embed_calls + 1",
        )
        .bind(&agent_str)
        .bind(&hour_key)
        .execute(&mut *tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;

        sqlx::query(
            "INSERT INTO agent_usage_daily (agent_id, day, embed_calls)
             VALUES (?, ?, 1)
             ON CONFLICT(agent_id, day)
             DO UPDATE SET embed_calls = embed_calls + 1",
        )
        .bind(&agent_str)
        .bind(&day_key)
        .execute(&mut *tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;

        tx.commit().await?;
        Ok(())
    }

    /// Records one completed reasoning step (that executed at least one chat call) inside an
    /// existing step write transaction.
    pub(crate) async fn record_step_on(
        tx: &mut Transaction<'_, Sqlite>,
        agent_id: AgentId,
        now: OffsetDateTime,
        usage: TokenUsage,
    ) -> Result<(), BudgetError> {
        let day_key = format_utc_day(now);
        sqlx::query(
            "INSERT INTO agent_usage_daily (agent_id, day, steps, step_input_tokens, step_output_tokens)
             VALUES (?, ?, 1, ?, ?)
             ON CONFLICT(agent_id, day)
             DO UPDATE SET steps = steps + 1,
                           step_input_tokens = step_input_tokens + excluded.step_input_tokens,
                           step_output_tokens = step_output_tokens + excluded.step_output_tokens",
        )
        .bind(agent_id.to_string())
        .bind(&day_key)
        .bind(i64::from(usage.input_tokens))
        .bind(i64::from(usage.output_tokens))
        .execute(&mut **tx)
        .await
        .map_err(|err| map_fk_error(err, agent_id))?;
        Ok(())
    }

    /// Transitions an `Awake` agent to `Paused` with [`TransitionReason::BudgetExceeded`] using
    /// `now` as the event timestamp.
    pub async fn pause_for_budget_exceeded(
        &self,
        agent_id: AgentId,
        now: OffsetDateTime,
    ) -> Result<(), BudgetError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        record_budget_pause_on(&mut tx, agent_id, now).await?;
        tx.commit().await?;
        tracing::info!(agent_id = %agent_id, "paused agent after exhausting hourly call budget");
        Ok(())
    }

    /// Hourly budget window reset job (docs/AGENT_LIFECYCLE.md §1/§3):
    /// resumes every agent whose latest lifecycle state is `Paused` with reason `budget_exceeded`
    /// and whose pause occurred in an earlier UTC hour than `now`.
    ///
    /// Agents paused by the user (`user_pause`) are never resumed by this job.
    pub async fn reset_budget_windows(
        &self,
        now: OffsetDateTime,
        keychain: &dyn SecretStore,
    ) -> Result<BudgetResetReport, BudgetError> {
        let current_hour = truncate_to_utc_hour(now);
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT e.agent_id, e.occurred_at
             FROM agent_lifecycle_events e
             INNER JOIN (
                 SELECT agent_id, MAX(sequence) AS max_seq
                 FROM agent_lifecycle_events
                 WHERE agent_id IS NOT NULL
                 GROUP BY agent_id
             ) latest
               ON e.agent_id = latest.agent_id AND e.sequence = latest.max_seq
             WHERE e.state = 'paused'
               AND e.reason = 'budget_exceeded'
             ORDER BY e.agent_id",
        )
        .fetch_all(&self.pool)
        .await?;

        let store = Store {
            pool: self.pool.clone(),
        };
        let mut report = BudgetResetReport::default();

        for (agent_str, occurred_str) in rows {
            let agent_id =
                AgentId::from_str(&agent_str).map_err(|err| BudgetError::CorruptData {
                    field: "agent_lifecycle_events.agent_id",
                    detail: err.to_string(),
                })?;
            let paused_at = OffsetDateTime::parse(&occurred_str, &Rfc3339)?;
            let paused_hour = truncate_to_utc_hour(paused_at);

            if current_hour > paused_hour {
                match store
                    .transition_agent_at(
                        agent_id,
                        AgentState::Awake,
                        TransitionReason::BudgetReset,
                        now,
                        keychain,
                    )
                    .await
                {
                    Ok(_) => {
                        tracing::info!(
                            agent_id = %agent_id,
                            "resumed budget-paused agent on hourly window reset"
                        );
                        report.resumed.push(agent_id);
                    }
                    Err(err) => {
                        tracing::warn!(
                            agent_id = %agent_id,
                            error = %err,
                            "failed to resume budget-paused agent on hourly window reset"
                        );
                        report.failed.push((agent_id, err));
                    }
                }
            } else {
                report.still_in_window.push(agent_id);
            }
        }

        Ok(report)
    }

    /// Builds a [`UsageSummary`] for `agent_id` at the current UTC time (`OffsetDateTime::now_utc`).
    pub async fn usage_summary(
        &self,
        agent_id: AgentId,
        budgets: &Budgets,
        pricing: Option<TokenPricing>,
    ) -> Result<UsageSummary, BudgetError> {
        self.usage_summary_at(agent_id, budgets, pricing, OffsetDateTime::now_utc())
            .await
    }

    /// Builds a [`UsageSummary`] for `agent_id` evaluated at timestamp `now`.
    pub async fn usage_summary_at(
        &self,
        agent_id: AgentId,
        budgets: &Budgets,
        pricing: Option<TokenPricing>,
        now: OffsetDateTime,
    ) -> Result<UsageSummary, BudgetError> {
        budgets.validate()?;
        if let Some(p) = pricing {
            p.validate()?;
        }

        let mut tx = self.pool.begin().await?;
        let agent_str = agent_id.to_string();
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM souls WHERE agent_id = ?)")
                .bind(&agent_str)
                .fetch_one(&mut *tx)
                .await?;
        if !exists {
            return Err(BudgetError::AgentNotFound(agent_id));
        }

        let as_of = now.to_offset(UtcOffset::UTC);
        let (window_start, window_resets_at) = utc_hour_bounds(as_of);
        let hour_key = format_rfc3339_utc(window_start)?;
        let day_key = format_utc_day(as_of);

        let hourly_row = sqlx::query(
            "SELECT chat_calls, embed_calls, input_tokens, output_tokens
             FROM agent_usage_hourly
             WHERE agent_id = ? AND hour_start = ?",
        )
        .bind(&agent_str)
        .bind(&hour_key)
        .fetch_optional(&mut *tx)
        .await?;

        let (calls_this_hour, embed_calls_this_hour, tokens_this_hour) = match hourly_row {
            None => (0_u32, 0_u32, TokenTotals::default()),
            Some(row) => (
                decode_u32("agent_usage_hourly.chat_calls", row.try_get("chat_calls")?)?,
                decode_u32(
                    "agent_usage_hourly.embed_calls",
                    row.try_get("embed_calls")?,
                )?,
                TokenTotals {
                    input_tokens: decode_u64(
                        "agent_usage_hourly.input_tokens",
                        row.try_get("input_tokens")?,
                    )?,
                    output_tokens: decode_u64(
                        "agent_usage_hourly.output_tokens",
                        row.try_get("output_tokens")?,
                    )?,
                },
            ),
        };

        let daily_row = sqlx::query(
            "SELECT steps, chat_calls, embed_calls, input_tokens, output_tokens,
                    step_input_tokens, step_output_tokens
             FROM agent_usage_daily
             WHERE agent_id = ? AND day = ?",
        )
        .bind(&agent_str)
        .bind(&day_key)
        .fetch_optional(&mut *tx)
        .await?;

        let (
            steps_today,
            calls_today,
            embed_calls_today,
            tokens_today,
            step_input_today,
            step_output_today,
        ) = match daily_row {
            None => (0_u32, 0_u32, 0_u32, TokenTotals::default(), 0_u64, 0_u64),
            Some(row) => (
                decode_u32("agent_usage_daily.steps", row.try_get("steps")?)?,
                decode_u32("agent_usage_daily.chat_calls", row.try_get("chat_calls")?)?,
                decode_u32("agent_usage_daily.embed_calls", row.try_get("embed_calls")?)?,
                TokenTotals {
                    input_tokens: decode_u64(
                        "agent_usage_daily.input_tokens",
                        row.try_get("input_tokens")?,
                    )?,
                    output_tokens: decode_u64(
                        "agent_usage_daily.output_tokens",
                        row.try_get("output_tokens")?,
                    )?,
                },
                decode_u64(
                    "agent_usage_daily.step_input_tokens",
                    row.try_get("step_input_tokens")?,
                )?,
                decode_u64(
                    "agent_usage_daily.step_output_tokens",
                    row.try_get("step_output_tokens")?,
                )?,
            ),
        };

        let last_trace_row = sqlx::query(
            "SELECT input_tokens, output_tokens
             FROM step_traces
             WHERE agent_id = ?
               AND json_extract(result, '$.status') != 'reflection_parse_failed'
             ORDER BY step_id DESC
             LIMIT 1",
        )
        .bind(&agent_str)
        .fetch_optional(&mut *tx)
        .await?;

        let last_step_tokens = match last_trace_row {
            None => None,
            Some(row) => Some(TokenUsage {
                input_tokens: decode_u32("step_traces.input_tokens", row.try_get("input_tokens")?)?,
                output_tokens: decode_u32(
                    "step_traces.output_tokens",
                    row.try_get("output_tokens")?,
                )?,
            }),
        };

        let paused_by_budget = is_paused_by_budget_on(&mut tx, agent_id).await?;
        tx.commit().await?;

        let per_step_average = if steps_today == 0 {
            PerStepAverage::default()
        } else {
            let denom = f64::from(steps_today);
            PerStepAverage {
                input_tokens: step_input_today as f64 / denom,
                output_tokens: step_output_today as f64 / denom,
            }
        };

        let estimated_cost = pricing.map(|p| CostEstimate {
            this_hour: p.estimate_cost(
                tokens_this_hour.input_tokens,
                tokens_this_hour.output_tokens,
            ),
            today: p.estimate_cost(tokens_today.input_tokens, tokens_today.output_tokens),
            pricing: p,
        });

        Ok(UsageSummary {
            agent_id,
            as_of,
            window_start,
            window_resets_at,
            calls_this_hour,
            calls_remaining_this_hour: budgets.calls_per_hour.saturating_sub(calls_this_hour),
            embed_calls_this_hour,
            tokens_this_hour,
            calls_today,
            embed_calls_today,
            tokens_today,
            steps_today,
            per_step_average,
            last_step_tokens,
            budgets: *budgets,
            estimated_cost,
            paused_by_budget,
        })
    }

    async fn fetch_hourly_chat_calls(
        &self,
        agent_id: AgentId,
        hour_key: &str,
    ) -> Result<u32, BudgetError> {
        let current: Option<i64> = sqlx::query_scalar(
            "SELECT chat_calls FROM agent_usage_hourly WHERE agent_id = ? AND hour_start = ?",
        )
        .bind(agent_id.to_string())
        .bind(hour_key)
        .fetch_optional(&self.pool)
        .await?;
        match current {
            None => Ok(0),
            Some(v) => decode_u32("agent_usage_hourly.chat_calls", v),
        }
    }
}

fn validate_calls_per_hour(calls_per_hour: u32) -> Result<(), ValidationError> {
    if calls_per_hour == 0 {
        return Err(ValidationError::new(
            "budgets.calls_per_hour",
            "must be greater than 0",
        ));
    }
    Ok(())
}

fn format_rfc3339_utc(ts: OffsetDateTime) -> Result<String, BudgetError> {
    Ok(ts.to_offset(UtcOffset::UTC).format(&Rfc3339)?)
}

fn map_fk_error(err: sqlx::Error, agent_id: AgentId) -> BudgetError {
    if let Some(db) = err.as_database_error()
        && db.is_foreign_key_violation()
    {
        return BudgetError::AgentNotFound(agent_id);
    }
    BudgetError::Database(err)
}

fn decode_u32(field: &'static str, value: i64) -> Result<u32, BudgetError> {
    u32::try_from(value).map_err(|_| BudgetError::CorruptData {
        field,
        detail: format!("out-of-range u32: {value}"),
    })
}

fn decode_u64(field: &'static str, value: i64) -> Result<u64, BudgetError> {
    u64::try_from(value).map_err(|_| BudgetError::CorruptData {
        field,
        detail: format!("negative integer: {value}"),
    })
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::config::RuntimeConfig;
    use crate::identity::MemoryKeychain;
    use crate::store::tests::soul;

    fn utc(unix_secs: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(unix_secs).unwrap()
    }

    async fn setup_awake(store: &Store, keychain: &MemoryKeychain, n: u128) -> AgentId {
        let born = store
            .birth_agent(None, soul(n), keychain, &RuntimeConfig::default())
            .await
            .unwrap();
        let id = born.identity.agent_id;
        store
            .transition_agent(id, AgentState::Awake, TransitionReason::FirstWake, keychain)
            .await
            .unwrap();
        id
    }

    #[test]
    fn utc_hour_truncation_and_day_formatting() {
        // 2025-02-19T21:20:00Z
        let t = utc(1_740_000_000);
        let (start, resets) = utc_hour_bounds(t);
        assert_eq!(start.format(&Rfc3339).unwrap(), "2025-02-19T21:00:00Z");
        assert_eq!(resets.format(&Rfc3339).unwrap(), "2025-02-19T22:00:00Z");
        assert_eq!(format_utc_day(t), "2025-02-19");

        // Non-UTC offset converts to UTC before truncation.
        let plus3 = t.to_offset(UtcOffset::from_hms(3, 0, 0).unwrap());
        assert_eq!(truncate_to_utc_hour(plus3), start);
        assert_eq!(format_utc_day(plus3), "2025-02-19");
    }

    #[tokio::test]
    async fn reservation_enforces_exact_cap_and_survives_store_reopen() {
        let dir = std::env::temp_dir().join(format!("aworld-budget-reopen-{}", Uuid::now_v7()));
        let keychain = MemoryKeychain::default();
        let t0 = utc(1_740_000_000);

        let store = Store::open(&dir).await.unwrap();
        let id = setup_awake(&store, &keychain, 1).await;
        let budgets = store.budgets();

        assert!(matches!(
            budgets.try_reserve_chat_call(id, t0, 2).await.unwrap(),
            CallReservation::Allowed {
                calls_used: 1,
                calls_limit: 2,
                ..
            }
        ));
        budgets
            .record_chat_tokens(
                id,
                t0,
                TokenUsage {
                    input_tokens: 150,
                    output_tokens: 40,
                },
            )
            .await
            .unwrap();
        budgets.record_embed_call(id, t0).await.unwrap();
        store.close().await;

        // Reopen within the same UTC hour: counters must still be present, restart cannot reset!
        let reopened = Store::open(&dir).await.unwrap();
        let budgets2 = reopened.budgets();
        let t1 = t0 + Duration::minutes(10);

        assert!(matches!(
            budgets2.try_reserve_chat_call(id, t1, 2).await.unwrap(),
            CallReservation::Allowed {
                calls_used: 2,
                calls_limit: 2,
                ..
            }
        ));
        // Third call in the same hour is denied BEFORE calling any provider.
        assert!(matches!(
            budgets2.try_reserve_chat_call(id, t1, 2).await.unwrap(),
            CallReservation::Denied {
                calls_used: 2,
                calls_limit: 2,
                ..
            }
        ));

        let summary = budgets2
            .usage_summary_at(
                id,
                &Budgets {
                    calls_per_hour: 2,
                    ..Budgets::default()
                },
                None,
                t1,
            )
            .await
            .unwrap();
        assert_eq!(summary.calls_this_hour, 2);
        assert_eq!(summary.calls_remaining_this_hour, 0);
        assert_eq!(summary.embed_calls_this_hour, 1);
        assert_eq!(summary.tokens_today.input_tokens, 150);
        assert_eq!(summary.tokens_today.output_tokens, 40);

        // Next UTC hour allows new calls again.
        let t_next_hour = t0 + Duration::hours(1);
        assert!(matches!(
            budgets2
                .try_reserve_chat_call(id, t_next_hour, 2)
                .await
                .unwrap(),
            CallReservation::Allowed {
                calls_used: 1,
                calls_limit: 2,
                ..
            }
        ));

        reopened.close().await;
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn concurrent_reservations_cannot_share_a_slot() {
        let dir = std::env::temp_dir().join(format!("aworld-budget-concurrent-{}", Uuid::now_v7()));
        let store = Store::open(&dir).await.unwrap();
        let keychain = MemoryKeychain::default();
        let agent = setup_awake(&store, &keychain, 1).await;
        let other_agent = setup_awake(&store, &keychain, 2).await;
        let budgets = store.budgets();
        let now = utc(1_740_000_000);
        let (first, second, other) = tokio::join!(
            budgets.try_reserve_chat_call(agent, now, 1),
            budgets.try_reserve_chat_call(agent, now, 1),
            budgets.try_reserve_chat_call(other_agent, now, 1),
        );

        let first_allowed = matches!(first.unwrap(), CallReservation::Allowed { .. });
        let second_allowed = matches!(second.unwrap(), CallReservation::Allowed { .. });
        assert_ne!(first_allowed, second_allowed);
        assert!(matches!(other.unwrap(), CallReservation::Allowed { .. }));
        store.close().await;
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }

    #[tokio::test]
    async fn reset_resumes_budget_paused_but_never_user_paused() {
        let store = Store::open_in_memory().await.unwrap();
        let keychain = MemoryKeychain::default();
        let t0 = utc(1_740_000_000);

        let budget_agent = setup_awake(&store, &keychain, 1).await;
        let user_agent = setup_awake(&store, &keychain, 2).await;

        store
            .budgets()
            .pause_for_budget_exceeded(budget_agent, t0)
            .await
            .unwrap();
        store
            .transition_agent_at(
                user_agent,
                AgentState::Paused,
                TransitionReason::UserPause,
                t0,
                &keychain,
            )
            .await
            .unwrap();

        // Direct lifecycle guard rejects BudgetReset for a user-paused agent.
        assert!(matches!(
            store
                .transition_agent_at(
                    user_agent,
                    AgentState::Awake,
                    TransitionReason::BudgetReset,
                    t0 + Duration::hours(1),
                    &keychain,
                )
                .await,
            Err(LifecycleError::InvalidReason {
                from: AgentState::Paused,
                to: AgentState::Awake,
                reason: TransitionReason::BudgetReset,
            })
        ));

        // Still inside the same UTC hour: neither agent resumes.
        let same_hour = store
            .budgets()
            .reset_budget_windows(t0 + Duration::minutes(10), &keychain)
            .await
            .unwrap();
        assert!(same_hour.resumed.is_empty());
        assert_eq!(same_hour.still_in_window, vec![budget_agent]);
        assert_eq!(
            store.agent_state(budget_agent).await.unwrap(),
            Some(AgentState::Paused)
        );
        assert_eq!(
            store.agent_state(user_agent).await.unwrap(),
            Some(AgentState::Paused)
        );

        // Next UTC hour: budget_agent resumes, user_agent stays Paused.
        let next_hour = store
            .budgets()
            .reset_budget_windows(t0 + Duration::hours(1), &keychain)
            .await
            .unwrap();
        assert_eq!(next_hour.resumed, vec![budget_agent]);
        assert!(next_hour.still_in_window.is_empty());
        assert!(next_hour.failed.is_empty());
        assert_eq!(
            store.agent_state(budget_agent).await.unwrap(),
            Some(AgentState::Awake)
        );
        assert_eq!(
            store.agent_state(user_agent).await.unwrap(),
            Some(AgentState::Paused)
        );
    }

    #[tokio::test]
    async fn usage_summary_serializes_cleanly_and_computes_cost_estimates() {
        let store = Store::open_in_memory().await.unwrap();
        let keychain = MemoryKeychain::default();
        let t0 = utc(1_740_000_000);
        let id = setup_awake(&store, &keychain, 1).await;

        let budgets = Budgets::default();
        let pricing = TokenPricing {
            input_per_1k: 0.002,
            output_per_1k: 0.008,
        };

        store
            .budgets()
            .try_reserve_chat_call(id, t0, budgets.calls_per_hour)
            .await
            .unwrap();
        store
            .budgets()
            .record_chat_tokens(
                id,
                t0,
                TokenUsage {
                    input_tokens: 1_000,
                    output_tokens: 500,
                },
            )
            .await
            .unwrap();

        let summary = store
            .budgets()
            .usage_summary_at(id, &budgets, Some(pricing), t0)
            .await
            .unwrap();
        let est = summary.estimated_cost.expect("cost estimate present");
        let expected = 1.0 * 0.002 + 0.5 * 0.008; // 0.006
        assert!((est.this_hour - expected).abs() < 1e-12);
        assert!((est.today - expected).abs() < 1e-12);
        assert!(!summary.paused_by_budget);

        let json = serde_json::to_string(&summary).unwrap();
        let decoded: UsageSummary = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, summary);
    }
}
