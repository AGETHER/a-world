//! Local lifecycle state and its persisted transition history (AGENT_LIFECYCLE §1).

use aworld_core::memory::{Memory, MemoryId, MemoryKind};
use aworld_core::soul::{AgentId, SOUL_SCHEMA, Soul};
use sqlx::{Sqlite, SqliteConnection, Transaction};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::budget::truncate_to_utc_hour;
use crate::config::RuntimeConfig;
use crate::identity::{self, IdentityError, SecretStore};
use crate::store::{Store, StoreError, rfc3339};
use crate::{MemoryStore, MemoryStoreError};

/// The local lifecycle state of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    /// Wizard in progress.
    Draft,
    /// Soul and key created.
    Born,
    /// Present and eligible to run the loop.
    Awake,
    /// Present with the loop stopped.
    Paused,
    /// Offline from the realm.
    Asleep,
    /// Frozen with a read-only soul.
    Retired,
    /// Terminal state after hard deletion.
    Deleted,
}

impl AgentState {
    /// Checks the allowed edges in AGENT_LIFECYCLE §1. Deleted is terminal.
    pub fn can_transition_to(self, next: Self) -> bool {
        !self.reasons_for(next).is_empty()
    }

    fn reasons_for(self, next: Self) -> &'static [TransitionReason] {
        use AgentState::*;
        use TransitionReason::*;
        match (self, next) {
            (Draft, Born) => &[WizardFinished],
            (Born, Awake) => &[FirstWake],
            (Awake, Paused) => &[UserPause, BudgetExceeded],
            (Paused, Awake) => &[UserResume, BudgetReset],
            (Awake | Paused, Asleep) => &[UserSleep, AppClosed, ConnectionLost],
            (Asleep, Awake) => &[UserWake, AppStarted],
            (Draft | Born | Awake | Paused | Asleep, Retired) => &[UserRetire],
            (Draft | Born | Awake | Paused | Asleep | Retired, Deleted) => &[UserDelete],
            _ => &[],
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Born => "born",
            Self::Awake => "awake",
            Self::Paused => "paused",
            Self::Asleep => "asleep",
            Self::Retired => "retired",
            Self::Deleted => "deleted",
        }
    }
}

/// Machine-readable cause of a transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionReason {
    /// The user finished the creation wizard.
    WizardFinished,
    /// The agent is waking for the first time.
    FirstWake,
    /// The user paused the agent.
    UserPause,
    /// The agent exhausted its budget.
    BudgetExceeded,
    /// The user resumed the agent.
    UserResume,
    /// The budget window reset.
    BudgetReset,
    /// The user put the agent to sleep.
    UserSleep,
    /// The app closed.
    AppClosed,
    /// The realm connection has been down for more than 60 seconds.
    ConnectionLost,
    /// The user woke a sleeping agent.
    UserWake,
    /// The app started and woke a sleeping agent.
    AppStarted,
    /// The user retired the agent.
    UserRetire,
    /// The user confirmed deletion.
    UserDelete,
}

impl TransitionReason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::WizardFinished => "wizard_finished",
            Self::FirstWake => "first_wake",
            Self::UserPause => "user_pause",
            Self::BudgetExceeded => "budget_exceeded",
            Self::UserResume => "user_resume",
            Self::BudgetReset => "budget_reset",
            Self::UserSleep => "user_sleep",
            Self::AppClosed => "app_closed",
            Self::ConnectionLost => "connection_lost",
            Self::UserWake => "user_wake",
            Self::AppStarted => "app_started",
            Self::UserRetire => "user_retire",
            Self::UserDelete => "user_delete",
        }
    }
}

/// Errors raised by local lifecycle operations.
#[derive(Debug, thiserror::Error)]
pub enum LifecycleError {
    /// The lifecycle table has no edge for the requested state pair.
    #[error("illegal lifecycle transition from {from:?} to {to:?}")]
    IllegalTransition {
        /// Current state.
        from: AgentState,
        /// Requested state.
        to: AgentState,
    },
    /// The trigger is invalid for this edge.
    #[error("reason {reason:?} cannot trigger the transition from {from:?} to {to:?}")]
    InvalidReason {
        /// Current state.
        from: AgentState,
        /// Requested state.
        to: AgentState,
        /// Supplied trigger.
        reason: TransitionReason,
    },
    /// The configured maximum number of local souls has been reached.
    #[error("device agent limit reached ({limit})")]
    AgentLimit {
        /// Configured limit.
        limit: u32,
    },
    /// Startup cleared an interrupted birth reservation before its write began.
    #[error("birth reservation was cleared during startup; retry birth")]
    BirthInterrupted,
    /// An agent must be Awake to persist a step.
    #[error("agent {0} is not awake")]
    StepNotAwake(AgentId),
    /// Birth also needs wizard data and must use the birth API.
    #[error("use the birth operation to finish the wizard")]
    BirthRequired,
    /// The local store operation failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The birth episode could not be stored.
    #[error(transparent)]
    Memory(#[from] MemoryStoreError),
    /// The agent identity operation failed.
    #[error(transparent)]
    Identity(#[from] IdentityError),
    /// The operation failed and the compensating keychain operation also failed.
    #[error("{operation}; keychain recovery also failed: {recovery}")]
    KeychainRecovery {
        /// Original failure.
        operation: Box<LifecycleError>,
        /// Failure to undo the keychain change.
        recovery: IdentityError,
    },
}

impl From<sqlx::Error> for LifecycleError {
    fn from(error: sqlx::Error) -> Self {
        StoreError::from(error).into()
    }
}

fn parse_state(value: &str) -> Result<AgentState, StoreError> {
    match value {
        "draft" => Ok(AgentState::Draft),
        "born" => Ok(AgentState::Born),
        "awake" => Ok(AgentState::Awake),
        "paused" => Ok(AgentState::Paused),
        "asleep" => Ok(AgentState::Asleep),
        "retired" => Ok(AgentState::Retired),
        _ => Err(sqlx::Error::Protocol(format!("invalid linked lifecycle state: {value}")).into()),
    }
}

pub(crate) async fn latest_state(
    conn: &mut SqliteConnection,
    id: AgentId,
) -> Result<Option<AgentState>, StoreError> {
    let state: Option<String> = sqlx::query_scalar(
        "SELECT state FROM agent_lifecycle_events WHERE agent_id = ? ORDER BY sequence DESC LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_optional(conn)
    .await?;
    state.as_deref().map(parse_state).transpose()
}

pub(crate) async fn latest_state_event(
    conn: &mut SqliteConnection,
    id: AgentId,
) -> Result<Option<(AgentState, String, OffsetDateTime)>, StoreError> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT state, reason, occurred_at FROM agent_lifecycle_events WHERE agent_id = ? ORDER BY sequence DESC LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_optional(conn)
    .await?;
    match row {
        None => Ok(None),
        Some((state_str, reason, occurred_str)) => {
            let state = parse_state(&state_str)?;
            let occurred_at = OffsetDateTime::parse(&occurred_str, &Rfc3339).map_err(|_| {
                sqlx::Error::Protocol(format!("invalid lifecycle timestamp: {occurred_str}"))
            })?;
            Ok(Some((state, reason, occurred_at)))
        }
    }
}

pub(crate) async fn is_paused_by_budget_on(
    conn: &mut SqliteConnection,
    id: AgentId,
) -> Result<bool, StoreError> {
    Ok(matches!(
        latest_state_event(conn, id).await?,
        Some((AgentState::Paused, reason, _)) if reason == TransitionReason::BudgetExceeded.as_str()
    ))
}

pub(crate) async fn budget_reset_due_on(
    conn: &mut SqliteConnection,
    id: AgentId,
    now: OffsetDateTime,
) -> Result<bool, StoreError> {
    Ok(matches!(
        latest_state_event(conn, id).await?,
        Some((AgentState::Paused, reason, paused_at))
            if reason == TransitionReason::BudgetExceeded.as_str()
                && truncate_to_utc_hour(now) > truncate_to_utc_hour(paused_at)
    ))
}

pub(crate) async fn current_state(
    conn: &mut SqliteConnection,
    id: AgentId,
) -> Result<Option<AgentState>, StoreError> {
    if let Some(state) = latest_state(conn, id).await? {
        return Ok(Some(state));
    }
    // Souls created by the pre-lifecycle store have already been born.
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM souls WHERE agent_id = ?)")
        .bind(id.to_string())
        .fetch_one(conn)
        .await?;
    Ok(exists.then_some(AgentState::Born))
}

pub(crate) async fn record_event(
    conn: &mut SqliteConnection,
    id: Option<AgentId>,
    state: AgentState,
    at: OffsetDateTime,
    reason: &str,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO agent_lifecycle_events (agent_id, state, occurred_at, reason) VALUES (?, ?, ?, ?)",
    )
    .bind(id.map(|id| id.to_string()))
    .bind(state.as_str())
    .bind(rfc3339(at)?)
    .bind(reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// Validates and records `Awake -> Paused` with `TransitionReason::BudgetExceeded` on an open
/// write transaction (used inside `Store::begin_step` and `BudgetStore`).
pub(crate) async fn record_budget_pause_on(
    tx: &mut Transaction<'_, Sqlite>,
    id: AgentId,
    at: OffsetDateTime,
) -> Result<(), LifecycleError> {
    let from = current_state(&mut *tx, id)
        .await?
        .ok_or(StoreError::NotFound(id))?;
    let to = AgentState::Paused;
    let reason = TransitionReason::BudgetExceeded;
    check_transition(from, to)?;
    if !from.reasons_for(to).contains(&reason) {
        return Err(LifecycleError::InvalidReason { from, to, reason });
    }
    record_event(&mut *tx, Some(id), to, at, reason.as_str()).await?;
    Ok(())
}

/// Records the provider pause and its secret-free error classes inside the step transaction.
///
/// The reason is free text (error classes, e.g. `provider_failure: timeout`), but the transition
/// itself is checked like every other one: only an Awake agent can be paused this way.
pub(crate) async fn record_provider_pause_on(
    tx: &mut Transaction<'_, Sqlite>,
    id: AgentId,
    at: OffsetDateTime,
    reason: &str,
) -> Result<(), LifecycleError> {
    let from = current_state(&mut *tx, id)
        .await?
        .ok_or(StoreError::NotFound(id))?;
    check_transition(from, AgentState::Paused)?;
    if reason.trim().is_empty() {
        return Err(StoreError::Corrupt("provider pause needs a reason").into());
    }
    record_event(tx, Some(id), AgentState::Paused, at, reason).await?;
    Ok(())
}

fn check_transition(from: AgentState, to: AgentState) -> Result<(), LifecycleError> {
    if from.can_transition_to(to) {
        Ok(())
    } else {
        Err(LifecycleError::IllegalTransition { from, to })
    }
}

impl Store {
    /// Registers an in-progress wizard draft. The wizard owns the draft's contents.
    pub async fn create_draft(&self) -> Result<AgentId, StoreError> {
        let id = AgentId::new();
        let mut conn = self.pool.acquire().await?;
        record_event(
            &mut conn,
            Some(id),
            AgentState::Draft,
            OffsetDateTime::now_utc(),
            "wizard_started",
        )
        .await?;
        Ok(id)
    }

    /// Returns the persisted state. Hard-deleted agents have no linked state.
    pub async fn agent_state(&self, id: AgentId) -> Result<Option<AgentState>, StoreError> {
        let mut tx = self.pool.begin().await?;
        let state = current_state(&mut tx, id).await?;
        tx.commit().await?;
        Ok(state)
    }

    /// Returns the latest linked lifecycle state, its reason, and when it occurred.
    /// Agents without lifecycle events have no snapshot.
    pub async fn agent_state_event(
        &self,
        id: AgentId,
    ) -> Result<Option<(AgentState, String, OffsetDateTime)>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        latest_state_event(&mut conn, id).await
    }

    /// Finishes a registered or in-memory wizard draft. Birth sets the managed identity,
    /// schema, timestamps and version on the returned soul. When `draft` is `None`,
    /// the wizard has kept its draft in memory and birth assigns a new agent ID.
    pub async fn birth_agent(
        &self,
        draft: Option<AgentId>,
        mut soul: Soul,
        keychain: &dyn SecretStore,
        config: &RuntimeConfig,
    ) -> Result<Soul, LifecycleError> {
        let id = draft.unwrap_or_default();
        sqlx::query("INSERT OR IGNORE INTO pending_births (agent_id) VALUES (?)")
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;

        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let reserved: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pending_births WHERE agent_id = ?)")
                .bind(id.to_string())
                .fetch_one(&mut *tx)
                .await?;
        if !reserved {
            return Err(LifecycleError::BirthInterrupted);
        }
        let from = if draft.is_some() {
            current_state(&mut tx, id)
                .await?
                .ok_or(StoreError::NotFound(id))?
        } else {
            AgentState::Draft
        };
        check_transition(from, AgentState::Born)?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM souls")
            .fetch_one(&mut *tx)
            .await?;
        if count >= i64::from(config.max_agents) {
            return Err(LifecycleError::AgentLimit {
                limit: config.max_agents,
            });
        }

        let at = now_utc_micros();
        soul.identity.public_key = identity::create_identity(keychain, id)?;
        soul.identity.agent_id = id;
        soul.identity.born_at = at;
        soul.schema = SOUL_SCHEMA.to_owned();
        soul.meta.soul_version = 1;
        soul.meta.created_at = at;
        soul.meta.updated_at = at;
        let result = async {
            Self::insert_soul_on(&mut tx, &soul).await?;
            write_birth_memory(&mut tx, &soul).await?;
            record_event(
                &mut tx,
                Some(id),
                AgentState::Born,
                at,
                TransitionReason::WizardFinished.as_str(),
            )
            .await?;
            clear_birth_intent(&mut tx, id).await?;
            tx.commit().await?;
            Ok::<(), LifecycleError>(())
        }
        .await;
        if let Err(operation) = result {
            return Err(with_recovery(
                operation,
                identity::delete_identity(keychain, id),
            ));
        }
        Ok(soul)
    }

    /// Applies a local state transition at the current UTC time. The caller handles realm and
    /// scheduling effects. A request to delete represents a confirmed user deletion.
    pub async fn transition_agent(
        &self,
        id: AgentId,
        to: AgentState,
        reason: TransitionReason,
        keychain: &dyn SecretStore,
    ) -> Result<AgentState, LifecycleError> {
        self.transition_agent_at(id, to, reason, OffsetDateTime::now_utc(), keychain)
            .await
    }

    /// Applies a local state transition using an explicit timestamp (e.g. from a controllable
    /// [`crate::Clock`]).
    pub(crate) async fn transition_agent_at(
        &self,
        id: AgentId,
        to: AgentState,
        reason: TransitionReason,
        at: OffsetDateTime,
        keychain: &dyn SecretStore,
    ) -> Result<AgentState, LifecycleError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let from = current_state(&mut tx, id)
            .await?
            .ok_or(StoreError::NotFound(id))?;
        check_transition(from, to)?;
        if !from.reasons_for(to).contains(&reason) {
            return Err(LifecycleError::InvalidReason { from, to, reason });
        }
        if from == AgentState::Paused
            && to == AgentState::Awake
            && reason == TransitionReason::BudgetReset
            && !budget_reset_due_on(&mut tx, id, at).await?
        {
            return Err(LifecycleError::InvalidReason { from, to, reason });
        }
        if to == AgentState::Born {
            return Err(LifecycleError::BirthRequired);
        }
        if to == AgentState::Awake {
            let data: String =
                sqlx::query_scalar("SELECT public_key FROM souls WHERE agent_id = ?")
                    .bind(id.to_string())
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(StoreError::NotFound(id))?;
            identity::verify_identity(keychain, id, &aworld_core::soul::PublicKey(data))?;
        }
        if to != AgentState::Deleted {
            record_event(&mut tx, Some(id), to, at, reason.as_str()).await?;
            tx.commit().await?;
            return Ok(to);
        }

        // Trace, message history and inbox rows are deleted explicitly here (and also cascade on
        // soul delete). Soul deletion cascades to usage, memories, their source index and
        // relationships.
        for query in [
            "DELETE FROM step_traces WHERE agent_id = ?",
            "DELETE FROM message_history WHERE agent_id = ?",
            "DELETE FROM message_inbox WHERE agent_id = ?",
            "DELETE FROM agent_lifecycle_events WHERE agent_id = ?",
            "DELETE FROM souls WHERE agent_id = ?",
        ] {
            sqlx::query(query)
                .bind(id.to_string())
                .execute(&mut *tx)
                .await?;
        }
        clear_birth_intent(&mut tx, id).await?;
        record_event(&mut tx, None, to, at, reason.as_str()).await?;

        let account = identity::key_account(id);
        let mut previous = keychain.get(&account).map_err(IdentityError::from)?;
        let result = async {
            identity::delete_identity(keychain, id)?;
            tx.commit().await?;
            Ok::<(), LifecycleError>(())
        }
        .await;
        if let Some(secret) = previous.as_mut() {
            let result = result.map_err(|operation| {
                with_recovery(
                    operation,
                    keychain.set(&account, secret).map_err(IdentityError::from),
                )
            });
            secret.fill(0);
            result?;
        } else {
            result?;
        }
        Ok(to)
    }
}

/// Current UTC time cut to whole microseconds.
///
/// `born_at` is public and the registry stores it in PostgreSQL `timestamptz`, which keeps
/// microseconds. Cutting it at birth makes the local value equal the value the server returns.
fn now_utc_micros() -> OffsetDateTime {
    let now = OffsetDateTime::now_utc();
    now.replace_nanosecond(now.nanosecond() / 1_000 * 1_000)
        .unwrap_or(now)
}

pub(crate) async fn clear_birth_intent(
    conn: &mut SqliteConnection,
    id: AgentId,
) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM pending_births WHERE agent_id = ?")
        .bind(id.to_string())
        .execute(conn)
        .await?;
    Ok(())
}

fn with_recovery(
    operation: LifecycleError,
    recovery: Result<impl Sized, IdentityError>,
) -> LifecycleError {
    match recovery {
        Ok(_) => operation,
        Err(recovery) => LifecycleError::KeychainRecovery {
            operation: Box::new(operation),
            recovery,
        },
    }
}

async fn write_birth_memory(
    tx: &mut Transaction<'_, Sqlite>,
    soul: &Soul,
) -> Result<(), MemoryStoreError> {
    MemoryStore::insert_memory_on(
        tx,
        &Memory {
            id: MemoryId::new(),
            agent_id: soul.identity.agent_id,
            kind: MemoryKind::Episode,
            content: "I was born.".to_owned(),
            embedding: None,
            importance: 10,
            created_at: soul.identity.born_at,
            last_accessed_at: None,
            subjects: vec![],
            source_ids: vec![],
        },
    )
    .await
}

#[cfg(test)]
mod tests;
