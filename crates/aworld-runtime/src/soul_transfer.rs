//! Local A-SOUL export and import (A_SOUL_SPEC §4).

use aworld_core::memory::Memory;
use aworld_core::soul::{AgentId, Identity, Meta, Motivation, Personality, Soul};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::lifecycle::{AgentState, LifecycleError, latest_state, record_event};
use crate::{MemoryStore, MemoryStoreError, RuntimeConfig, Store, StoreError};

/// Errors raised by local soul export or import.
#[derive(Debug, thiserror::Error)]
pub enum SoulTransferError {
    /// Soul or lifecycle persistence failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Memory persistence failed.
    #[error(transparent)]
    Memory(#[from] MemoryStoreError),
    /// The JSON was invalid or failed to serialize.
    #[error("invalid soul transfer JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A memory in the export belongs to a different agent.
    #[error("imported memory belongs to a different agent")]
    MemoryOwner,
    /// The runtime cannot register another local agent.
    #[error(transparent)]
    Lifecycle(#[from] LifecycleError),
}

impl From<sqlx::Error> for SoulTransferError {
    fn from(error: sqlx::Error) -> Self {
        StoreError::from(error).into()
    }
}

// The export adds the §4 memory array to the fields of a stored Soul. Use a
// closed type so only these fields can be serialized or accepted on import.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SoulExport {
    schema: String,
    identity: Identity,
    personality: Personality,
    motivation: Motivation,
    memory: Vec<Memory>,
    meta: Meta,
}

impl Store {
    /// Exports one consistent snapshot of the soul and its memories as soul.v1 JSON.
    /// The keychain is never opened by this operation.
    pub async fn export_soul(&self, id: AgentId) -> Result<String, SoulTransferError> {
        let mut tx = self.pool.begin().await?;
        let data: String = sqlx::query_scalar("SELECT data FROM souls WHERE agent_id = ?")
            .bind(id.to_string())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound(id))?;
        let Soul {
            schema,
            identity,
            personality,
            motivation,
            meta,
        } = serde_json::from_str(&data)?;
        let memory = MemoryStore::list_memories_on(&mut *tx, id, None).await?;
        tx.commit().await?;
        Ok(serde_json::to_string_pretty(&SoulExport {
            schema,
            identity,
            personality,
            motivation,
            memory,
            meta,
        })?)
    }

    /// Imports a soul and its memories atomically, preserving the identity and version.
    /// The imported soul starts Born. It can sign only if its matching key is already
    /// in the keychain. Startup reports a missing or mismatched key.
    pub async fn import_soul(
        &self,
        json: &str,
        config: &RuntimeConfig,
    ) -> Result<Soul, SoulTransferError> {
        let SoulExport {
            schema,
            identity,
            personality,
            motivation,
            memory,
            meta,
        } = serde_json::from_str(json)?;
        let soul = Soul {
            schema,
            identity,
            personality,
            motivation,
            meta,
        };
        let id = soul.identity.agent_id;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let duplicate: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM souls WHERE public_key = ?)")
                .bind(&soul.identity.public_key.0)
                .fetch_one(&mut *tx)
                .await?;
        if duplicate {
            return Err(StoreError::Duplicate {
                field: "public_key",
            }
            .into());
        }
        if latest_state(&mut tx, id).await?.is_some() {
            return Err(StoreError::Duplicate { field: "agent_id" }.into());
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM souls")
            .fetch_one(&mut *tx)
            .await?;
        if count >= i64::from(config.max_agents) {
            return Err(LifecycleError::AgentLimit {
                limit: config.max_agents,
            }
            .into());
        }
        soul.validate().map_err(StoreError::from)?;
        Self::write_validated_soul_on(&mut tx, &soul).await?;
        for memory in &memory {
            if memory.agent_id != id {
                return Err(SoulTransferError::MemoryOwner);
            }
            MemoryStore::insert_memory_on(&mut tx, memory).await?;
        }
        record_event(
            &mut tx,
            Some(id),
            AgentState::Born,
            OffsetDateTime::now_utc(),
            "soul_imported",
        )
        .await?;
        tx.commit().await?;
        Ok(soul)
    }
}
