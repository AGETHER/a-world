//! Persistent SQLite store for agent memories and relationships (docs/A_SOUL_SPEC.md §2.3, MVP-10).
//!
//! This module intentionally has no dependency on LLM or network code. Background re-embedding
//! after a model change lives in [`crate::reembed`] and operates through this store's methods.
//!
//! Hard deletion relies on SQLite's `PRAGMA secure_delete = ON` (enabled on every connection in
//! [`crate::Store`]) so freed B-tree pages containing deleted memory text and embeddings are
//! overwritten with zeros immediately on `DELETE`.

use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use aworld_core::ValidationError;
use aworld_core::memory::{Embedding, Memory, MemoryId, MemoryKind, RelationshipRecord, limits};
use aworld_core::soul::{AgentId, PublicKey};
use sqlx::sqlite::SqliteRow;
use sqlx::{QueryBuilder, Row, Sqlite, SqlitePool, Transaction};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

use crate::store::Store;

const PEER_QUERY_CHUNK_SIZE: usize = 500;
const ID_QUERY_CHUNK_SIZE: usize = 500;
const SCORING_PAGE_SIZE: i64 = 256;

/// Errors from the memory and relationship store.
#[derive(Debug, thiserror::Error)]
pub enum MemoryStoreError {
    /// SQLite error.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Stored JSON array (`subjects` or `source_ids`) could not be (de)serialized.
    #[error("invalid memory JSON field: {0}")]
    Json(#[from] serde_json::Error),
    /// A timestamp could not be formatted.
    #[error("cannot format timestamp: {0}")]
    TimeFormat(#[from] time::error::Format),
    /// A stored timestamp could not be parsed.
    #[error("cannot parse stored timestamp: {0}")]
    TimeParse(#[from] time::error::Parse),
    /// Input record failed validation.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Referenced owning agent does not exist in `souls`.
    #[error("agent {0} not found")]
    AgentNotFound(AgentId),
    /// A memory with this ID already exists.
    #[error("memory {0} already exists")]
    DuplicateMemory(MemoryId),
    /// Attempted to store embeddings of conflicting dimensions for the same agent and model.
    #[error(
        "embedding dimension mismatch for agent {agent_id} and model `{model}`: expected {expected}, got {found}"
    )]
    EmbeddingDimensionMismatch {
        /// Owning agent.
        agent_id: AgentId,
        /// Embedding model name.
        model: String,
        /// Dimension already established for `(agent_id, model)`.
        expected: usize,
        /// Conflicting dimension supplied by the caller.
        found: usize,
    },
    /// Persisted row violated an expected invariant (e.g. corrupt DB).
    #[error("corrupt memory data in `{field}`: {detail}")]
    CorruptData {
        /// Column or logical field name.
        field: &'static str,
        /// Human-readable description without private memory content.
        detail: String,
    },
}

/// The columns retrieval needs to score one candidate, borrowed from the SQLite row so that
/// neither content nor a decoded vector is materialised for memories that are not selected.
pub(crate) struct ScoringRow<'a> {
    pub(crate) id: MemoryId,
    pub(crate) kind: MemoryKind,
    /// Packed little-endian `f32` values; the length matches the stored `embedding_dim`.
    pub(crate) embedding: &'a [[u8; 4]],
    pub(crate) importance: u8,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) last_accessed_at: Option<OffsetDateTime>,
}

/// Persistent memory and relationship store backed by the local SQLite database.
#[derive(Debug, Clone)]
pub struct MemoryStore {
    pool: SqlitePool,
}

impl Store {
    /// Returns a [`MemoryStore`] handle sharing this store's SQLite connection pool.
    pub fn memories(&self) -> MemoryStore {
        MemoryStore {
            pool: self.pool().clone(),
        }
    }
}

impl MemoryStore {
    pub(crate) fn budgets(&self) -> crate::BudgetStore {
        crate::BudgetStore::new(self.pool.clone())
    }

    /// Creates a [`MemoryStore`] sharing `store`'s connection pool.
    pub fn from_store(store: &Store) -> Self {
        store.memories()
    }

    /// Inserts a single memory record.
    ///
    /// Enforces field validation, owning-agent existence, unique memory ID, and consistent
    /// embedding dimension for `(agent_id, embedding.model)`.
    pub async fn insert_memory(&self, memory: &Memory) -> Result<(), MemoryStoreError> {
        let mut tx = self.pool.begin().await?;
        Self::insert_memory_on(&mut tx, memory).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn insert_memory_on(
        tx: &mut Transaction<'_, Sqlite>,
        memory: &Memory,
    ) -> Result<(), MemoryStoreError> {
        memory.validate()?;
        if let Some(embedding) = &memory.embedding {
            check_existing_dimension(tx, memory.agent_id, &embedding.model, embedding.dimension())
                .await?;
        }
        insert_memory_in_tx(tx, memory).await
    }

    /// Inserts a slice of memories in a single atomic transaction.
    ///
    /// Rejects the entire batch if any memory fails validation or mixes embedding dimensions
    /// for the same `(agent_id, embedding.model)` (either within the batch or against rows
    /// already in the database).
    pub async fn insert_memories_batch(&self, memories: &[Memory]) -> Result<(), MemoryStoreError> {
        if memories.is_empty() {
            return Ok(());
        }
        let mut batch_dims: HashMap<(AgentId, String), usize> = HashMap::new();
        for memory in memories {
            memory.validate()?;
            if let Some(embedding) = &memory.embedding {
                let key = (memory.agent_id, embedding.model.clone());
                let dim = embedding.dimension();
                if let Some(&expected) = batch_dims.get(&key) {
                    if expected != dim {
                        return Err(MemoryStoreError::EmbeddingDimensionMismatch {
                            agent_id: memory.agent_id,
                            model: embedding.model.clone(),
                            expected,
                            found: dim,
                        });
                    }
                } else {
                    batch_dims.insert(key, dim);
                }
            }
        }

        let mut tx = self.pool.begin().await?;
        for ((agent_id, model), dim) in &batch_dims {
            check_existing_dimension(&mut tx, *agent_id, model, *dim).await?;
        }
        for memory in memories {
            insert_memory_in_tx(&mut tx, memory).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Returns the memory with this ID, if it exists.
    pub async fn get_memory(&self, id: MemoryId) -> Result<Option<Memory>, MemoryStoreError> {
        let row = sqlx::query(
            "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                    importance, created_at, last_accessed_at, subjects, source_ids
             FROM memories
             WHERE id = ?",
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(decode_memory_row).transpose()
    }

    /// Updates `last_accessed_at` for one memory. Returns `false` if it did not exist.
    pub async fn touch_last_accessed_at(
        &self,
        id: MemoryId,
        accessed_at: OffsetDateTime,
    ) -> Result<bool, MemoryStoreError> {
        let result = sqlx::query("UPDATE memories SET last_accessed_at = ? WHERE id = ?")
            .bind(format_rfc3339_utc(accessed_at)?)
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Updates `last_accessed_at` for multiple memories in one transaction.
    /// Returns the number of rows updated.
    pub async fn touch_memories(
        &self,
        ids: &[MemoryId],
        accessed_at: OffsetDateTime,
    ) -> Result<u64, MemoryStoreError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut tx = self.pool.begin().await?;
        let updated = Self::touch_memories_on(&mut tx, ids, accessed_at).await?;
        tx.commit().await?;
        Ok(updated)
    }

    pub(crate) async fn touch_memories_on(
        tx: &mut Transaction<'_, Sqlite>,
        ids: &[MemoryId],
        accessed_at: OffsetDateTime,
    ) -> Result<u64, MemoryStoreError> {
        if ids.is_empty() {
            return Ok(0);
        }
        let ts = format_rfc3339_utc(accessed_at)?;
        let mut updated = 0_u64;
        for id in ids {
            let result = sqlx::query("UPDATE memories SET last_accessed_at = ? WHERE id = ?")
                .bind(&ts)
                .bind(id.to_string())
                .execute(&mut **tx)
                .await?;
            updated += result.rows_affected();
        }
        Ok(updated)
    }

    /// Lists all memories for `agent_id`, optionally filtered by `kind`, oldest first.
    pub async fn list_memories(
        &self,
        agent_id: AgentId,
        kind: Option<MemoryKind>,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        Self::list_memories_on(&self.pool, agent_id, kind).await
    }

    pub(crate) async fn list_memories_on<'e>(
        executor: impl sqlx::SqliteExecutor<'e>,
        agent_id: AgentId,
        kind: Option<MemoryKind>,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        let rows =
            match kind {
                Some(kind) => sqlx::query(
                    "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                            importance, created_at, last_accessed_at, subjects, source_ids
                     FROM memories
                     WHERE agent_id = ? AND kind = ?
                     ORDER BY created_at ASC, id ASC",
                )
                .bind(agent_id.to_string())
                .bind(kind.as_str())
                .fetch_all(executor)
                .await?,
                None => sqlx::query(
                    "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                            importance, created_at, last_accessed_at, subjects, source_ids
                     FROM memories
                     WHERE agent_id = ?
                     ORDER BY created_at ASC, id ASC",
                )
                .bind(agent_id.to_string())
                .fetch_all(executor)
                .await?,
            };
        rows.iter().map(decode_memory_row).collect()
    }

    /// Substring search over `content` (`LIKE`, case-insensitive for ASCII) for `agent_id`,
    /// optionally filtered by `kind`. Wildcard characters (`%`, `_`, `\`) in `query` are escaped.
    pub async fn search_memories(
        &self,
        agent_id: AgentId,
        query: &str,
        kind: Option<MemoryKind>,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        let pattern = format!("%{}%", escape_like(query));
        let rows =
            match kind {
                Some(kind) => sqlx::query(
                    "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                            importance, created_at, last_accessed_at, subjects, source_ids
                     FROM memories
                     WHERE agent_id = ? AND kind = ? AND content LIKE ? ESCAPE '\\'
                     ORDER BY created_at ASC, id ASC",
                )
                .bind(agent_id.to_string())
                .bind(kind.as_str())
                .bind(&pattern)
                .fetch_all(&self.pool)
                .await?,
                None => sqlx::query(
                    "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                            importance, created_at, last_accessed_at, subjects, source_ids
                     FROM memories
                     WHERE agent_id = ? AND content LIKE ? ESCAPE '\\'
                     ORDER BY created_at ASC, id ASC",
                )
                .bind(agent_id.to_string())
                .bind(&pattern)
                .fetch_all(&self.pool)
                .await?,
            };
        rows.iter().map(decode_memory_row).collect()
    }

    /// Returns one page of at most 50 stored memories, newest first, using literal substring search.
    pub async fn search_memory_page(
        &self,
        agent_id: AgentId,
        query: &str,
        offset: u32,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        let pattern = format!("%{}%", escape_like(query));
        let rows = sqlx::query(
            "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                    importance, created_at, last_accessed_at, subjects, source_ids
             FROM memories WHERE agent_id = ? AND content LIKE ? ESCAPE '\\'
             ORDER BY created_at DESC, id DESC LIMIT 50 OFFSET ?",
        )
        .bind(agent_id.to_string())
        .bind(pattern)
        .bind(i64::from(offset))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(decode_memory_row).collect()
    }

    /// Lists retrieval candidates embedded with `embedding_model` for `agent_id` (ROADMAP D17).
    ///
    /// Memories without an embedding or embedded with a different model are excluded, so
    /// downstream retrieval never compares vectors produced by different models.
    pub async fn list_retrieval_candidates(
        &self,
        agent_id: AgentId,
        embedding_model: &str,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        validate_model_name("embedding_model", embedding_model)?;
        let rows = sqlx::query(
            "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                    importance, created_at, last_accessed_at, subjects, source_ids
             FROM memories
             WHERE agent_id = ? AND embedding_model = ? AND embedding IS NOT NULL
             ORDER BY created_at ASC, id ASC",
        )
        .bind(agent_id.to_string())
        .bind(embedding_model)
        .fetch_all(&self.pool)
        .await?;

        let mut candidates = Vec::with_capacity(rows.len());
        let mut expected_dim: Option<usize> = None;
        for row in &rows {
            let memory = decode_memory_row(row)?;
            let Some(embedding) = &memory.embedding else {
                return Err(MemoryStoreError::CorruptData {
                    field: "embedding",
                    detail: "retrieval candidate missing embedding".to_owned(),
                });
            };
            if let Some(dim) = expected_dim {
                if embedding.dimension() != dim {
                    return Err(MemoryStoreError::EmbeddingDimensionMismatch {
                        agent_id,
                        model: embedding_model.to_owned(),
                        expected: dim,
                        found: embedding.dimension(),
                    });
                }
            } else {
                expected_dim = Some(embedding.dimension());
            }
            candidates.push(memory);
        }
        Ok(candidates)
    }

    /// Starts a transaction so the multi-query retrieval phases read one consistent snapshot.
    pub(crate) async fn begin_read(
        &self,
    ) -> Result<Transaction<'static, Sqlite>, MemoryStoreError> {
        Ok(self.pool.begin().await?)
    }

    /// Returns the embedding dimension shared by the retrieval candidates of `agent_id` for
    /// `embedding_model`, or `None` if there are none. Answered from the index alone.
    pub(crate) async fn candidate_dimension_on(
        tx: &mut Transaction<'_, Sqlite>,
        agent_id: AgentId,
        embedding_model: &str,
    ) -> Result<Option<usize>, MemoryStoreError> {
        validate_model_name("embedding_model", embedding_model)?;
        let row = sqlx::query(
            "SELECT MIN(embedding_dim) AS min_dim, MAX(embedding_dim) AS max_dim
             FROM memories
             WHERE agent_id = ? AND embedding_model = ?",
        )
        .bind(agent_id.to_string())
        .bind(embedding_model)
        .fetch_one(&mut **tx)
        .await?;
        let min: Option<i64> = row.try_get("min_dim")?;
        let max: Option<i64> = row.try_get("max_dim")?;
        let to_dim = |value: i64| {
            usize::try_from(value).map_err(|_| MemoryStoreError::CorruptData {
                field: "embedding_dim",
                detail: format!("invalid stored dimension: {value}"),
            })
        };
        match (min, max) {
            (Some(min), Some(max)) if min != max => {
                Err(MemoryStoreError::EmbeddingDimensionMismatch {
                    agent_id,
                    model: embedding_model.to_owned(),
                    expected: to_dim(min)?,
                    found: to_dim(max)?,
                })
            }
            (Some(min), _) => Ok(Some(to_dim(min)?)),
            _ => Ok(None),
        }
    }

    /// Calls `visit` for every retrieval candidate of `agent_id` embedded with
    /// `embedding_model` at `dimension` (see [`Self::candidate_dimension_on`]), loading only
    /// the scoring columns.
    ///
    /// Rows are read in pages of [`SCORING_PAGE_SIZE`], so the memory held for embedding blobs
    /// does not grow with the number of memories.
    pub(crate) async fn visit_scoring_rows_on<E>(
        tx: &mut Transaction<'_, Sqlite>,
        agent_id: AgentId,
        embedding_model: &str,
        dimension: usize,
        mut visit: impl FnMut(ScoringRow<'_>) -> Result<(), E>,
    ) -> Result<(), E>
    where
        E: From<MemoryStoreError>,
    {
        let agent_str = agent_id.to_string();
        let dim_i64 = dim_to_i64(dimension)?;
        let mut after_rowid = i64::MIN;
        loop {
            // Served by `idx_memories_agent_model`, whose entries end in the rowid.
            let rows = sqlx::query(
                "SELECT rowid AS row_id, id, kind, embedding, embedding_dim, importance,
                        created_at, last_accessed_at
                 FROM memories
                 WHERE agent_id = ? AND embedding_model = ? AND embedding_dim = ? AND rowid > ?
                 ORDER BY rowid
                 LIMIT ?",
            )
            .bind(&agent_str)
            .bind(embedding_model)
            .bind(dim_i64)
            .bind(after_rowid)
            .bind(SCORING_PAGE_SIZE)
            .fetch_all(&mut **tx)
            .await
            .map_err(MemoryStoreError::from)?;
            let Some(last) = rows.last() else {
                return Ok(());
            };
            after_rowid = last.try_get("row_id").map_err(MemoryStoreError::from)?;
            for row in &rows {
                visit(decode_scoring_row(row)?)?;
            }
        }
    }

    /// Returns the IDs of [`MemoryKind::Relationship`] memories of `agent_id` that have at
    /// least one subject in `peers`, without loading content or embeddings.
    pub(crate) async fn list_relationship_memory_ids_on(
        tx: &mut Transaction<'_, Sqlite>,
        agent_id: AgentId,
        peers: &HashSet<&str>,
    ) -> Result<Vec<MemoryId>, MemoryStoreError> {
        let rows = sqlx::query("SELECT id, subjects FROM memories WHERE agent_id = ? AND kind = ?")
            .bind(agent_id.to_string())
            .bind(MemoryKind::Relationship.as_str())
            .fetch_all(&mut **tx)
            .await?;
        let mut ids = Vec::new();
        for row in &rows {
            let subjects: Vec<PublicKey> = serde_json::from_str(row.try_get("subjects")?)?;
            if subjects.iter().any(|pk| peers.contains(pk.0.as_str())) {
                ids.push(decode_memory_id(row)?);
            }
        }
        Ok(ids)
    }

    /// Loads the full records for `ids`, in no particular order. Unknown IDs are omitted.
    pub(crate) async fn get_memories_on(
        tx: &mut Transaction<'_, Sqlite>,
        ids: &[MemoryId],
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        let mut memories = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(ID_QUERY_CHUNK_SIZE) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                        importance, created_at, last_accessed_at, subjects, source_ids
                 FROM memories
                 WHERE id IN (",
            );
            let mut separated = qb.separated(", ");
            for id in chunk {
                separated.push_bind(id.to_string());
            }
            separated.push_unseparated(")");
            let rows = qb.build().fetch_all(&mut **tx).await?;
            for row in &rows {
                memories.push(decode_memory_row(row)?);
            }
        }
        Ok(memories)
    }

    /// Returns the total number of memories stored for `agent_id`.
    pub async fn count_memories(&self, agent_id: AgentId) -> Result<u64, MemoryStoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memories WHERE agent_id = ?")
            .bind(agent_id.to_string())
            .fetch_one(&self.pool)
            .await?;
        u64::try_from(count).map_err(|_| MemoryStoreError::CorruptData {
            field: "count",
            detail: format!("negative row count: {count}"),
        })
    }

    /// Counts memories for `agent_id` whose embedding is missing or uses a model other than
    /// `target_model`.
    pub async fn count_pending_reembed(
        &self,
        agent_id: AgentId,
        target_model: &str,
    ) -> Result<u64, MemoryStoreError> {
        validate_model_name("target_model", target_model)?;
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM memories
             WHERE agent_id = ? AND (embedding_model IS NULL OR embedding_model != ?)",
        )
        .bind(agent_id.to_string())
        .bind(target_model)
        .fetch_one(&self.pool)
        .await?;
        u64::try_from(count).map_err(|_| MemoryStoreError::CorruptData {
            field: "count",
            detail: format!("negative pending count: {count}"),
        })
    }

    /// Returns up to `limit` memories for `agent_id` that need embedding with `target_model`.
    pub async fn list_pending_reembed_batch(
        &self,
        agent_id: AgentId,
        target_model: &str,
        limit: usize,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        validate_model_name("target_model", target_model)?;
        if limit == 0 {
            return Err(ValidationError::new("limit", "must be at least 1").into());
        }
        let limit_i64 = i64::try_from(limit)
            .map_err(|_| ValidationError::new("limit", "exceeds maximum batch size"))?;
        let rows = sqlx::query(
            "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                    importance, created_at, last_accessed_at, subjects, source_ids
             FROM memories
             WHERE agent_id = ? AND (embedding_model IS NULL OR embedding_model != ?)
             ORDER BY id ASC
             LIMIT ?",
        )
        .bind(agent_id.to_string())
        .bind(target_model)
        .bind(limit_i64)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(decode_memory_row).collect()
    }

    /// Atomically replaces embeddings for a batch of memories belonging to `agent_id`.
    ///
    /// Enforces dimension consistency for `(agent_id, embedding.model)` within the batch and
    /// against existing memories already embedded with that model. Memories deleted concurrently
    /// before this update are silently skipped (never resurrected).
    pub async fn update_embeddings_batch(
        &self,
        agent_id: AgentId,
        updates: &[(MemoryId, Embedding)],
    ) -> Result<u64, MemoryStoreError> {
        if updates.is_empty() {
            return Ok(0);
        }
        let mut batch_dims: HashMap<String, usize> = HashMap::new();
        for (_, embedding) in updates {
            embedding.validate()?;
            let dim = embedding.dimension();
            if let Some(&expected) = batch_dims.get(&embedding.model) {
                if expected != dim {
                    return Err(MemoryStoreError::EmbeddingDimensionMismatch {
                        agent_id,
                        model: embedding.model.clone(),
                        expected,
                        found: dim,
                    });
                }
            } else {
                batch_dims.insert(embedding.model.clone(), dim);
            }
        }

        let mut tx = self.pool.begin().await?;
        for (model, dim) in &batch_dims {
            check_existing_dimension(&mut tx, agent_id, model, *dim).await?;
        }
        let agent_str = agent_id.to_string();
        let mut updated = 0_u64;
        for (id, embedding) in updates {
            let dim_i64 = dim_to_i64(embedding.dimension())?;
            let result = sqlx::query(
                "UPDATE memories
                 SET embedding = ?, embedding_model = ?, embedding_dim = ?
                 WHERE id = ? AND agent_id = ?",
            )
            .bind(embedding.to_le_bytes())
            .bind(&embedding.model)
            .bind(dim_i64)
            .bind(id.to_string())
            .bind(&agent_str)
            .execute(&mut *tx)
            .await?;
            updated += result.rows_affected();
        }
        tx.commit().await?;
        Ok(updated)
    }

    /// Hard-deletes a memory and its embedding, and removes its ID from every reflection's
    /// (and any other memory's) `source_ids` (A_SOUL_SPEC §2.3).
    /// Scrubs the owning agent's traces in the same transaction.
    ///
    /// Returns `false` if no memory with `id` existed.
    pub async fn delete_memory(&self, id: MemoryId) -> Result<bool, MemoryStoreError> {
        let id_str = id.to_string();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        let referencing_ids: Vec<String> =
            sqlx::query_scalar("SELECT memory_id FROM memory_sources WHERE source_id = ?")
                .bind(&id_str)
                .fetch_all(&mut *tx)
                .await?;

        for ref_id in &referencing_ids {
            let maybe_json: Option<String> =
                sqlx::query_scalar("SELECT source_ids FROM memories WHERE id = ?")
                    .bind(ref_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if let Some(json) = maybe_json {
                let mut sources: Vec<MemoryId> = serde_json::from_str(&json)?;
                sources.retain(|src| *src != id);
                let updated_json = serde_json::to_string(&sources)?;
                sqlx::query("UPDATE memories SET source_ids = ? WHERE id = ?")
                    .bind(updated_json)
                    .bind(ref_id)
                    .execute(&mut *tx)
                    .await?;
            }
        }

        sqlx::query("DELETE FROM memory_sources WHERE source_id = ?")
            .bind(&id_str)
            .execute(&mut *tx)
            .await?;

        let deleted: Option<(String, String)> =
            sqlx::query_as("DELETE FROM memories WHERE id = ? RETURNING agent_id, content")
                .bind(&id_str)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((agent_id, content)) = deleted else {
            tx.commit().await?;
            return Ok(false);
        };

        crate::trace::redact_memory_on(&mut tx, &agent_id, &id_str, &content).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Inserts or updates a per-known-agent relationship record.
    pub async fn upsert_relationship(
        &self,
        record: &RelationshipRecord,
    ) -> Result<(), MemoryStoreError> {
        let mut tx = self.pool.begin().await?;
        Self::upsert_relationship_on(&mut tx, record).await?;
        tx.commit().await?;
        Ok(())
    }

    pub(crate) async fn upsert_relationship_on(
        tx: &mut Transaction<'_, Sqlite>,
        record: &RelationshipRecord,
    ) -> Result<(), MemoryStoreError> {
        record.validate()?;
        sqlx::query(
            "INSERT INTO relationships (agent_id, peer_public_key, summary, sentiment, last_seen)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(agent_id, peer_public_key) DO UPDATE SET
                summary = excluded.summary,
                sentiment = excluded.sentiment,
                last_seen = excluded.last_seen",
        )
        .bind(record.agent_id.to_string())
        .bind(&record.peer_public_key.0)
        .bind(&record.summary)
        .bind(f64::from(record.sentiment))
        .bind(format_rfc3339_utc(record.last_seen)?)
        .execute(&mut **tx)
        .await
        .map_err(|err| map_fk_error(err, record.agent_id))?;
        Ok(())
    }

    /// Returns the most recent `MemoryKind::Reflection` for `agent_id`, if any.
    pub async fn latest_reflection(
        &self,
        agent_id: AgentId,
    ) -> Result<Option<Memory>, MemoryStoreError> {
        let row = sqlx::query(
            "SELECT id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
                    importance, created_at, last_accessed_at, subjects, source_ids
             FROM memories
             WHERE agent_id = ? AND kind = 'reflection'
             ORDER BY created_at DESC, id DESC
             LIMIT 1",
        )
        .bind(agent_id.to_string())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(decode_memory_row).transpose()
    }

    /// Lists `MemoryKind::Episode` memories for `agent_id` that have not yet been referenced
    /// by any reflection (and, when `since` is given, were created at or after `since`),
    /// ordered oldest first.
    pub async fn list_unreflected_episodes(
        &self,
        agent_id: AgentId,
        since: Option<OffsetDateTime>,
    ) -> Result<Vec<Memory>, MemoryStoreError> {
        let agent_str = agent_id.to_string();
        let rows =
            match since {
                Some(ts) => {
                    let since_str = format_rfc3339_utc(ts)?;
                    sqlx::query(
                    "SELECT m.id, m.agent_id, m.kind, m.content, m.embedding, m.embedding_model,
                            m.embedding_dim, m.importance, m.created_at, m.last_accessed_at,
                            m.subjects, m.source_ids
                     FROM memories m
                     WHERE m.agent_id = ?
                       AND m.kind = 'episode'
                       AND m.created_at >= ?
                       AND NOT EXISTS (
                           SELECT 1
                           FROM memory_sources ms
                           JOIN memories r ON r.id = ms.memory_id
                           WHERE ms.source_id = m.id
                             AND r.agent_id = m.agent_id
                             AND r.kind = 'reflection'
                       )
                     ORDER BY m.created_at ASC, m.id ASC",
                )
                .bind(&agent_str)
                .bind(since_str)
                .fetch_all(&self.pool)
                .await?
                }
                None => sqlx::query(
                    "SELECT m.id, m.agent_id, m.kind, m.content, m.embedding, m.embedding_model,
                            m.embedding_dim, m.importance, m.created_at, m.last_accessed_at,
                            m.subjects, m.source_ids
                     FROM memories m
                     WHERE m.agent_id = ?
                       AND m.kind = 'episode'
                       AND NOT EXISTS (
                           SELECT 1
                           FROM memory_sources ms
                           JOIN memories r ON r.id = ms.memory_id
                           WHERE ms.source_id = m.id
                             AND r.agent_id = m.agent_id
                             AND r.kind = 'reflection'
                       )
                     ORDER BY m.created_at ASC, m.id ASC",
                )
                .bind(&agent_str)
                .fetch_all(&self.pool)
                .await?,
            };
        rows.iter().map(decode_memory_row).collect()
    }

    /// Returns the relationship record for `(agent_id, peer_public_key)`, if any.
    pub async fn get_relationship(
        &self,
        agent_id: AgentId,
        peer_public_key: &PublicKey,
    ) -> Result<Option<RelationshipRecord>, MemoryStoreError> {
        let row = sqlx::query(
            "SELECT agent_id, peer_public_key, summary, sentiment, last_seen
             FROM relationships
             WHERE agent_id = ? AND peer_public_key = ?",
        )
        .bind(agent_id.to_string())
        .bind(&peer_public_key.0)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(decode_relationship_row).transpose()
    }

    /// Lists all relationship records for `agent_id`, most recently seen first.
    pub async fn list_relationships(
        &self,
        agent_id: AgentId,
    ) -> Result<Vec<RelationshipRecord>, MemoryStoreError> {
        let rows = sqlx::query(
            "SELECT agent_id, peer_public_key, summary, sentiment, last_seen
             FROM relationships
             WHERE agent_id = ?
             ORDER BY last_seen DESC, peer_public_key ASC",
        )
        .bind(agent_id.to_string())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(decode_relationship_row).collect()
    }

    /// Returns relationship records for `agent_id` matching any key in `peers`.
    pub async fn list_relationships_for_peers(
        &self,
        agent_id: AgentId,
        peers: &[PublicKey],
    ) -> Result<Vec<RelationshipRecord>, MemoryStoreError> {
        let mut seen: HashSet<&str> = HashSet::with_capacity(peers.len());
        let unique_peers: Vec<&str> = peers
            .iter()
            .map(|p| p.0.as_str())
            .filter(|k| seen.insert(*k))
            .collect();
        if unique_peers.is_empty() {
            return Ok(Vec::new());
        }
        let agent_str = agent_id.to_string();
        let mut records = Vec::new();
        for chunk in unique_peers.chunks(PEER_QUERY_CHUNK_SIZE) {
            let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(
                "SELECT agent_id, peer_public_key, summary, sentiment, last_seen
                 FROM relationships
                 WHERE agent_id = ",
            );
            qb.push_bind(agent_str.clone());
            qb.push(" AND peer_public_key IN (");
            let mut separated = qb.separated(", ");
            for peer in chunk {
                separated.push_bind((*peer).to_owned());
            }
            separated.push_unseparated(")");
            let rows = qb.build().fetch_all(&self.pool).await?;
            for row in &rows {
                records.push(decode_relationship_row(row)?);
            }
        }
        records.sort_by(|a, b| {
            b.last_seen
                .cmp(&a.last_seen)
                .then_with(|| a.peer_public_key.0.cmp(&b.peer_public_key.0))
        });
        Ok(records)
    }

    /// Hard-deletes the relationship record for `(agent_id, peer_public_key)`.
    /// Returns `false` if it did not exist.
    pub async fn delete_relationship(
        &self,
        agent_id: AgentId,
        peer_public_key: &PublicKey,
    ) -> Result<bool, MemoryStoreError> {
        let result =
            sqlx::query("DELETE FROM relationships WHERE agent_id = ? AND peer_public_key = ?")
                .bind(agent_id.to_string())
                .bind(&peer_public_key.0)
                .execute(&self.pool)
                .await?;
        Ok(result.rows_affected() == 1)
    }
}

fn validate_model_name(field: &str, model: &str) -> Result<(), ValidationError> {
    if model.trim().is_empty() {
        return Err(ValidationError::new(field, "must not be blank"));
    }
    if model.chars().count() > limits::MODEL_NAME {
        return Err(ValidationError::new(
            field,
            format!("must be at most {} characters", limits::MODEL_NAME),
        ));
    }
    Ok(())
}

fn format_rfc3339_utc(ts: OffsetDateTime) -> Result<String, MemoryStoreError> {
    Ok(ts.to_offset(UtcOffset::UTC).format(&Rfc3339)?)
}

fn dim_to_i64(dim: usize) -> Result<i64, MemoryStoreError> {
    i64::try_from(dim)
        .map_err(|_| ValidationError::new("memory.embedding.values", "dimension too large").into())
}

fn escape_like(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            other => escaped.push(other),
        }
    }
    escaped
}

fn map_insert_error(err: sqlx::Error, agent_id: AgentId, id: MemoryId) -> MemoryStoreError {
    if let Some(db) = err.as_database_error() {
        if db.is_unique_violation() {
            return MemoryStoreError::DuplicateMemory(id);
        }
        if db.is_foreign_key_violation() {
            return MemoryStoreError::AgentNotFound(agent_id);
        }
    }
    MemoryStoreError::Database(err)
}

fn map_fk_error(err: sqlx::Error, agent_id: AgentId) -> MemoryStoreError {
    if let Some(db) = err.as_database_error()
        && db.is_foreign_key_violation()
    {
        return MemoryStoreError::AgentNotFound(agent_id);
    }
    MemoryStoreError::Database(err)
}

async fn check_existing_dimension(
    tx: &mut Transaction<'_, Sqlite>,
    agent_id: AgentId,
    model: &str,
    new_dim: usize,
) -> Result<(), MemoryStoreError> {
    let existing: Option<i64> = sqlx::query_scalar(
        "SELECT embedding_dim FROM memories
         WHERE agent_id = ? AND embedding_model = ?
         LIMIT 1",
    )
    .bind(agent_id.to_string())
    .bind(model)
    .fetch_optional(&mut **tx)
    .await?;

    if let Some(existing_i64) = existing {
        let expected =
            usize::try_from(existing_i64).map_err(|_| MemoryStoreError::CorruptData {
                field: "embedding_dim",
                detail: format!("invalid stored dimension: {existing_i64}"),
            })?;
        if expected != new_dim {
            return Err(MemoryStoreError::EmbeddingDimensionMismatch {
                agent_id,
                model: model.to_owned(),
                expected,
                found: new_dim,
            });
        }
    }
    Ok(())
}

async fn insert_memory_in_tx(
    tx: &mut Transaction<'_, Sqlite>,
    memory: &Memory,
) -> Result<(), MemoryStoreError> {
    let (blob, model, dim): (Option<Vec<u8>>, Option<&str>, Option<i64>) = match &memory.embedding {
        Some(emb) => (
            Some(emb.to_le_bytes()),
            Some(emb.model.as_str()),
            Some(dim_to_i64(emb.dimension())?),
        ),
        None => (None, None, None),
    };
    let last_accessed = memory
        .last_accessed_at
        .map(format_rfc3339_utc)
        .transpose()?;
    let id_str = memory.id.to_string();
    let subjects_json = serde_json::to_string(&memory.subjects)?;
    let source_ids_json = serde_json::to_string(&memory.source_ids)?;

    sqlx::query(
        "INSERT INTO memories (
            id, agent_id, kind, content, embedding, embedding_model, embedding_dim,
            importance, created_at, last_accessed_at, subjects, source_ids
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id_str)
    .bind(memory.agent_id.to_string())
    .bind(memory.kind.as_str())
    .bind(&memory.content)
    .bind(blob)
    .bind(model)
    .bind(dim)
    .bind(i64::from(memory.importance))
    .bind(format_rfc3339_utc(memory.created_at)?)
    .bind(last_accessed)
    .bind(subjects_json)
    .bind(source_ids_json)
    .execute(&mut **tx)
    .await
    .map_err(|err| map_insert_error(err, memory.agent_id, memory.id))?;

    for source_id in &memory.source_ids {
        sqlx::query("INSERT INTO memory_sources (memory_id, source_id) VALUES (?, ?)")
            .bind(&id_str)
            .bind(source_id.to_string())
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

fn decode_memory_id(row: &SqliteRow) -> Result<MemoryId, MemoryStoreError> {
    let id_str: &str = row.try_get("id")?;
    MemoryId::from_str(id_str).map_err(|err| MemoryStoreError::CorruptData {
        field: "id",
        detail: err.to_string(),
    })
}

fn decode_kind(row: &SqliteRow) -> Result<MemoryKind, MemoryStoreError> {
    let kind_str: &str = row.try_get("kind")?;
    MemoryKind::from_str(kind_str).map_err(|err| MemoryStoreError::CorruptData {
        field: "kind",
        detail: err.to_string(),
    })
}

fn decode_importance(row: &SqliteRow) -> Result<u8, MemoryStoreError> {
    let importance_i64: i64 = row.try_get("importance")?;
    u8::try_from(importance_i64).map_err(|_| MemoryStoreError::CorruptData {
        field: "importance",
        detail: format!("out-of-range importance: {importance_i64}"),
    })
}

/// Returns `(created_at, last_accessed_at)`.
fn decode_timestamps(
    row: &SqliteRow,
) -> Result<(OffsetDateTime, Option<OffsetDateTime>), MemoryStoreError> {
    let created_str: &str = row.try_get("created_at")?;
    let created_at = OffsetDateTime::parse(created_str, &Rfc3339)?;
    let last_accessed_str: Option<&str> = row.try_get("last_accessed_at")?;
    let last_accessed_at = last_accessed_str
        .map(|s| OffsetDateTime::parse(s, &Rfc3339))
        .transpose()?;
    Ok((created_at, last_accessed_at))
}

fn decode_scoring_row(row: &SqliteRow) -> Result<ScoringRow<'_>, MemoryStoreError> {
    let bytes: &[u8] = row.try_get("embedding")?;
    let dim: i64 = row.try_get("embedding_dim")?;
    let (embedding, remainder) = bytes.as_chunks::<4>();
    if embedding.is_empty()
        || !remainder.is_empty()
        || usize::try_from(dim).ok() != Some(embedding.len())
    {
        return Err(MemoryStoreError::CorruptData {
            field: "embedding_dim",
            detail: format!(
                "stored dimension {dim} does not match blob length ({} bytes)",
                bytes.len()
            ),
        });
    }
    let (created_at, last_accessed_at) = decode_timestamps(row)?;
    Ok(ScoringRow {
        id: decode_memory_id(row)?,
        kind: decode_kind(row)?,
        embedding,
        importance: decode_importance(row)?,
        created_at,
        last_accessed_at,
    })
}

fn decode_memory_row(row: &SqliteRow) -> Result<Memory, MemoryStoreError> {
    let id = decode_memory_id(row)?;
    let agent_str: &str = row.try_get("agent_id")?;
    let agent_id = AgentId::from_str(agent_str).map_err(|err| MemoryStoreError::CorruptData {
        field: "agent_id",
        detail: err.to_string(),
    })?;
    let kind = decode_kind(row)?;
    let content: String = row.try_get("content")?;

    let blob: Option<Vec<u8>> = row.try_get("embedding")?;
    let model: Option<String> = row.try_get("embedding_model")?;
    let dim: Option<i64> = row.try_get("embedding_dim")?;
    let embedding = match (blob, model, dim) {
        (None, None, None) => None,
        (Some(bytes), Some(model_name), Some(dim_i64)) => {
            let expected_dim =
                usize::try_from(dim_i64).map_err(|_| MemoryStoreError::CorruptData {
                    field: "embedding_dim",
                    detail: format!("invalid stored dimension: {dim_i64}"),
                })?;
            let emb = Embedding::from_le_bytes(model_name, &bytes).map_err(|err| {
                MemoryStoreError::CorruptData {
                    field: "embedding",
                    detail: err.to_string(),
                }
            })?;
            if emb.dimension() != expected_dim {
                return Err(MemoryStoreError::CorruptData {
                    field: "embedding_dim",
                    detail: format!(
                        "stored dimension {expected_dim} does not match blob length ({} floats)",
                        emb.dimension()
                    ),
                });
            }
            Some(emb)
        }
        _ => {
            return Err(MemoryStoreError::CorruptData {
                field: "embedding",
                detail: "inconsistent nullable embedding columns".to_owned(),
            });
        }
    };

    let importance = decode_importance(row)?;
    let (created_at, last_accessed_at) = decode_timestamps(row)?;

    let subjects_json: &str = row.try_get("subjects")?;
    let subjects: Vec<PublicKey> = serde_json::from_str(subjects_json)?;
    let source_ids_json: &str = row.try_get("source_ids")?;
    let source_ids: Vec<MemoryId> = serde_json::from_str(source_ids_json)?;

    Ok(Memory {
        id,
        agent_id,
        kind,
        content,
        embedding,
        importance,
        created_at,
        last_accessed_at,
        subjects,
        source_ids,
    })
}

fn decode_relationship_row(row: &SqliteRow) -> Result<RelationshipRecord, MemoryStoreError> {
    let agent_str: &str = row.try_get("agent_id")?;
    let agent_id = AgentId::from_str(agent_str).map_err(|err| MemoryStoreError::CorruptData {
        field: "agent_id",
        detail: err.to_string(),
    })?;
    let peer_public_key = PublicKey(row.try_get("peer_public_key")?);
    let summary: String = row.try_get("summary")?;
    let sentiment_f64: f64 = row.try_get("sentiment")?;
    let sentiment = sentiment_f64 as f32;
    let last_seen_str: &str = row.try_get("last_seen")?;
    let last_seen = OffsetDateTime::parse(last_seen_str, &Rfc3339)?;

    Ok(RelationshipRecord {
        agent_id,
        peer_public_key,
        summary,
        sentiment,
        last_seen,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Instant;

    use aworld_core::memory::{
        Embedding, Memory, MemoryId, MemoryKind, RelationshipRecord, limits,
    };
    use aworld_core::soul::*;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::{MemoryStore, MemoryStoreError};
    use crate::store::Store;

    pub(crate) fn test_soul(n: u128) -> Soul {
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
                    id: Uuid::from_u128(9_000 + n),
                    text: "Explore the realm".to_owned(),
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
                    embedding_model: "embed-v1".to_owned(),
                    fallback: None,
                },
            },
        }
    }

    pub(crate) fn make_memory(
        agent_id: AgentId,
        kind: MemoryKind,
        content: &str,
        embedding: Option<Embedding>,
        importance: u8,
        ts: i64,
    ) -> Memory {
        Memory {
            id: MemoryId::new(),
            agent_id,
            kind,
            content: content.to_owned(),
            embedding,
            importance,
            created_at: OffsetDateTime::from_unix_timestamp(ts).unwrap(),
            last_accessed_at: None,
            subjects: vec![],
            source_ids: vec![],
        }
    }

    fn temp_dir(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("aworld-mem-{label}-{}", Uuid::now_v7()))
    }

    #[tokio::test]
    async fn crud_filter_touch_and_search() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems: MemoryStore = store.memories();

        let mut ep = make_memory(
            agent,
            MemoryKind::Episode,
            "Mira studies 100% authentic old maps in the Library.",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0, 0.5]).unwrap()),
            7,
            1_800_000_010,
        );
        ep.subjects = vec![PublicKey("mira-pk".to_owned())];
        mems.insert_memory(&ep).await.unwrap();

        let fact = make_memory(
            agent,
            MemoryKind::Fact,
            "Mira's owner is Bob_42.",
            Some(Embedding::new("embed-v1", vec![0.0, 1.0, 0.5]).unwrap()),
            8,
            1_800_000_020,
        );
        mems.insert_memory(&fact).await.unwrap();

        let mut refl = make_memory(
            agent,
            MemoryKind::Reflection,
            "Mira and I share an interest in history.",
            Some(Embedding::new("embed-v1", vec![0.5, 0.5, 0.5]).unwrap()),
            9,
            1_800_000_030,
        );
        refl.source_ids = vec![ep.id];
        mems.insert_memory(&refl).await.unwrap();

        let rel_mem = make_memory(
            agent,
            MemoryKind::Relationship,
            "Good rapport with Mira.",
            None,
            5,
            1_800_000_040,
        );
        mems.insert_memory(&rel_mem).await.unwrap();

        assert_eq!(mems.get_memory(ep.id).await.unwrap(), Some(ep.clone()));
        assert_eq!(mems.count_memories(agent).await.unwrap(), 4);
        assert_eq!(mems.list_memories(agent, None).await.unwrap().len(), 4);
        assert_eq!(
            mems.list_memories(agent, Some(MemoryKind::Episode))
                .await
                .unwrap(),
            vec![ep.clone()]
        );
        assert_eq!(
            mems.list_memories(agent, Some(MemoryKind::Reflection))
                .await
                .unwrap(),
            vec![refl.clone()]
        );

        // Touch single and batch
        let access_ts = OffsetDateTime::from_unix_timestamp(1_800_001_000).unwrap();
        assert!(mems.touch_last_accessed_at(ep.id, access_ts).await.unwrap());
        assert!(
            !mems
                .touch_last_accessed_at(MemoryId::new(), access_ts)
                .await
                .unwrap()
        );
        assert_eq!(
            mems.get_memory(ep.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            Some(access_ts)
        );
        let batch_ts = OffsetDateTime::from_unix_timestamp(1_800_002_000).unwrap();
        assert_eq!(
            mems.touch_memories(&[ep.id, fact.id], batch_ts)
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            mems.get_memory(fact.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            Some(batch_ts)
        );

        // Text search (case-insensitive + LIKE wildcard escaping)
        let hits = mems.search_memories(agent, "mira", None).await.unwrap();
        assert_eq!(hits.len(), 4);
        let pct_hits = mems.search_memories(agent, "100%", None).await.unwrap();
        assert_eq!(pct_hits.len(), 1);
        assert_eq!(pct_hits[0].id, ep.id);
        let underscore_hits = mems.search_memories(agent, "Bob_42", None).await.unwrap();
        assert_eq!(underscore_hits.len(), 1);
        assert_eq!(underscore_hits[0].id, fact.id);
        let false_wildcard = mems.search_memories(agent, "BobX42", None).await.unwrap();
        assert!(false_wildcard.is_empty());
        let filtered = mems
            .search_memories(agent, "mira", Some(MemoryKind::Fact))
            .await
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, fact.id);

        // Retrieval candidates only include memories embedded with the requested model
        let candidates = mems
            .list_retrieval_candidates(agent, "embed-v1")
            .await
            .unwrap();
        assert_eq!(candidates.len(), 3);
        assert!(candidates.iter().all(|m| m.id != rel_mem.id));
    }

    #[tokio::test]
    async fn hard_delete_removes_row_embedding_and_reflection_source_ids() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        // Confirm PRAGMA secure_delete is enabled.
        let secure_delete: i64 = sqlx::query_scalar("PRAGMA secure_delete")
            .fetch_one(store.pool())
            .await
            .unwrap();
        assert_eq!(secure_delete, 1);

        let ep1 = make_memory(
            agent,
            MemoryKind::Episode,
            "SECRET_EPISODE_ONE",
            Some(Embedding::new("embed-v1", vec![0.1, 0.2]).unwrap()),
            5,
            1_800_000_001,
        );
        let ep2 = make_memory(
            agent,
            MemoryKind::Episode,
            "Episode two stays",
            Some(Embedding::new("embed-v1", vec![0.3, 0.4]).unwrap()),
            6,
            1_800_000_002,
        );
        let mut refl1 = make_memory(
            agent,
            MemoryKind::Reflection,
            "Reflection referencing both episodes",
            Some(Embedding::new("embed-v1", vec![0.5, 0.6]).unwrap()),
            8,
            1_800_000_003,
        );
        refl1.source_ids = vec![ep1.id, ep2.id];
        let mut refl2 = make_memory(
            agent,
            MemoryKind::Reflection,
            "Reflection referencing only ep1",
            Some(Embedding::new("embed-v1", vec![0.7, 0.8]).unwrap()),
            8,
            1_800_000_004,
        );
        refl2.source_ids = vec![ep1.id];

        mems.insert_memories_batch(&[ep1.clone(), ep2.clone(), refl1.clone(), refl2.clone()])
            .await
            .unwrap();

        assert!(mems.delete_memory(ep1.id).await.unwrap());
        assert!(!mems.delete_memory(ep1.id).await.unwrap());

        // Unrecoverable via every store query.
        assert_eq!(mems.get_memory(ep1.id).await.unwrap(), None);
        assert!(
            mems.list_memories(agent, None)
                .await
                .unwrap()
                .iter()
                .all(|m| m.id != ep1.id)
        );
        assert!(
            mems.search_memories(agent, "SECRET_EPISODE_ONE", None)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            mems.list_retrieval_candidates(agent, "embed-v1")
                .await
                .unwrap()
                .iter()
                .all(|m| m.id != ep1.id)
        );

        // Reflections had ep1.id removed from source_ids while preserving ep2.id.
        let back_refl1 = mems.get_memory(refl1.id).await.unwrap().unwrap();
        assert_eq!(back_refl1.source_ids, vec![ep2.id]);
        let back_refl2 = mems.get_memory(refl2.id).await.unwrap().unwrap();
        assert!(back_refl2.source_ids.is_empty());

        // No dangling references in memory_sources table.
        let dangling: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM memory_sources WHERE source_id = ? OR memory_id = ?",
        )
        .bind(ep1.id.to_string())
        .bind(ep1.id.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(dangling, 0);
    }

    #[tokio::test]
    async fn dimension_mix_is_rejected_per_agent_and_model() {
        let store = Store::open_in_memory().await.unwrap();
        let soul_a = test_soul(1);
        let soul_b = test_soul(2);
        let agent_a = soul_a.identity.agent_id;
        let agent_b = soul_b.identity.agent_id;
        store.insert_soul(&soul_a).await.unwrap();
        store.insert_soul(&soul_b).await.unwrap();
        let mems = store.memories();

        let m1 = make_memory(
            agent_a,
            MemoryKind::Episode,
            "dim 3 on model-a",
            Some(Embedding::new("model-a", vec![1.0, 2.0, 3.0]).unwrap()),
            5,
            1_800_000_001,
        );
        mems.insert_memory(&m1).await.unwrap();

        // Same agent, same model, different dimension -> rejected.
        let bad = make_memory(
            agent_a,
            MemoryKind::Episode,
            "dim 2 on model-a",
            Some(Embedding::new("model-a", vec![1.0, 2.0]).unwrap()),
            5,
            1_800_000_002,
        );
        let err = mems.insert_memory(&bad).await.unwrap_err();
        assert!(
            matches!(
                err,
                MemoryStoreError::EmbeddingDimensionMismatch {
                    expected: 3,
                    found: 2,
                    ..
                }
            ),
            "{err}"
        );

        // Same agent, DIFFERENT model, different dimension -> allowed (needed for D17 re-embedding).
        let new_model = make_memory(
            agent_a,
            MemoryKind::Episode,
            "dim 4 on model-b",
            Some(Embedding::new("model-b", vec![1.0, 2.0, 3.0, 4.0]).unwrap()),
            5,
            1_800_000_003,
        );
        mems.insert_memory(&new_model).await.unwrap();

        // DIFFERENT agent, same model name, different dimension -> allowed (scoped per agent).
        let other_agent = make_memory(
            agent_b,
            MemoryKind::Episode,
            "agent B dim 2 on model-a",
            Some(Embedding::new("model-a", vec![1.0, 2.0]).unwrap()),
            5,
            1_800_000_004,
        );
        mems.insert_memory(&other_agent).await.unwrap();

        // Intra-batch dimension mismatch is rejected atomically (neither row inserted).
        let b1 = make_memory(
            agent_b,
            MemoryKind::Fact,
            "batch item 1",
            Some(Embedding::new("model-c", vec![1.0, 2.0]).unwrap()),
            5,
            1_800_000_005,
        );
        let b2 = make_memory(
            agent_b,
            MemoryKind::Fact,
            "batch item 2",
            Some(Embedding::new("model-c", vec![1.0, 2.0, 3.0]).unwrap()),
            5,
            1_800_000_006,
        );
        let err = mems
            .insert_memories_batch(&[b1.clone(), b2])
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            MemoryStoreError::EmbeddingDimensionMismatch {
                expected: 2,
                found: 3,
                ..
            }
        ));
        assert_eq!(mems.get_memory(b1.id).await.unwrap(), None);
    }

    #[tokio::test]
    async fn validation_and_foreign_key_errors_are_enforced() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let unknown_agent = AgentId::from(Uuid::from_u128(999));
        let orphan = make_memory(
            unknown_agent,
            MemoryKind::Episode,
            "no soul",
            None,
            5,
            1_800_000_001,
        );
        assert!(matches!(
            mems.insert_memory(&orphan).await,
            Err(MemoryStoreError::AgentNotFound(id)) if id == unknown_agent
        ));

        let too_long = make_memory(
            agent,
            MemoryKind::Episode,
            &"a".repeat(limits::CONTENT + 1),
            None,
            5,
            1_800_000_002,
        );
        assert!(matches!(
            mems.insert_memory(&too_long).await,
            Err(MemoryStoreError::Invalid(e)) if e.field == "memory.content"
        ));

        let bad_importance = make_memory(
            agent,
            MemoryKind::Episode,
            "valid text",
            None,
            0,
            1_800_000_003,
        );
        assert!(matches!(
            mems.insert_memory(&bad_importance).await,
            Err(MemoryStoreError::Invalid(e)) if e.field == "memory.importance"
        ));

        let dup = make_memory(agent, MemoryKind::Episode, "first", None, 5, 1_800_000_004);
        mems.insert_memory(&dup).await.unwrap();
        assert!(matches!(
            mems.insert_memory(&dup).await,
            Err(MemoryStoreError::DuplicateMemory(id)) if id == dup.id
        ));
    }

    #[tokio::test]
    async fn relationships_crud_and_cascade_on_soul_delete() {
        let store = Store::open_in_memory().await.unwrap();
        let soul1 = test_soul(1);
        let soul2 = test_soul(2);
        let a1 = soul1.identity.agent_id;
        let a2 = soul2.identity.agent_id;
        store.insert_soul(&soul1).await.unwrap();
        store.insert_soul(&soul2).await.unwrap();
        let mems = store.memories();

        let peer_mira = PublicKey("mira-pk".to_owned());
        let peer_leo = PublicKey("leo-pk".to_owned());

        let r1 = RelationshipRecord {
            agent_id: a1,
            peer_public_key: peer_mira.clone(),
            summary: "Met in the Library.".to_owned(),
            sentiment: 0.4,
            last_seen: OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap(),
        };
        mems.upsert_relationship(&r1).await.unwrap();
        assert_eq!(
            mems.get_relationship(a1, &peer_mira).await.unwrap(),
            Some(r1.clone())
        );

        let r1_updated = RelationshipRecord {
            summary: "Close collaborator on historical maps.".to_owned(),
            sentiment: 0.85,
            last_seen: OffsetDateTime::from_unix_timestamp(1_800_000_500).unwrap(),
            ..r1
        };
        mems.upsert_relationship(&r1_updated).await.unwrap();

        let r2 = RelationshipRecord {
            agent_id: a1,
            peer_public_key: peer_leo.clone(),
            summary: "Brief greeting at the Plaza.".to_owned(),
            sentiment: -0.1,
            last_seen: OffsetDateTime::from_unix_timestamp(1_800_000_200).unwrap(),
        };
        mems.upsert_relationship(&r2).await.unwrap();

        let all = mems.list_relationships(a1).await.unwrap();
        assert_eq!(all, vec![r1_updated.clone(), r2.clone()]);

        let subset = mems
            .list_relationships_for_peers(a1, &[peer_leo.clone(), PublicKey("absent".to_owned())])
            .await
            .unwrap();
        assert_eq!(subset, vec![r2.clone()]);

        // Add memory for a1 and a2, then delete soul1 and check cascade isolation.
        let m1 = make_memory(a1, MemoryKind::Fact, "a1 fact", None, 5, 1_800_000_010);
        let m2 = make_memory(a2, MemoryKind::Fact, "a2 fact", None, 5, 1_800_000_011);
        mems.insert_memories_batch(&[m1, m2.clone()]).await.unwrap();

        assert!(store.delete_soul(a1).await.unwrap());
        assert_eq!(mems.count_memories(a1).await.unwrap(), 0);
        assert!(mems.list_relationships(a1).await.unwrap().is_empty());
        assert_eq!(mems.get_memory(m2.id).await.unwrap(), Some(m2));
    }

    #[tokio::test]
    async fn memories_and_relationships_survive_restart() {
        let dir = temp_dir("persist");
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        let mem = make_memory(
            agent,
            MemoryKind::Episode,
            "Remembered across restart",
            Some(Embedding::new("embed-v1", vec![0.125, -0.75, 1.5]).unwrap()),
            9,
            1_800_000_050,
        );
        let rel = RelationshipRecord {
            agent_id: agent,
            peer_public_key: PublicKey("peer-1".to_owned()),
            summary: "Friendly peer".to_owned(),
            sentiment: 0.75,
            last_seen: OffsetDateTime::from_unix_timestamp(1_800_000_060).unwrap(),
        };

        {
            let store = Store::open(&dir).await.unwrap();
            store.insert_soul(&soul).await.unwrap();
            let mems = store.memories();
            mems.insert_memory(&mem).await.unwrap();
            mems.upsert_relationship(&rel).await.unwrap();
            store.close().await;
        }

        let store = Store::open(&dir).await.unwrap();
        let mems = store.memories();
        assert_eq!(mems.get_memory(mem.id).await.unwrap(), Some(mem));
        assert_eq!(
            mems.get_relationship(agent, &rel.peer_public_key)
                .await
                .unwrap(),
            Some(rel)
        );
        store.close().await;
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn ten_thousand_memories_insert_under_five_seconds_and_survive_restart() {
        let dir = temp_dir("bench-10k");
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        let base_ts = 1_800_000_000_i64;
        let total = 10_000_usize;

        let batch: Vec<Memory> = (0..total)
            .map(|i| {
                let f = i as f32 * 0.001;
                make_memory(
                    agent,
                    MemoryKind::Episode,
                    &format!("Observed event #{i} in the Plaza."),
                    Some(Embedding::new("embed-v1", vec![f, 1.0 - f, 0.5, -0.25]).unwrap()),
                    ((i % 10) + 1) as u8,
                    base_ts + i as i64,
                )
            })
            .collect();
        let first_id = batch[0].id;
        let last_id = batch[total - 1].id;

        {
            let store = Store::open(&dir).await.unwrap();
            store.insert_soul(&soul).await.unwrap();
            let mems = store.memories();

            let start = Instant::now();
            mems.insert_memories_batch(&batch).await.unwrap();
            let elapsed = start.elapsed();
            assert!(
                elapsed.as_secs_f64() < 5.0,
                "10,000 inserts took {:.3}s (limit: 5.0s)",
                elapsed.as_secs_f64()
            );
            store.close().await;
        }

        // Reopen DB from disk and verify full persistence.
        let store = Store::open(&dir).await.unwrap();
        let mems = store.memories();
        assert_eq!(mems.count_memories(agent).await.unwrap(), total as u64);
        assert_eq!(
            mems.get_memory(first_id).await.unwrap(),
            Some(batch[0].clone())
        );
        assert_eq!(
            mems.get_memory(last_id).await.unwrap(),
            Some(batch[total - 1].clone())
        );
        store.close().await;
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn hard_delete_scrubs_deleted_content_on_disk_with_secure_delete() {
        let dir = temp_dir("secure-delete");
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        let sentinel = "UNIQUE_HARD_DELETE_SENTINEL_9f83b21c";

        let store = Store::open(&dir).await.unwrap();
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let mem = make_memory(
            agent,
            MemoryKind::Episode,
            sentinel,
            Some(Embedding::new("embed-v1", vec![0.1, 0.2, 0.3]).unwrap()),
            8,
            1_800_000_001,
        );
        mems.insert_memory(&mem).await.unwrap();
        assert!(mems.delete_memory(mem.id).await.unwrap());
        sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(store.pool())
            .await
            .unwrap();
        store.close().await;

        let db_bytes = std::fs::read(dir.join(crate::store::DB_FILE)).unwrap();
        assert!(
            !db_bytes
                .windows(sentinel.len())
                .any(|w| w == sentinel.as_bytes()),
            "deleted memory sentinel must not remain in raw SQLite file bytes"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
