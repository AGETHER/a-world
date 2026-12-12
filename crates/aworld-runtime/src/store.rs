//! Local SQLite store (docs/ARCHITECTURE.md §7). Private data; never leaves the device.
//!
//! The database lives at `<data_dir>/aworld.db`, runs in WAL mode, and applies embedded
//! migrations on open. This module currently persists souls (MVP-06); memories, traces and
//! message history follow in later tasks.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use aworld_core::ValidationError;
use aworld_core::soul::{AgentId, Soul};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqliteConnection, SqlitePool};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::lifecycle::{AgentState, latest_state};

/// File name of the database inside the data directory.
pub const DB_FILE: &str = "aworld.db";

pub(crate) static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Errors from the local store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite or a stored agent record failed an integrity check.
    #[error("local database integrity error: {0}")]
    Corrupt(&'static str),
    /// The data directory could not be created.
    #[error("cannot create data directory {path}: {source}")]
    Io {
        /// Directory path.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// SQLite error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A migration failed.
    #[error("database migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    /// Stored JSON could not be (de)serialized.
    #[error("stored soul is not valid soul.v1 JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A timestamp could not be formatted.
    #[error("cannot format timestamp: {0}")]
    Time(#[from] time::error::Format),
    /// The soul failed validation.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Another soul already uses this value.
    #[error("another agent already has this {field}")]
    Duplicate {
        /// `agent_id` or `public_key`.
        field: &'static str,
    },
    /// No soul with this ID.
    #[error("agent {0} not found")]
    NotFound(AgentId),
    /// The agent is retired and its soul is read-only.
    #[error("agent {0} is retired and read-only")]
    ReadOnly(AgentId),
    /// A lifecycle-managed agent must use the lifecycle API to add or remove its soul.
    #[error("use the lifecycle API to add or remove the soul of agent {0}")]
    LifecycleManaged(AgentId),
    /// The soul was changed since it was read.
    #[error(
        "agent {agent_id} was modified concurrently (expected version {expected}, found {found})"
    )]
    Conflict {
        /// Agent.
        agent_id: AgentId,
        /// Version the caller read.
        expected: u64,
        /// Version in the database.
        found: u64,
    },
}

/// Handle to the local SQLite database.
#[derive(Debug, Clone)]
pub struct Store {
    pub(crate) pool: SqlitePool,
}

pub(crate) fn rfc3339(t: OffsetDateTime) -> Result<String, StoreError> {
    Ok(t.format(&Rfc3339)?)
}

fn version_i64(v: u64) -> Result<i64, StoreError> {
    i64::try_from(v).map_err(|_| ValidationError::new("meta.soul_version", "too large").into())
}

fn map_unique(err: sqlx::Error) -> StoreError {
    if let Some(db) = err.as_database_error()
        && db.is_unique_violation()
    {
        let field = if db.message().contains("public_key") {
            "public_key"
        } else {
            "agent_id"
        };
        return StoreError::Duplicate { field };
    }
    StoreError::Database(err)
}

impl Store {
    /// Opens (or creates) `<data_dir>/aworld.db` and applies migrations.
    pub async fn open(data_dir: &Path) -> Result<Self, StoreError> {
        tokio::fs::create_dir_all(data_dir)
            .await
            .map_err(|source| StoreError::Io {
                path: data_dir.to_path_buf(),
                source,
            })?;
        let options = SqliteConnectOptions::new()
            .filename(data_dir.join(DB_FILE))
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .pragma("secure_delete", "ON");
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        Self::migrate(pool).await
    }

    /// Opens a private in-memory database (tests and the offline sandbox).
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?
            .foreign_keys(true)
            .pragma("secure_delete", "ON");
        // One connection: each in-memory connection would otherwise be its own database.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await?;
        Self::migrate(pool).await
    }

    async fn migrate(pool: SqlitePool) -> Result<Self, StoreError> {
        MIGRATOR.run(&pool).await?;
        Ok(Self { pool })
    }

    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Closes all connections.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    /// Inserts a new soul. It must be valid and have `meta.soul_version == 1`.
    /// Use the lifecycle birth API for newly created agents.
    pub async fn insert_soul(&self, soul: &Soul) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let id = soul.identity.agent_id;
        if latest_state(&mut tx, id).await?.is_some() {
            return Err(StoreError::LifecycleManaged(id));
        }
        Self::insert_soul_on(&mut tx, soul).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn insert_soul_on(
        conn: &mut SqliteConnection,
        soul: &Soul,
    ) -> Result<(), StoreError> {
        soul.validate()?;
        if soul.meta.soul_version != 1 {
            return Err(
                ValidationError::new("meta.soul_version", "a new soul must start at 1").into(),
            );
        }
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM souls WHERE agent_id = ?)")
                .bind(soul.identity.agent_id.to_string())
                .fetch_one(&mut *conn)
                .await?;
        if exists {
            return Err(StoreError::Duplicate { field: "agent_id" });
        }
        Self::write_validated_soul_on(conn, soul).await
    }

    pub(crate) async fn write_validated_soul_on(
        conn: &mut SqliteConnection,
        soul: &Soul,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO souls (agent_id, public_key, name, schema, soul_version, data, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(soul.identity.agent_id.to_string())
        .bind(&soul.identity.public_key.0)
        .bind(&soul.identity.name)
        .bind(&soul.schema)
        .bind(version_i64(soul.meta.soul_version)?)
        .bind(serde_json::to_string(soul)?)
        .bind(rfc3339(soul.meta.created_at)?)
        .bind(rfc3339(soul.meta.updated_at)?)
        .execute(conn)
        .await
        .map_err(map_unique)?;
        Ok(())
    }

    /// Returns the soul with this ID, if any.
    pub async fn get_soul(&self, id: AgentId) -> Result<Option<Soul>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Self::get_soul_on(&mut conn, id).await
    }

    pub(crate) async fn get_soul_on(
        conn: &mut SqliteConnection,
        id: AgentId,
    ) -> Result<Option<Soul>, StoreError> {
        let row = sqlx::query("SELECT data FROM souls WHERE agent_id = ?")
            .bind(id.to_string())
            .fetch_optional(conn)
            .await?;
        match row {
            Some(row) => Ok(Some(serde_json::from_str(row.try_get::<&str, _>("data")?)?)),
            None => Ok(None),
        }
    }

    /// Returns all souls, oldest first.
    pub async fn list_souls(&self) -> Result<Vec<Soul>, StoreError> {
        let rows = sqlx::query("SELECT data FROM souls ORDER BY created_at, agent_id")
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|row| Ok(serde_json::from_str(row.try_get::<&str, _>("data")?)?))
            .collect()
    }

    /// Saves an edited soul. Increments `meta.soul_version`, sets `meta.updated_at`, and
    /// fails with [`StoreError::Conflict`] if the stored version is not the one in `soul`.
    /// `agent_id`, `public_key` and `born_at` are immutable.
    pub async fn update_soul(&self, soul: &mut Soul) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let next = Self::update_soul_on(&mut tx, soul).await?;
        tx.commit().await?;
        *soul = next;
        Ok(())
    }

    pub(crate) async fn update_soul_on(
        conn: &mut SqliteConnection,
        soul: &Soul,
    ) -> Result<Soul, StoreError> {
        Self::update_soul_on_at(conn, soul, OffsetDateTime::now_utc()).await
    }

    pub(crate) async fn update_soul_on_at(
        conn: &mut SqliteConnection,
        soul: &Soul,
        updated_at: OffsetDateTime,
    ) -> Result<Soul, StoreError> {
        soul.validate()?;
        let id = soul.identity.agent_id;
        if latest_state(conn, id).await? == Some(AgentState::Retired) {
            return Err(StoreError::ReadOnly(id));
        }
        let row = sqlx::query("SELECT soul_version, data FROM souls WHERE agent_id = ?")
            .bind(id.to_string())
            .fetch_optional(&mut *conn)
            .await?
            .ok_or(StoreError::NotFound(id))?;
        let found = u64::try_from(row.try_get::<i64, _>("soul_version")?).unwrap_or(0);
        let stored: Soul = serde_json::from_str(row.try_get::<&str, _>("data")?)?;
        if found != soul.meta.soul_version {
            return Err(StoreError::Conflict {
                agent_id: id,
                expected: soul.meta.soul_version,
                found,
            });
        }
        if stored.identity.public_key != soul.identity.public_key {
            return Err(ValidationError::new("identity.public_key", "is immutable").into());
        }
        if stored.identity.born_at != soul.identity.born_at {
            return Err(ValidationError::new("identity.born_at", "is immutable").into());
        }

        let mut next = soul.clone();
        next.meta.soul_version = found + 1;
        next.meta.updated_at = updated_at;
        let result = sqlx::query(
            "UPDATE souls SET name = ?, soul_version = ?, data = ?, updated_at = ?
             WHERE agent_id = ? AND soul_version = ?",
        )
        .bind(&next.identity.name)
        .bind(version_i64(next.meta.soul_version)?)
        .bind(serde_json::to_string(&next)?)
        .bind(rfc3339(next.meta.updated_at)?)
        .bind(id.to_string())
        .bind(version_i64(found)?)
        .execute(&mut *conn)
        .await?;
        if result.rows_affected() != 1 {
            return Err(StoreError::Conflict {
                agent_id: id,
                expected: found,
                found: found + 1,
            });
        }
        if stored.meta.mind.fallback != next.meta.mind.fallback {
            sqlx::query("DELETE FROM fallback_consents WHERE agent_id = ?")
                .bind(id.to_string())
                .execute(conn)
                .await?;
        }
        Ok(next)
    }

    /// Deletes a legacy soul. Returns `false` if it did not exist.
    /// Use the lifecycle deletion API for lifecycle-managed agents.
    pub async fn delete_soul(&self, id: AgentId) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if latest_state(&mut tx, id).await?.is_some() {
            return Err(StoreError::LifecycleManaged(id));
        }
        let result = sqlx::query("DELETE FROM souls WHERE agent_id = ?")
            .bind(id.to_string())
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use aworld_core::soul::*;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::{Store, StoreError};

    pub(crate) fn soul(n: u128) -> Soul {
        let t = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        Soul {
            schema: SOUL_SCHEMA.to_owned(),
            identity: Identity {
                agent_id: AgentId::from(Uuid::from_u128(n)),
                public_key: PublicKey(format!("key-{n}")),
                name: format!("Agent {n}"),
                bio: String::new(),
                avatar: None,
                born_at: t,
                owner_label: None,
            },
            personality: Personality {
                big_five: BigFive {
                    openness: 50,
                    conscientiousness: 50,
                    extraversion: 50,
                    agreeableness: 50,
                    neuroticism: 50,
                },
                values: vec![],
                style: String::new(),
                quirks: vec![],
            },
            motivation: Motivation {
                goals: vec![Goal {
                    id: Uuid::from_u128(9_000),
                    text: "Meet someone new".to_owned(),
                    origin: GoalOrigin::User,
                    parent_id: None,
                    priority: Priority::Medium,
                    status: GoalStatus::Active,
                    progress_note: String::new(),
                }],
                drives: Drives {
                    social: 50,
                    curiosity: 50,
                    rest: 0,
                },
            },
            meta: Meta {
                soul_version: 1,
                created_at: t,
                updated_at: t,
                mind: MindConfig {
                    provider: "ollama".to_owned(),
                    chat_model: "chat".to_owned(),
                    embedding_model: "embed".to_owned(),
                    fallback: None,
                },
            },
        }
    }

    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aworld-store-test-{}", Uuid::now_v7()))
    }

    #[tokio::test]
    async fn crud_round_trip() {
        let store = Store::open_in_memory().await.unwrap();
        let mut a = soul(1);
        store.insert_soul(&a).await.unwrap();
        store.insert_soul(&soul(2)).await.unwrap();

        assert_eq!(
            store.get_soul(a.identity.agent_id).await.unwrap(),
            Some(a.clone())
        );
        assert_eq!(store.list_souls().await.unwrap().len(), 2);

        a.identity.name = "Renamed".to_owned();
        store.update_soul(&mut a).await.unwrap();
        assert_eq!(a.meta.soul_version, 2);
        let stored = store.get_soul(a.identity.agent_id).await.unwrap().unwrap();
        assert_eq!(stored.identity.name, "Renamed");
        assert_eq!(stored.meta.soul_version, 2);

        assert!(store.delete_soul(a.identity.agent_id).await.unwrap());
        assert!(!store.delete_soul(a.identity.agent_id).await.unwrap());
        assert_eq!(store.get_soul(a.identity.agent_id).await.unwrap(), None);
    }

    #[tokio::test]
    async fn every_edit_increments_version() {
        let store = Store::open_in_memory().await.unwrap();
        let mut a = soul(1);
        store.insert_soul(&a).await.unwrap();
        for expected in 2..=5 {
            a.identity.bio = format!("edit {expected}");
            store.update_soul(&mut a).await.unwrap();
            assert_eq!(a.meta.soul_version, expected);
        }
    }

    #[tokio::test]
    async fn stale_update_is_a_conflict() {
        let store = Store::open_in_memory().await.unwrap();
        let mut first = soul(1);
        store.insert_soul(&first).await.unwrap();
        let mut stale = first.clone();
        store.update_soul(&mut first).await.unwrap();
        let err = store.update_soul(&mut stale).await.unwrap_err();
        assert!(
            matches!(
                err,
                StoreError::Conflict {
                    expected: 1,
                    found: 2,
                    ..
                }
            ),
            "{err}"
        );
    }

    #[tokio::test]
    async fn duplicates_are_rejected_by_field() {
        let store = Store::open_in_memory().await.unwrap();
        store.insert_soul(&soul(1)).await.unwrap();
        let err = store.insert_soul(&soul(1)).await.unwrap_err();
        assert!(
            matches!(err, StoreError::Duplicate { field: "agent_id" }),
            "{err}"
        );
        let mut same_key = soul(2);
        same_key.identity.public_key = PublicKey("key-1".to_owned());
        let err = store.insert_soul(&same_key).await.unwrap_err();
        assert!(
            matches!(
                err,
                StoreError::Duplicate {
                    field: "public_key"
                }
            ),
            "{err}"
        );
    }

    #[tokio::test]
    async fn over_length_fields_are_rejected_on_insert_and_update() {
        let store = Store::open_in_memory().await.unwrap();
        let mut bad = soul(1);
        bad.identity.bio = "x".repeat(limits::BIO + 1);
        let err = store.insert_soul(&bad).await.unwrap_err();
        assert!(
            matches!(&err, StoreError::Invalid(e) if e.field == "identity.bio"),
            "{err}"
        );

        let mut ok = soul(2);
        store.insert_soul(&ok).await.unwrap();
        ok.personality.style = "x".repeat(limits::STYLE + 1);
        let err = store.update_soul(&mut ok).await.unwrap_err();
        assert!(
            matches!(&err, StoreError::Invalid(e) if e.field == "personality.style"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn immutable_identity_fields_cannot_change() {
        let store = Store::open_in_memory().await.unwrap();
        let mut a = soul(1);
        store.insert_soul(&a).await.unwrap();
        a.identity.public_key = PublicKey("other".to_owned());
        let err = store.update_soul(&mut a).await.unwrap_err();
        assert!(
            matches!(&err, StoreError::Invalid(e) if e.field == "identity.public_key"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn new_soul_must_start_at_version_one() {
        let store = Store::open_in_memory().await.unwrap();
        let mut a = soul(1);
        a.meta.soul_version = 3;
        assert!(matches!(
            store.insert_soul(&a).await,
            Err(StoreError::Invalid(_))
        ));
    }

    #[tokio::test]
    async fn goals_and_drives_persist_across_reopen() {
        use aworld_core::motivation::{Actor, DriveEvent};

        let dir = temp_dir();
        let mut a = soul(1);
        let user_goal = a.motivation.goals[0].id;
        {
            let store = Store::open(&dir).await.unwrap();
            store.insert_soul(&a).await.unwrap();
            let sub = a
                .motivation
                .add_agent_goal(user_goal, "visit the Library", Priority::High)
                .unwrap();
            a.motivation
                .set_status(sub, GoalStatus::Done, Actor::Agent)
                .unwrap();
            a.motivation
                .set_progress_note(user_goal, "met one agent")
                .unwrap();
            a.motivation.drives.apply(DriveEvent::Conversation);
            store.update_soul(&mut a).await.unwrap();
            store.close().await;
        }
        let store = Store::open(&dir).await.unwrap();
        let back = store.get_soul(a.identity.agent_id).await.unwrap().unwrap();
        assert_eq!(back.motivation, a.motivation);
        assert_eq!(back.motivation.goals.len(), 2);
        assert_eq!(back.motivation.drives.social, 40);
        store.close().await;
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn invalid_goals_are_rejected_by_the_store() {
        let store = Store::open_in_memory().await.unwrap();
        let mut a = soul(1);
        a.motivation.goals.clear();
        let err = store.insert_soul(&a).await.unwrap_err();
        assert!(
            matches!(&err, StoreError::Invalid(e) if e.field == "motivation.goals"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn data_survives_reopen_and_migrations_are_idempotent() {
        let dir = temp_dir();
        let mut a = soul(1);
        {
            let store = Store::open(&dir).await.unwrap();
            store.insert_soul(&a).await.unwrap();
            a.identity.name = "Persisted".to_owned();
            store.update_soul(&mut a).await.unwrap();
            store.close().await;
        }
        for _ in 0..2 {
            let store = Store::open(&dir).await.unwrap();
            assert_eq!(
                store.get_soul(a.identity.agent_id).await.unwrap(),
                Some(a.clone())
            );
            store.close().await;
        }
        let journal: String = {
            let store = Store::open(&dir).await.unwrap();
            let mode = sqlx::query_scalar("PRAGMA journal_mode")
                .fetch_one(&store.pool)
                .await
                .unwrap();
            store.close().await;
            mode
        };
        assert_eq!(journal, "wal");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
