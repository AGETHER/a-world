//! Durable inbox for direct messages delivered over A-LINK (docs/protocol/A_LINK_V1.md §5).
//!
//! A delivered message passes through two states on the device:
//!
//! 1. **Received**: [`MessageInbox::persist`] writes the inbox row and the inbound history row
//!    in one transaction. The link client confirms `received` to the server only after this
//!    commit, so the server deletes its copy only once the device holds one.
//! 2. **Processed**: the agent loop marks the message processed in the same transaction as the
//!    step intent that perceived it (AGENT_LIFECYCLE §2). The inbox text is cleared then; the
//!    message history keeps it.
//!
//! [`MessageInbox::pending`] returns received but unprocessed messages. The runner reads them
//! on every step, so a message whose step crashed, was aborted or was stopped by a budget or
//! provider pause is perceived again, also after a restart. Envelope IDs make redeliveries
//! from the server harmless.
//!
//! Technical approach adapted from Clockgrove's deduplicated perception inbox and recoverable
//! turn fibers (<https://github.com/clockgrove/clockgrove>, MIT, Copyright (c) 2026
//! Clockgrove). No Clockgrove code is included; see `research/IMPLEMENTATION_REPORT.md`.

use aworld_core::PublicKey;
use aworld_core::soul::AgentId;
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::agent_loop::IncomingMessage;
use crate::link::Delivered;
use crate::message_history::{MessageHistory, micros};
use crate::store::{Store, StoreError};

/// Most unprocessed messages given to one step; the rest wait for later steps. Matches the
/// prompt's limit of 64 incoming lines (AGENT_LIFECYCLE §3).
pub const PENDING_LIMIT: u32 = 64;

/// What [`MessageInbox::persist`] did with a delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Persisted {
    /// Stored for the first time.
    New,
    /// Already stored (a redelivery). Nothing changed.
    Duplicate,
    /// Not a direct message; nothing to keep.
    Ignored,
}

/// Handle for the inbox, sharing the store's pool.
#[derive(Debug, Clone)]
pub struct MessageInbox {
    pool: SqlitePool,
}

impl Store {
    /// Returns a [`MessageInbox`] handle sharing this store's connection pool.
    pub fn message_inbox(&self) -> MessageInbox {
        MessageInbox {
            pool: self.pool().clone(),
        }
    }
}

impl MessageInbox {
    /// Stores a delivered direct message for its local recipient, in the inbox (received,
    /// unprocessed) and in the message history, in one transaction.
    ///
    /// Fails with [`StoreError::Corrupt`] when no local agent has the recipient's public key.
    pub async fn persist(
        &self,
        delivered: &Delivered,
        at: OffsetDateTime,
    ) -> Result<Persisted, StoreError> {
        // Take the write lock up front, as the agent loop does, so the upgrade cannot fail.
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let agent: Option<String> =
            sqlx::query_scalar("SELECT agent_id FROM souls WHERE public_key = ?")
                .bind(&delivered.agent.0)
                .fetch_optional(&mut *tx)
                .await?;
        let agent: AgentId = agent
            .ok_or(StoreError::Corrupt("delivery for an unknown local agent"))?
            .parse()
            .map_err(|_| StoreError::Corrupt("souls.agent_id"))?;
        let Some(entry) = delivered.to_history_entry(agent, at) else {
            return Ok(Persisted::Ignored);
        };
        let inserted = sqlx::query(
            "INSERT INTO message_inbox (envelope_id, agent_id, sender, text, received_at_us)
             VALUES (?, ?, ?, ?, ?) ON CONFLICT(envelope_id, agent_id) DO NOTHING",
        )
        .bind(entry.id.to_string())
        .bind(agent.to_string())
        .bind(&entry.sender.0)
        .bind(&entry.text)
        .bind(micros(at)?)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if !inserted {
            return Ok(Persisted::Duplicate);
        }
        MessageHistory::record_on(&mut tx, &entry).await?;
        tx.commit().await?;
        Ok(Persisted::New)
    }

    /// `agent`'s received but unprocessed messages, oldest first, at most `limit`.
    pub async fn pending(
        &self,
        agent: AgentId,
        limit: u32,
    ) -> Result<Vec<IncomingMessage>, StoreError> {
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT envelope_id, sender, text FROM message_inbox
             WHERE agent_id = ? AND processed_at_us IS NULL
             ORDER BY received_at_us, envelope_id LIMIT ?",
        )
        .bind(agent.to_string())
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter()
            .map(|(id, sender, text)| {
                Ok(IncomingMessage {
                    from: PublicKey(sender),
                    text,
                    envelope_id: Some(
                        Uuid::parse_str(&id)
                            .map_err(|_| StoreError::Corrupt("message_inbox.envelope_id"))?,
                    ),
                })
            })
            .collect()
    }

    /// Reports the durable receipt state for one direct message.
    /// Returns `None` if it is absent, `Some(false)` if stored, and `Some(true)` if consumed.
    pub async fn is_consumed(&self, agent: AgentId, id: Uuid) -> Result<Option<bool>, StoreError> {
        let state = sqlx::query_scalar(
            "SELECT processed_at_us IS NOT NULL FROM message_inbox WHERE agent_id = ? AND envelope_id = ?",
        )
        .bind(agent.to_string())
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        Ok(state)
    }

    /// Number of `agent`'s received but unprocessed messages.
    pub async fn pending_count(&self, agent: AgentId) -> Result<u64, StoreError> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM message_inbox WHERE agent_id = ? AND processed_at_us IS NULL",
        )
        .bind(agent.to_string())
        .fetch_one(&self.pool)
        .await?;
        Ok(u64::try_from(count).unwrap_or(0))
    }

    /// Marks `ids` processed for `agent` and clears their inbox text. Already processed or
    /// unknown IDs are left alone. Returns the number of rows changed.
    pub(crate) async fn mark_processed_on(
        conn: &mut SqliteConnection,
        agent: AgentId,
        ids: &[Uuid],
        at: OffsetDateTime,
    ) -> Result<u64, StoreError> {
        let at = micros(at)?;
        let mut changed = 0;
        for id in ids {
            changed += sqlx::query(
                "UPDATE message_inbox SET processed_at_us = ?, text = ''
                 WHERE envelope_id = ? AND agent_id = ? AND processed_at_us IS NULL",
            )
            .bind(at)
            .bind(id.to_string())
            .bind(agent.to_string())
            .execute(&mut *conn)
            .await?
            .rows_affected();
        }
        Ok(changed)
    }
}

/// The link client's durable store for deliveries.
impl crate::link::DeliveryStore for MessageInbox {
    fn persist<'a>(&'a self, delivered: &'a Delivered) -> crate::link::PersistFuture<'a> {
        Box::pin(MessageInbox::persist(
            self,
            delivered,
            OffsetDateTime::now_utc(),
        ))
    }
}

#[cfg(test)]
mod tests;
