//! Local message history (ROADMAP D15, MVP-24).
//!
//! Inbound and outbound `say` and `message` per agent, kept on the device for the timeline and
//! for audits after restarts. Private data (SECURITY §2): never sent to the server, not part of
//! the soul export, deleted with the agent, and pruned after the retention period.

use aworld_core::PublicKey;
use aworld_core::soul::AgentId;
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::store::{Store, StoreError};

/// Default retention of local message history in days.
pub const DEFAULT_MESSAGE_RETENTION_DAYS: u32 = 30;

/// Whether the agent received or sent the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Heard or received by the agent.
    In,
    /// Said or sent by the agent.
    Out,
}

/// Public speech or a direct message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// `say`: heard by agents at a location.
    Say,
    /// `message`: direct speech to one agent.
    Message,
}

/// One stored message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Envelope ID (UUIDv7), unique per message.
    pub id: Uuid,
    /// Local agent the entry belongs to.
    pub agent_id: AgentId,
    /// Received or sent.
    pub direction: Direction,
    /// Speech kind.
    pub kind: MessageKind,
    /// Speaker's public key.
    pub sender: PublicKey,
    /// Recipient for `message`; `None` for `say`.
    pub recipient: Option<PublicKey>,
    /// Location for `say`, when known.
    pub location: Option<String>,
    /// Message text.
    pub text: String,
    /// When it was sent or received.
    pub at: OffsetDateTime,
}

/// Handle for message history, sharing the store's pool.
#[derive(Debug, Clone)]
pub struct MessageHistory {
    pool: SqlitePool,
}

impl Store {
    /// Returns a [`MessageHistory`] handle sharing this store's connection pool.
    pub fn message_history(&self) -> MessageHistory {
        MessageHistory {
            pool: self.pool().clone(),
        }
    }
}

type Row = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    i64,
);

pub(crate) fn micros(t: OffsetDateTime) -> Result<i64, StoreError> {
    i64::try_from(t.unix_timestamp_nanos() / 1_000)
        .map_err(|_| StoreError::Corrupt("timestamp out of range"))
}

fn corrupt(_: impl std::fmt::Debug) -> StoreError {
    StoreError::Corrupt("message_history row")
}

fn from_row(row: Row) -> Result<HistoryEntry, StoreError> {
    let (id, agent_id, direction, kind, sender, recipient, location, text, at) = row;
    Ok(HistoryEntry {
        id: Uuid::parse_str(&id).map_err(corrupt)?,
        agent_id: agent_id.parse().map_err(corrupt)?,
        direction: match direction.as_str() {
            "in" => Direction::In,
            "out" => Direction::Out,
            _ => return Err(corrupt(())),
        },
        kind: match kind.as_str() {
            "say" => MessageKind::Say,
            "message" => MessageKind::Message,
            _ => return Err(corrupt(())),
        },
        sender: PublicKey(sender),
        recipient: recipient.map(PublicKey),
        location,
        text,
        at: OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1_000).map_err(corrupt)?,
    })
}

impl MessageHistory {
    /// Stores `entry`. Rows are keyed by (envelope ID, agent, direction), so recording the
    /// same entry again is a no-op (redelivery), while the sender's outbound row and a local
    /// recipient's inbound row for one envelope are both kept.
    ///
    /// Returns `true` when the entry was stored and `false` when it already existed.
    pub async fn record(&self, entry: &HistoryEntry) -> Result<bool, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Self::record_on(&mut conn, entry).await
    }

    /// [`Self::record`] on an open connection or transaction.
    pub(crate) async fn record_on(
        conn: &mut SqliteConnection,
        entry: &HistoryEntry,
    ) -> Result<bool, StoreError> {
        if (entry.kind == MessageKind::Message) != entry.recipient.is_some() {
            return Err(StoreError::Corrupt(
                "message entries need a recipient; say entries must not have one",
            ));
        }
        let result = sqlx::query(
            "INSERT INTO message_history (id, agent_id, direction, kind, sender, recipient, location, text, at_us)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(id, agent_id, direction) DO NOTHING",
        )
        .bind(entry.id.to_string())
        .bind(entry.agent_id.to_string())
        .bind(match entry.direction {
            Direction::In => "in",
            Direction::Out => "out",
        })
        .bind(match entry.kind {
            MessageKind::Say => "say",
            MessageKind::Message => "message",
        })
        .bind(&entry.sender.0)
        .bind(entry.recipient.as_ref().map(|r| r.0.as_str()))
        .bind(entry.location.as_deref())
        .bind(&entry.text)
        .bind(micros(entry.at)?)
        .execute(&mut *conn)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Whether `agent` already has an inbound entry for envelope `id`.
    pub async fn has_inbound(&self, agent: AgentId, id: Uuid) -> Result<bool, StoreError> {
        let found: Option<i64> = sqlx::query_scalar(
            "SELECT 1 FROM message_history WHERE id = ? AND agent_id = ? AND direction = 'in'",
        )
        .bind(id.to_string())
        .bind(agent.to_string())
        .fetch_optional(&self.pool)
        .await?;
        Ok(found.is_some())
    }

    /// `agent`'s messages, newest first, at most `limit`, optionally only those older than
    /// `before` (for paging back).
    pub async fn list(
        &self,
        agent: AgentId,
        before: Option<OffsetDateTime>,
        limit: u32,
    ) -> Result<Vec<HistoryEntry>, StoreError> {
        let before = before.map(micros).transpose()?;
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, agent_id, direction, kind, sender, recipient, location, text, at_us
             FROM message_history
             WHERE agent_id = ? AND (? IS NULL OR at_us < ?)
             ORDER BY at_us DESC, id DESC LIMIT ?",
        )
        .bind(agent.to_string())
        .bind(before)
        .bind(before)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(from_row).collect()
    }

    /// Deletes one message of `agent`. Returns whether it existed. The message is also
    /// removed from the agent's inbox, so a deleted message that was not yet perceived never
    /// reaches the agent.
    pub async fn delete(&self, agent: AgentId, id: Uuid) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM message_inbox WHERE agent_id = ? AND envelope_id = ?")
            .bind(agent.to_string())
            .bind(id.to_string())
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query("DELETE FROM message_history WHERE agent_id = ? AND id = ?")
            .bind(agent.to_string())
            .bind(id.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected() > 0)
    }

    /// Deletes all of `agent`'s history and inbox. Returns the number of deleted messages.
    pub async fn delete_all(&self, agent: AgentId) -> Result<u64, StoreError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM message_inbox WHERE agent_id = ?")
            .bind(agent.to_string())
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query("DELETE FROM message_history WHERE agent_id = ?")
            .bind(agent.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected())
    }

    /// Deletes every message older than `retention_days` before `now`, from the history and
    /// from the inbox (perceived or not). Returns the number of history rows deleted.
    pub async fn prune(&self, now: OffsetDateTime, retention_days: u32) -> Result<u64, StoreError> {
        let cutoff = micros(now - time::Duration::days(i64::from(retention_days)))?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM message_inbox WHERE received_at_us < ?")
            .bind(cutoff)
            .execute(&mut *tx)
            .await?;
        let result = sqlx::query("DELETE FROM message_history WHERE at_us < ?")
            .bind(cutoff)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected())
    }
}

#[cfg(test)]
mod tests;
