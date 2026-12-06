//! Local startup recovery and the transaction boundary for step persistence.

use aworld_core::soul::{AgentId, Soul};
use sqlx::{Sqlite, SqliteConnection, Transaction};
use time::OffsetDateTime;

use crate::identity::{IdentityError, SecretStore, load_secret_key, verify_identity};
use crate::lifecycle::{
    AgentState, LifecycleError, TransitionReason, budget_reset_due_on, clear_birth_intent,
    current_state, record_event,
};
use crate::{RuntimeConfig, Store, StoreError};

/// Why an agent must remain stopped at startup.
#[derive(Debug, thiserror::Error)]
pub enum StartupBlock {
    /// The agent's persisted data could not be loaded.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The signing key could not be loaded.
    #[error(transparent)]
    Identity(#[from] IdentityError),
}

/// A local agent discovered at startup, including agents that could not be resumed.
#[derive(Debug)]
pub struct RecoveredAgent {
    /// Local agent identifier.
    pub id: AgentId,
    /// Last committed state, after applying the startup preference where possible.
    pub state: Option<AgentState>,
    /// The loaded soul, if available. Drafts do not have souls.
    pub soul: Option<Soul>,
    /// Error to surface to the owner. An agent with an error must stay stopped.
    pub blocked: Option<StartupBlock>,
}

impl RecoveredAgent {
    /// Whether the scheduler may start this agent locally.
    pub fn can_run(&self) -> bool {
        self.blocked.is_none() && self.state == Some(AgentState::Awake)
    }
}

/// Local startup results for the scheduler and UI.
#[derive(Debug, Default)]
pub struct StartupReport {
    /// All known local agents.
    pub agents: Vec<RecoveredAgent>,
    /// Keys left by interrupted births, retained for explicit owner action.
    pub orphaned_birth_keys: Vec<AgentId>,
    /// Pending births for which the keychain could not be checked.
    pub birth_key_check_errors: Vec<(AgentId, IdentityError)>,
}

impl Store {
    /// Opens the runtime database and recovers local agents before scheduling any work.
    /// A database-wide failure must stop startup. Per-agent failures are in the report.
    pub async fn open_for_startup(
        config: &RuntimeConfig,
        keychain: &dyn SecretStore,
    ) -> Result<(Self, StartupReport), StoreError> {
        let store = Self::open(&config.data_dir).await?;
        let report = store.recover_startup(config, keychain).await?;
        Ok((store, report))
    }

    /// Loads committed local state and checks pending births. Call before running loops.
    pub async fn recover_startup(
        &self,
        config: &RuntimeConfig,
        keychain: &dyn SecretStore,
    ) -> Result<StartupReport, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let check: String = sqlx::query_scalar("PRAGMA integrity_check(1)")
            .fetch_one(&mut *tx)
            .await?;
        if check != "ok" {
            return Err(StoreError::Corrupt("SQLite integrity check failed"));
        }

        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT agent_id FROM souls
             UNION SELECT agent_id FROM agent_lifecycle_events WHERE agent_id IS NOT NULL
             ORDER BY agent_id",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut report = StartupReport::default();
        for row in rows {
            let id = parse_id(&row)?;
            let mut agent = RecoveredAgent {
                id,
                state: None,
                soul: None,
                blocked: None,
            };
            if let Err(error) = load_agent(&mut tx, &mut agent, config, keychain).await {
                agent.blocked = Some(error);
            }
            report.agents.push(agent);
        }

        let pending: Vec<String> = sqlx::query_scalar(
            "WITH candidates AS (
                 SELECT agent_id FROM pending_births
                 UNION SELECT agent_id FROM agent_lifecycle_events WHERE state = 'draft'
             )
             SELECT agent_id FROM candidates
             WHERE NOT EXISTS (SELECT 1 FROM souls WHERE souls.agent_id = candidates.agent_id)
             ORDER BY agent_id",
        )
        .fetch_all(&mut *tx)
        .await?;
        for row in pending {
            let id = parse_id(&row)?;
            match load_secret_key(keychain, id) {
                Ok(_) | Err(IdentityError::Corrupt(_)) => {
                    tracing::warn!(agent_id = %id, "keychain entry from an interrupted birth was retained");
                    report.orphaned_birth_keys.push(id);
                }
                Err(IdentityError::Missing(_)) => clear_birth_intent(&mut tx, id).await?,
                Err(error) => report.birth_key_check_errors.push((id, error)),
            }
        }
        tx.commit().await?;
        Ok(report)
    }

    /// Begins the database write phase of a step for an Awake agent.
    ///
    /// The SQLite transaction is the in-progress boundary. Perform every local step write
    /// on it and publish in-memory changes only after commit. Dropping it or losing the
    /// process rolls back uncommitted writes. Keep reasoning and network I/O outside it.
    /// The caller must schedule only agents cleared by startup recovery.
    pub async fn begin_step(
        &self,
        id: AgentId,
    ) -> Result<Transaction<'static, Sqlite>, LifecycleError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if current_state(&mut tx, id).await? != Some(AgentState::Awake) {
            return Err(LifecycleError::StepNotAwake(id));
        }
        Ok(tx)
    }
}

fn parse_id(raw: &str) -> Result<AgentId, StoreError> {
    raw.parse()
        .map_err(|_| StoreError::Corrupt("invalid agent ID"))
}

async fn load_agent(
    conn: &mut SqliteConnection,
    agent: &mut RecoveredAgent,
    config: &RuntimeConfig,
    keychain: &dyn SecretStore,
) -> Result<(), StartupBlock> {
    let id = agent.id;
    let state = current_state(conn, id)
        .await?
        .ok_or(StoreError::NotFound(id))?;
    agent.state = Some(state);

    let row: Option<(String, String, i64)> =
        sqlx::query_as("SELECT data, public_key, soul_version FROM souls WHERE agent_id = ?")
            .bind(id.to_string())
            .fetch_optional(&mut *conn)
            .await
            .map_err(StoreError::from)?;
    let Some((data, public_key, version)) = row else {
        if state == AgentState::Draft {
            return Ok(());
        }
        if state == AgentState::Retired {
            let previous: Option<String> = sqlx::query_scalar(
                "SELECT state FROM agent_lifecycle_events WHERE agent_id = ?
                 ORDER BY sequence DESC LIMIT 1 OFFSET 1",
            )
            .bind(id.to_string())
            .fetch_optional(&mut *conn)
            .await
            .map_err(StoreError::from)?;
            if previous.as_deref() == Some(AgentState::Draft.as_str()) {
                return Ok(());
            }
        }
        return Err(StoreError::Corrupt("soul is missing for a born agent").into());
    };
    let soul: Soul = serde_json::from_str(&data).map_err(StoreError::from)?;
    soul.validate().map_err(StoreError::from)?;
    if soul.identity.agent_id != id
        || soul.identity.public_key.0 != public_key
        || Some(soul.meta.soul_version) != u64::try_from(version).ok()
        || state == AgentState::Draft
    {
        return Err(StoreError::Corrupt("soul disagrees with stored metadata").into());
    }
    let verified = verify_identity(keychain, id, &soul.identity.public_key);
    agent.soul = Some(soul);
    verified?;
    let now = OffsetDateTime::now_utc();
    let next = match state {
        AgentState::Awake if !config.resume_awake_on_startup => {
            Some((AgentState::Asleep, TransitionReason::AppClosed))
        }
        AgentState::Asleep
            if config.resume_awake_on_startup && slept_at_shutdown(conn, id).await? =>
        {
            Some((AgentState::Awake, TransitionReason::AppStarted))
        }
        AgentState::Paused
            if config.resume_awake_on_startup && budget_reset_due_on(conn, id, now).await? =>
        {
            Some((AgentState::Awake, TransitionReason::BudgetReset))
        }
        _ => None,
    };
    if let Some((next, reason)) = next {
        record_event(conn, Some(id), next, now, reason.as_str()).await?;
        agent.state = Some(next);
    }
    Ok(())
}

async fn slept_at_shutdown(conn: &mut SqliteConnection, id: AgentId) -> Result<bool, StoreError> {
    let recent: Vec<(String, String)> = sqlx::query_as(
        "SELECT state, reason FROM agent_lifecycle_events
         WHERE agent_id = ? ORDER BY sequence DESC LIMIT 2",
    )
    .bind(id.to_string())
    .fetch_all(conn)
    .await?;
    Ok(matches!(recent.as_slice(), [(_, reason), (previous, _)]
        if reason == TransitionReason::AppClosed.as_str() && previous == AgentState::Awake.as_str()))
}

#[cfg(test)]
mod tests;
