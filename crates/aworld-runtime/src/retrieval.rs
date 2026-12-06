//! Selective memory retrieval and scoring (docs/A_SOUL_SPEC.md §2.3, PROJECT_RULES §6, MVP-11).
//!
//! Retrieval runs locally over SQLite-backed memories using brute-force cosine similarity in
//! Rust (ARCHITECTURE §7). The caller supplies the query [`Embedding`]; this module has no
//! `LlmProvider` or network dependency.
//!
//! # Scoring formula (A_SOUL_SPEC §2.3)
//!
//! ```text
//! score = w_r * recency + w_i * importance_norm + w_v * cosine(query, embedding)
//! recency = 0.995 ^ hours_since_last_access   (uses created_at when never accessed)
//! importance_norm = importance / 10.0
//! defaults: w_r = 1.0, w_i = 1.0, w_v = 1.5
//! ```
//!
//! # Candidate filtering
//!
//! - Only memories embedded with the query's embedding model are scored (the candidate set of
//!   [`MemoryStore::list_retrieval_candidates`], ROADMAP D17).
//! - Low-importance (`importance <= low_importance_threshold`, default `3`), never-accessed
//!   (`last_accessed_at == None`) [`MemoryKind::Episode`] memories strictly older than
//!   `stale_episode_max_age` (default 30 days) are excluded from retrieval candidates while
//!   remaining stored and visible to the user elsewhere.
//! - Top-k ranked memories (default 8) are returned alongside all relationship records and
//!   [`MemoryKind::Relationship`] memories for agents currently present.
//!
//! # Two-phase loading
//!
//! Candidates are first scored from their scoring columns and raw embedding blob only; full
//! records (including content) are then loaded just for the selected memories. Both phases
//! read the same database snapshot.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use aworld_core::ValidationError;
use aworld_core::memory::{Embedding, Memory, MemoryId, MemoryKind, RelationshipRecord, limits};
use aworld_core::soul::{AgentId, PublicKey, Soul};
use aworld_mind::persona::PersonaCache;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use tracing::Instrument;

use crate::context::{
    AgentContext, ContextBudget, ContextError, build_context, build_context_with_cache,
};
use crate::memory_store::{MemoryStore, MemoryStoreError, ScoringRow};
use crate::telemetry;

/// Default recency weight (`w_r` in A_SOUL_SPEC §2.3).
pub const DEFAULT_RECENCY_WEIGHT: f64 = 1.0;
/// Default importance weight (`w_i` in A_SOUL_SPEC §2.3).
pub const DEFAULT_IMPORTANCE_WEIGHT: f64 = 1.0;
/// Default semantic similarity weight (`w_v` in A_SOUL_SPEC §2.3).
pub const DEFAULT_RELEVANCE_WEIGHT: f64 = 1.5;
/// Exponential decay base per hour since last access (`0.995 ^ hours`).
pub const RECENCY_DECAY_PER_HOUR: f64 = 0.995;
/// Default number of top-ranked memories returned per step (A_SOUL_SPEC §2.3).
pub const DEFAULT_TOP_K: usize = 8;
/// Default importance threshold at or below which never-accessed episodes older than
/// [`DEFAULT_STALE_EPISODE_MAX_AGE`] are excluded from retrieval candidates (A_SOUL_SPEC §2.3).
pub const DEFAULT_LOW_IMPORTANCE_THRESHOLD: u8 = 3;
/// Default age threshold (30 days) for excluding low-importance, never-accessed episodes
/// from retrieval candidates (A_SOUL_SPEC §2.3).
pub const DEFAULT_STALE_EPISODE_MAX_AGE: Duration = Duration::days(30);

/// Time source injected into [`MemoryRetriever`] for deterministic testing.
pub trait Clock: Send + Sync {
    /// Returns the current UTC timestamp.
    fn now(&self) -> OffsetDateTime;
}

impl<T: Clock + ?Sized> Clock for &T {
    fn now(&self) -> OffsetDateTime {
        (**self).now()
    }
}

impl<T: Clock + ?Sized> Clock for Box<T> {
    fn now(&self) -> OffsetDateTime {
        (**self).now()
    }
}

impl<T: Clock + ?Sized> Clock for Arc<T> {
    fn now(&self) -> OffsetDateTime {
        (**self).now()
    }
}

/// Production clock backed by [`OffsetDateTime::now_utc`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> OffsetDateTime {
        OffsetDateTime::now_utc()
    }
}

/// Controllable clock for deterministic tests.
#[derive(Debug, Clone)]
pub struct FixedClock {
    now: Arc<Mutex<OffsetDateTime>>,
}

impl FixedClock {
    /// Creates a clock fixed at `now`.
    pub fn new(now: OffsetDateTime) -> Self {
        Self {
            now: Arc::new(Mutex::new(now)),
        }
    }

    /// Sets the clock to `now`.
    pub fn set(&self, now: OffsetDateTime) {
        let mut guard = self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = now;
    }

    /// Advances the clock by `delta`.
    pub fn advance(&self, delta: Duration) {
        let mut guard = self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard += delta;
    }
}

impl Clock for FixedClock {
    fn now(&self) -> OffsetDateTime {
        *self
            .now
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Configurable weights for retrieval scoring (A_SOUL_SPEC §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScoringWeights {
    /// Weight for exponential recency decay (`w_r`, default `1.0`).
    pub recency: f64,
    /// Weight for normalized importance (`w_i`, default `1.0`).
    pub importance: f64,
    /// Weight for cosine similarity (`w_v`, default `1.5`).
    pub relevance: f64,
}

impl Default for ScoringWeights {
    fn default() -> Self {
        Self {
            recency: DEFAULT_RECENCY_WEIGHT,
            importance: DEFAULT_IMPORTANCE_WEIGHT,
            relevance: DEFAULT_RELEVANCE_WEIGHT,
        }
    }
}

impl ScoringWeights {
    /// Checks that all weights are finite and non-negative.
    pub fn validate(&self) -> Result<(), ValidationError> {
        for (field, value) in [
            ("retrieval.weights.recency", self.recency),
            ("retrieval.weights.importance", self.importance),
            ("retrieval.weights.relevance", self.relevance),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(ValidationError::new(
                    field,
                    "must be a finite non-negative number",
                ));
            }
        }
        Ok(())
    }
}

/// Configuration for [`MemoryRetriever`].
#[derive(Debug, Clone, PartialEq)]
pub struct RetrievalConfig {
    /// Scoring weights (`w_r`, `w_i`, `w_v`).
    pub weights: ScoringWeights,
    /// Maximum number of ranked memories returned in addition to present-agent relationships.
    pub top_k: usize,
    /// Episodes with `importance <= low_importance_threshold`, `last_accessed_at == None`,
    /// and age strictly greater than `stale_episode_max_age` are excluded from candidates.
    pub low_importance_threshold: u8,
    /// Maximum age for low-importance, never-accessed episodes to remain candidates.
    pub stale_episode_max_age: Duration,
}

impl Default for RetrievalConfig {
    fn default() -> Self {
        Self {
            weights: ScoringWeights::default(),
            top_k: DEFAULT_TOP_K,
            low_importance_threshold: DEFAULT_LOW_IMPORTANCE_THRESHOLD,
            stale_episode_max_age: DEFAULT_STALE_EPISODE_MAX_AGE,
        }
    }
}

impl RetrievalConfig {
    /// Sets custom scoring weights.
    #[must_use]
    pub fn with_weights(mut self, weights: ScoringWeights) -> Self {
        self.weights = weights;
        self
    }

    /// Sets the number of top-ranked memories to retrieve.
    #[must_use]
    pub fn with_top_k(mut self, top_k: usize) -> Self {
        self.top_k = top_k;
        self
    }

    /// Sets the low-importance threshold for stale episode exclusion.
    #[must_use]
    pub fn with_low_importance_threshold(mut self, threshold: u8) -> Self {
        self.low_importance_threshold = threshold;
        self
    }

    /// Sets the age threshold for excluding low-importance, never-accessed episodes.
    #[must_use]
    pub fn with_stale_episode_max_age(mut self, max_age: Duration) -> Self {
        self.stale_episode_max_age = max_age;
        self
    }

    /// Validates all configuration parameters.
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.weights.validate()?;
        if self.low_importance_threshold > limits::IMPORTANCE_MAX {
            return Err(ValidationError::new(
                "retrieval.low_importance_threshold",
                format!("must be at most {}", limits::IMPORTANCE_MAX),
            ));
        }
        if self.stale_episode_max_age < Duration::ZERO {
            return Err(ValidationError::new(
                "retrieval.stale_episode_max_age",
                "must not be negative",
            ));
        }
        Ok(())
    }
}

/// Errors returned by [`MemoryRetriever`] operations.
#[derive(Debug, thiserror::Error)]
pub enum RetrievalError {
    /// Invalid retrieval configuration or query embedding.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Underlying SQLite memory store error.
    #[error(transparent)]
    Store(#[from] MemoryStoreError),
    /// Query embedding dimension does not match stored candidate embeddings for the model.
    #[error(
        "query embedding dimension mismatch for model `{model}`: expected {expected}, got {found}"
    )]
    QueryDimensionMismatch {
        /// Embedding model name.
        model: String,
        /// Dimension of stored candidates for `model`.
        expected: usize,
        /// Dimension of the supplied query embedding.
        found: usize,
    },
    /// Query embedding model does not match the agent soul's configured embedding model.
    #[error("query embedding model `{found}` does not match agent embedding model `{expected}`")]
    EmbeddingModelMismatch {
        /// Model configured on `soul.meta.mind.embedding_model`.
        expected: String,
        /// Model carried by the caller's query embedding.
        found: String,
    },
}

/// Errors returned by [`MemoryRetriever::recall_context`] and
/// [`MemoryRetriever::recall_context_with_cache`].
#[derive(Debug, thiserror::Error)]
pub enum RecallError {
    /// Memory retrieval or access-timestamp update failed.
    #[error(transparent)]
    Retrieval(#[from] RetrievalError),
    /// Context assembly failed validation or mandatory sections exceeded the token budget.
    #[error(transparent)]
    Context(#[from] ContextError),
}

/// Individual unweighted components of a candidate memory's retrieval score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoreBreakdown {
    /// `0.995 ^ hours_since_last_access` in `(0.0, 1.0]`.
    pub recency: f64,
    /// `importance / 10.0` in `[0.1, 1.0]`.
    pub importance: f64,
    /// Brute-force cosine similarity in `[-1.0, 1.0]`.
    pub cosine: f64,
}

/// A candidate memory paired with its retrieval score and component breakdown.
#[derive(Debug, Clone, PartialEq)]
pub struct ScoredMemory {
    /// The retrieved memory record.
    pub memory: Memory,
    /// Weighted total score (`w_r * recency + w_i * importance + w_v * cosine`).
    pub score: f64,
    /// Unweighted score components.
    pub breakdown: ScoreBreakdown,
}

/// Output of [`MemoryRetriever::retrieve`]: top-k ranked memories plus relationship data
/// for agents currently present.
#[derive(Debug, Clone, PartialEq)]
pub struct RetrievedMemories {
    /// Top-k ranked memories, sorted highest score first.
    pub memories: Vec<ScoredMemory>,
    /// Structured relationship records for currently present agents (most recently seen first).
    pub relationships: Vec<RelationshipRecord>,
    /// `MemoryKind::Relationship` memories whose `subjects` include a currently present agent.
    pub relationship_memories: Vec<Memory>,
    /// Timestamp captured from the retriever's [`Clock`] for this retrieval step.
    pub retrieved_at: OffsetDateTime,
}

/// Computes brute-force cosine similarity between `a` and `b` in `f64` precision.
///
/// Returns `0.0` if either slice is empty, has zero norm, or has non-finite norm.
/// Callers in retrieval verify `a.len() == b.len()` beforehand.
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    let query_norm = vector_norm(a);
    cosine_with_query_norm(a, query_norm, b)
}

fn vector_norm(v: &[f32]) -> f64 {
    let mut sum_sq = 0.0_f64;
    for &x in v {
        let xf = f64::from(x);
        sum_sq += xf * xf;
    }
    sum_sq.sqrt()
}

/// Number of independent accumulators in [`dot_and_norm_sq`]; lets the compiler vectorise the
/// loop, which a single floating-point accumulator would prevent.
const LANES: usize = 8;

/// Computes `(query · candidate, |candidate|²)` in one pass over the common prefix.
///
/// Both decoded vectors and raw blobs go through this function, so they score bit-identically.
fn dot_and_norm_sq<T: Copy>(
    query: &[f32],
    candidate: &[T],
    value: impl Fn(T) -> f32,
) -> (f64, f64) {
    let len = query.len().min(candidate.len());
    let (query_lanes, query_tail) = query[..len].as_chunks::<LANES>();
    let (cand_lanes, cand_tail) = candidate[..len].as_chunks::<LANES>();
    let mut dot = [0.0_f64; LANES];
    let mut norm_sq = [0.0_f64; LANES];
    for (q, c) in query_lanes.iter().zip(cand_lanes) {
        for i in 0..LANES {
            let cf = f64::from(value(c[i]));
            dot[i] += f64::from(q[i]) * cf;
            norm_sq[i] += cf * cf;
        }
    }
    for (i, (&q, &c)) in query_tail.iter().zip(cand_tail).enumerate() {
        let cf = f64::from(value(c));
        dot[i] += f64::from(q) * cf;
        norm_sq[i] += cf * cf;
    }
    (dot.iter().sum(), norm_sq.iter().sum())
}

fn cosine_with_query_norm(query: &[f32], query_norm: f64, candidate: &[f32]) -> f64 {
    let (dot, cand_norm_sq) = dot_and_norm_sq(query, candidate, |v| v);
    cosine_from_parts(dot, query_norm, cand_norm_sq)
}

fn cosine_from_parts(dot: f64, query_norm: f64, cand_norm_sq: f64) -> f64 {
    if query_norm == 0.0 || !query_norm.is_finite() {
        return 0.0;
    }
    let denom = query_norm * cand_norm_sq.sqrt();
    if denom == 0.0 || !denom.is_finite() {
        0.0
    } else {
        (dot / denom).clamp(-1.0, 1.0)
    }
}

/// Computes exponential recency decay `0.995 ^ hours_since_last_access`.
///
/// Negative elapsed durations (e.g. slight clock skew) are clamped to `0.0` hours (`1.0`).
pub fn recency_score(reference: OffsetDateTime, now: OffsetDateTime) -> f64 {
    let elapsed_secs = (now - reference).as_seconds_f64().max(0.0);
    let hours = elapsed_secs / 3_600.0;
    RECENCY_DECAY_PER_HOUR.powf(hours)
}

/// Normalizes a 1–10 importance score into `0.1..=1.0`.
pub fn importance_norm(importance: u8) -> f64 {
    f64::from(importance) / f64::from(limits::IMPORTANCE_MAX)
}

/// Returns `true` if `memory` should be excluded from retrieval candidates under the
/// A_SOUL_SPEC §2.3 forgetting rule: a low-importance, never-accessed episode strictly older
/// than `config.stale_episode_max_age` (default 30 days).
pub fn is_stale_low_importance_episode(
    memory: &Memory,
    now: OffsetDateTime,
    config: &RetrievalConfig,
) -> bool {
    is_stale_episode(
        memory.kind,
        memory.importance,
        memory.created_at,
        memory.last_accessed_at,
        now,
        config,
    )
}

fn is_stale_episode(
    kind: MemoryKind,
    importance: u8,
    created_at: OffsetDateTime,
    last_accessed_at: Option<OffsetDateTime>,
    now: OffsetDateTime,
    config: &RetrievalConfig,
) -> bool {
    kind == MemoryKind::Episode
        && importance <= config.low_importance_threshold
        && last_accessed_at.is_none()
        && (now - created_at) > config.stale_episode_max_age
}

/// Scores a single memory against `query_embedding` at timestamp `now`.
pub fn score_memory(
    memory: &Memory,
    query_embedding: &Embedding,
    now: OffsetDateTime,
    weights: ScoringWeights,
) -> Result<ScoredMemory, RetrievalError> {
    query_embedding.validate()?;
    weights.validate()?;
    let Some(embedding) = &memory.embedding else {
        return Err(ValidationError::new("memory.embedding", "must be present for scoring").into());
    };
    if embedding.model != query_embedding.model {
        return Err(RetrievalError::EmbeddingModelMismatch {
            expected: query_embedding.model.clone(),
            found: embedding.model.clone(),
        });
    }
    if embedding.dimension() != query_embedding.dimension() {
        return Err(RetrievalError::QueryDimensionMismatch {
            model: query_embedding.model.clone(),
            expected: embedding.dimension(),
            found: query_embedding.dimension(),
        });
    }
    let query_norm = vector_norm(&query_embedding.values);
    Ok(score_with_precomputed(
        memory.clone(),
        &query_embedding.values,
        query_norm,
        now,
        weights,
    ))
}

fn score_with_precomputed(
    memory: Memory,
    query_values: &[f32],
    query_norm: f64,
    now: OffsetDateTime,
    weights: ScoringWeights,
) -> ScoredMemory {
    let cosine = memory
        .embedding
        .as_ref()
        .map(|emb| cosine_with_query_norm(query_values, query_norm, &emb.values))
        .unwrap_or(0.0);
    let reference_ts = memory.last_accessed_at.unwrap_or(memory.created_at);
    let (score, breakdown) = weighted_score(cosine, reference_ts, memory.importance, now, weights);
    ScoredMemory {
        memory,
        score,
        breakdown,
    }
}

fn weighted_score(
    cosine: f64,
    reference_ts: OffsetDateTime,
    importance: u8,
    now: OffsetDateTime,
    weights: ScoringWeights,
) -> (f64, ScoreBreakdown) {
    let recency = recency_score(reference_ts, now);
    let importance = importance_norm(importance);
    let score =
        weights.recency * recency + weights.importance * importance + weights.relevance * cosine;
    let breakdown = ScoreBreakdown {
        recency,
        importance,
        cosine,
    };
    (score, breakdown)
}

/// The fields that determine a candidate's position in the ranking.
#[derive(Debug, Clone, Copy)]
struct RankKey {
    score: f64,
    reference_ts: OffsetDateTime,
    importance: u8,
    id: MemoryId,
}

/// Deterministic descending ranking order: higher score wins; ties break by effective recency
/// timestamp (newer first), then higher importance, then ascending [`MemoryId`].
fn compare_rank_keys(a: &RankKey, b: &RankKey) -> Ordering {
    b.score
        .total_cmp(&a.score)
        .then_with(|| b.reference_ts.cmp(&a.reference_ts))
        .then_with(|| b.importance.cmp(&a.importance))
        .then_with(|| a.id.cmp(&b.id))
}

/// [`compare_rank_keys`] applied to [`ScoredMemory`].
pub(crate) fn compare_scored_memories(a: &ScoredMemory, b: &ScoredMemory) -> Ordering {
    let key = |s: &ScoredMemory| RankKey {
        score: s.score,
        reference_ts: s.memory.last_accessed_at.unwrap_or(s.memory.created_at),
        importance: s.memory.importance,
        id: s.memory.id,
    };
    compare_rank_keys(&key(a), &key(b))
}

/// A scored candidate whose full record has not been loaded yet.
#[derive(Debug, Clone, Copy)]
struct RankedCandidate {
    key: RankKey,
    breakdown: ScoreBreakdown,
}

/// Scores one candidate straight from its stored blob. Returns `None` if the forgetting rule
/// excludes it from retrieval.
fn rank_scoring_row(
    row: &ScoringRow<'_>,
    query_values: &[f32],
    query_norm: f64,
    now: OffsetDateTime,
    config: &RetrievalConfig,
) -> Result<Option<RankedCandidate>, MemoryStoreError> {
    let (dot, cand_norm_sq) = dot_and_norm_sq(query_values, row.embedding, f32::from_le_bytes);
    // Squares of finite `f32` values cannot overflow `f64`, so this detects NaN and infinity.
    if !cand_norm_sq.is_finite() {
        return Err(MemoryStoreError::CorruptData {
            field: "embedding",
            detail: "embedding must contain only finite numbers".to_owned(),
        });
    }
    if is_stale_episode(
        row.kind,
        row.importance,
        row.created_at,
        row.last_accessed_at,
        now,
        config,
    ) {
        return Ok(None);
    }
    let cosine = cosine_from_parts(dot, query_norm, cand_norm_sq);
    let reference_ts = row.last_accessed_at.unwrap_or(row.created_at);
    let (score, breakdown) =
        weighted_score(cosine, reference_ts, row.importance, now, config.weights);
    Ok(Some(RankedCandidate {
        key: RankKey {
            score,
            reference_ts,
            importance: row.importance,
            id: row.id,
        },
        breakdown,
    }))
}

fn compare_relationship_memories(a: &Memory, b: &Memory) -> Ordering {
    let a_ts = a.last_accessed_at.unwrap_or(a.created_at);
    let b_ts = b.last_accessed_at.unwrap_or(b.created_at);
    b.importance
        .cmp(&a.importance)
        .then_with(|| b_ts.cmp(&a_ts))
        .then_with(|| a.id.cmp(&b.id))
}

/// Local memory retriever over [`MemoryStore`] with configurable scoring and injectable [`Clock`].
#[derive(Debug, Clone)]
pub struct MemoryRetriever<C = SystemClock> {
    store: MemoryStore,
    config: RetrievalConfig,
    clock: C,
}

impl MemoryRetriever<SystemClock> {
    /// Creates a retriever with spec defaults and [`SystemClock`].
    pub fn new(store: MemoryStore) -> Self {
        Self {
            store,
            config: RetrievalConfig::default(),
            clock: SystemClock,
        }
    }

    /// Creates a retriever with a validated custom [`RetrievalConfig`] and [`SystemClock`].
    pub fn with_config(
        store: MemoryStore,
        config: RetrievalConfig,
    ) -> Result<Self, RetrievalError> {
        Self::with_config_and_clock(store, config, SystemClock)
    }
}

impl<C: Clock> MemoryRetriever<C> {
    /// Creates a retriever with a custom [`RetrievalConfig`] and injectable [`Clock`].
    pub fn with_config_and_clock(
        store: MemoryStore,
        config: RetrievalConfig,
        clock: C,
    ) -> Result<Self, RetrievalError> {
        config.validate()?;
        Ok(Self {
            store,
            config,
            clock,
        })
    }

    /// Returns the active [`RetrievalConfig`].
    pub fn config(&self) -> &RetrievalConfig {
        &self.config
    }

    /// Returns a reference to the underlying [`Clock`].
    pub fn clock(&self) -> &C {
        &self.clock
    }

    /// Returns a reference to the underlying [`MemoryStore`].
    pub fn store(&self) -> &MemoryStore {
        &self.store
    }

    /// Retrieves top-k scored memories embedded with `query_embedding.model` plus all
    /// relationship records and relationship memories for `present_agents`.
    ///
    /// This method is read-only and does not mutate `last_accessed_at`; call
    /// [`Self::record_access`] with [`AgentContext::included_memory_ids`] after context
    /// budgeting (or use [`Self::recall_context`], which does both together).
    pub async fn retrieve(
        &self,
        agent_id: AgentId,
        query_embedding: &Embedding,
        present_agents: &[PublicKey],
    ) -> Result<RetrievedMemories, RetrievalError> {
        query_embedding.validate()?;
        let now = self.clock.now();
        let span = telemetry::agent_span(&agent_id.to_string());

        async move {
            let present_set: HashSet<&str> =
                present_agents.iter().map(|pk| pk.0.as_str()).collect();

            let relationships = if present_set.is_empty() {
                Vec::new()
            } else {
                self.store
                    .list_relationships_for_peers(agent_id, present_agents)
                    .await?
            };

            let mut tx = self.store.begin_read().await?;

            let mut relationship_memories = if present_set.is_empty() {
                Vec::new()
            } else {
                let ids =
                    MemoryStore::list_relationship_memory_ids_on(&mut tx, agent_id, &present_set)
                        .await?;
                MemoryStore::get_memories_on(&mut tx, &ids).await?
            };
            relationship_memories.sort_by(compare_relationship_memories);
            let present_rel_ids: HashSet<MemoryId> =
                relationship_memories.iter().map(|m| m.id).collect();

            // Phase 1: score every candidate without loading its content.
            let query_values = query_embedding.values.as_slice();
            let query_norm = vector_norm(query_values);
            let mut total_candidates = 0_usize;
            let mut ranked: Vec<RankedCandidate> = Vec::new();
            let candidate_dim =
                MemoryStore::candidate_dimension_on(&mut tx, agent_id, &query_embedding.model)
                    .await?;
            if let Some(dim) = candidate_dim {
                if dim != query_embedding.dimension() {
                    return Err(RetrievalError::QueryDimensionMismatch {
                        model: query_embedding.model.clone(),
                        expected: dim,
                        found: query_embedding.dimension(),
                    });
                }
                MemoryStore::visit_scoring_rows_on(
                    &mut tx,
                    agent_id,
                    &query_embedding.model,
                    dim,
                    |row| {
                        total_candidates += 1;
                        let candidate =
                            rank_scoring_row(&row, query_values, query_norm, now, &self.config)?;
                        if self.config.top_k > 0 && !present_rel_ids.contains(&row.id) {
                            ranked.extend(candidate);
                        }
                        Ok::<(), RetrievalError>(())
                    },
                )
                .await?;
            }

            let compare =
                |a: &RankedCandidate, b: &RankedCandidate| compare_rank_keys(&a.key, &b.key);
            if ranked.len() > self.config.top_k {
                ranked.select_nth_unstable_by(self.config.top_k, compare);
                ranked.truncate(self.config.top_k);
            }
            ranked.sort_by(compare);

            // Phase 2: load full records for the selected memories only.
            let ids: Vec<MemoryId> = ranked.iter().map(|c| c.key.id).collect();
            let mut loaded: HashMap<MemoryId, Memory> = MemoryStore::get_memories_on(&mut tx, &ids)
                .await?
                .into_iter()
                .map(|m| (m.id, m))
                .collect();
            tx.commit().await.map_err(MemoryStoreError::from)?;
            let scored: Vec<ScoredMemory> = ranked
                .into_iter()
                .filter_map(|c| {
                    loaded.remove(&c.key.id).map(|memory| ScoredMemory {
                        memory,
                        score: c.key.score,
                        breakdown: c.breakdown,
                    })
                })
                .collect();

            tracing::debug!(
                embedding_model = %query_embedding.model,
                total_candidates,
                selected_memories = scored.len(),
                present_relationships = relationships.len(),
                present_relationship_memories = relationship_memories.len(),
                "retrieved selective memories"
            );

            Ok(RetrievedMemories {
                memories: scored,
                relationships,
                relationship_memories,
                retrieved_at: now,
            })
        }
        .instrument(span)
        .await
    }

    /// Updates `last_accessed_at` for `ids` to the current clock time.
    pub async fn record_access(&self, ids: &[MemoryId]) -> Result<u64, RetrievalError> {
        self.record_access_at(ids, self.clock.now()).await
    }

    /// Updates `last_accessed_at` for `ids` to `accessed_at`.
    pub async fn record_access_at(
        &self,
        ids: &[MemoryId],
        accessed_at: OffsetDateTime,
    ) -> Result<u64, RetrievalError> {
        Ok(self.store.touch_memories(ids, accessed_at).await?)
    }

    /// Full step recall: verifies `query_embedding.model` matches `soul.meta.mind.embedding_model`,
    /// retrieves candidate memories and present-agent relationships, builds a budgeted
    /// [`AgentContext`], and updates `last_accessed_at` **only** for memories actually included in
    /// the returned context.
    pub async fn recall_context(
        &self,
        soul: &Soul,
        query_embedding: &Embedding,
        present_agents: &[PublicKey],
        perception: &str,
        budget: ContextBudget,
    ) -> Result<AgentContext, RecallError> {
        verify_soul_embedding_model(soul, query_embedding)?;
        let retrieved = self
            .retrieve(soul.identity.agent_id, query_embedding, present_agents)
            .await?;
        let context = build_context(soul, &retrieved, perception, budget)?;
        let included_ids = context.included_memory_ids();
        self.record_access_at(&included_ids, retrieved.retrieved_at)
            .await?;
        Ok(context)
    }

    /// Same as [`Self::recall_context`], reusing a caller-owned [`PersonaCache`].
    pub async fn recall_context_with_cache(
        &self,
        soul: &Soul,
        persona_cache: &mut PersonaCache,
        query_embedding: &Embedding,
        present_agents: &[PublicKey],
        perception: &str,
        budget: ContextBudget,
    ) -> Result<AgentContext, RecallError> {
        verify_soul_embedding_model(soul, query_embedding)?;
        let retrieved = self
            .retrieve(soul.identity.agent_id, query_embedding, present_agents)
            .await?;
        let context =
            build_context_with_cache(soul, persona_cache, &retrieved, perception, budget)?;
        let included_ids = context.included_memory_ids();
        self.record_access_at(&included_ids, retrieved.retrieved_at)
            .await?;
        Ok(context)
    }
}

fn verify_soul_embedding_model(
    soul: &Soul,
    query_embedding: &Embedding,
) -> Result<(), RetrievalError> {
    if query_embedding.model != soul.meta.mind.embedding_model {
        return Err(RetrievalError::EmbeddingModelMismatch {
            expected: soul.meta.mind.embedding_model.clone(),
            found: query_embedding.model.clone(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use aworld_core::memory::{Embedding, Memory, MemoryKind, RelationshipRecord};
    use aworld_core::soul::PublicKey;
    use aworld_mind::persona::PersonaCache;
    use time::{Duration, OffsetDateTime};

    use super::*;
    use crate::context::{ContextBudget, ContextError, build_context, estimate_tokens};
    use crate::memory_store::tests::{make_memory, test_soul};
    use crate::store::Store;

    fn ts(unix: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(unix).unwrap()
    }

    #[test]
    fn cosine_and_recency_math_match_spec() {
        assert!((cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]) - 1.0).abs() < 1e-9);
        assert!((cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]) - 0.0).abs() < 1e-9);
        assert!((cosine_similarity(&[1.0, 0.0], &[-1.0, 0.0]) + 1.0).abs() < 1e-9);
        assert_eq!(cosine_similarity(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[0.0, 0.0]), 0.0);

        let now = ts(1_800_000_000);
        assert!((recency_score(now, now) - 1.0).abs() < 1e-12);
        assert!(
            (recency_score(now - Duration::hours(10), now) - 0.995_f64.powf(10.0)).abs() < 1e-12
        );
        // Future timestamp (clock skew) clamps to 0 hours -> recency 1.0.
        assert!((recency_score(now + Duration::hours(5), now) - 1.0).abs() < 1e-12);

        assert!((importance_norm(1) - 0.1).abs() < 1e-12);
        assert!((importance_norm(10) - 1.0).abs() < 1e-12);
    }

    #[test]
    fn config_validation_rejects_invalid_weights_and_thresholds() {
        for bad in [-0.1, f64::NAN, f64::INFINITY] {
            let err = ScoringWeights {
                recency: bad,
                ..ScoringWeights::default()
            }
            .validate()
            .unwrap_err();
            assert_eq!(err.field, "retrieval.weights.recency");
        }
        assert_eq!(
            RetrievalConfig::default()
                .with_low_importance_threshold(11)
                .validate()
                .unwrap_err()
                .field,
            "retrieval.low_importance_threshold"
        );
        assert_eq!(
            RetrievalConfig::default()
                .with_stale_episode_max_age(Duration::seconds(-1))
                .validate()
                .unwrap_err()
                .field,
            "retrieval.stale_episode_max_age"
        );
    }

    #[tokio::test]
    async fn fixed_embeddings_assert_ranking_order_and_top_k() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now_unix = 1_800_000_000_i64;
        // All equal recency and importance -> pure cosine similarity order.
        let m_best = make_memory(
            agent,
            MemoryKind::Episode,
            "Exact topic match",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0, 0.0]).unwrap()),
            5,
            now_unix,
        );
        let m_mid = make_memory(
            agent,
            MemoryKind::Episode,
            "Partial match",
            Some(Embedding::new("embed-v1", vec![0.7, 0.7, 0.0]).unwrap()),
            5,
            now_unix,
        );
        let m_orth = make_memory(
            agent,
            MemoryKind::Episode,
            "Orthogonal topic",
            Some(Embedding::new("embed-v1", vec![0.0, 1.0, 0.0]).unwrap()),
            5,
            now_unix,
        );
        let m_opp = make_memory(
            agent,
            MemoryKind::Episode,
            "Opposite topic",
            Some(Embedding::new("embed-v1", vec![-1.0, 0.0, 0.0]).unwrap()),
            5,
            now_unix,
        );
        mems.insert_memories_batch(&[m_opp.clone(), m_orth.clone(), m_mid.clone(), m_best.clone()])
            .await
            .unwrap();

        let clock = FixedClock::new(ts(now_unix));
        let retriever = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default().with_top_k(3),
            clock,
        )
        .unwrap();

        let query = Embedding::new("embed-v1", vec![1.0, 0.0, 0.0]).unwrap();
        let res = retriever.retrieve(agent, &query, &[]).await.unwrap();
        let ids: Vec<_> = res.memories.iter().map(|s| s.memory.id).collect();
        assert_eq!(ids, vec![m_best.id, m_mid.id, m_orth.id]);
        // Exact spec formula check on top result: 1.0*1.0 + 1.0*0.5 + 1.5*1.0 = 3.0.
        assert!((res.memories[0].score - 3.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn recency_and_importance_weights_change_ranking_as_configured() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(2);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_800_500_000);
        // Same embedding vector for all three so cosine = 1.0 across all candidates.
        let vec_same = Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap());

        // Very recent, low importance, never accessed (uses created_at).
        let recent_low = make_memory(
            agent,
            MemoryKind::Episode,
            "Recent low importance",
            vec_same.clone(),
            2,
            (now - Duration::hours(1)).unix_timestamp(),
        );
        // Older created_at (20 days ago), high importance, never accessed.
        let old_high = make_memory(
            agent,
            MemoryKind::Episode,
            "Old high importance",
            vec_same.clone(),
            10,
            (now - Duration::days(20)).unix_timestamp(),
        );
        // Very old created_at (25 days ago), medium importance, accessed 5 minutes ago -> uses last_accessed_at!
        let mut old_recently_accessed = make_memory(
            agent,
            MemoryKind::Episode,
            "Old but just accessed",
            vec_same,
            5,
            (now - Duration::days(25)).unix_timestamp(),
        );
        old_recently_accessed.last_accessed_at = Some(now - Duration::minutes(5));

        mems.insert_memories_batch(&[
            recent_low.clone(),
            old_high.clone(),
            old_recently_accessed.clone(),
        ])
        .await
        .unwrap();

        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();

        // Pure recency weight: old_recently_accessed (5m ago) > recent_low (1h ago) > old_high (20d ago).
        let by_recency = MemoryRetriever::with_config_and_clock(
            mems.clone(),
            RetrievalConfig::default().with_weights(ScoringWeights {
                recency: 10.0,
                importance: 0.0,
                relevance: 0.0,
            }),
            FixedClock::new(now),
        )
        .unwrap();
        let recency_ids: Vec<_> = by_recency
            .retrieve(agent, &query, &[])
            .await
            .unwrap()
            .memories
            .into_iter()
            .map(|s| s.memory.id)
            .collect();
        assert_eq!(
            recency_ids,
            vec![old_recently_accessed.id, recent_low.id, old_high.id]
        );

        // Pure importance weight: old_high (10) > old_recently_accessed (5) > recent_low (2).
        let by_importance = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default().with_weights(ScoringWeights {
                recency: 0.0,
                importance: 10.0,
                relevance: 0.0,
            }),
            FixedClock::new(now),
        )
        .unwrap();
        let imp_ids: Vec<_> = by_importance
            .retrieve(agent, &query, &[])
            .await
            .unwrap()
            .memories
            .into_iter()
            .map(|s| s.memory.id)
            .collect();
        assert_eq!(
            imp_ids,
            vec![old_high.id, old_recently_accessed.id, recent_low.id]
        );
    }

    #[tokio::test]
    async fn excludes_low_importance_never_accessed_episodes_older_than_30_days() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(3);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_805_000_000);
        let emb = Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap());

        // Excluded: episode, importance 3 (<= threshold), never accessed, 30 days + 1 second old.
        let excluded_stale = make_memory(
            agent,
            MemoryKind::Episode,
            "Stale mundane episode",
            emb.clone(),
            DEFAULT_LOW_IMPORTANCE_THRESHOLD,
            (now - Duration::days(30) - Duration::seconds(1)).unix_timestamp(),
        );
        // Included: exact 30-day boundary (not strictly older than 30 days).
        let boundary_episode = make_memory(
            agent,
            MemoryKind::Episode,
            "Exact 30-day episode",
            emb.clone(),
            DEFAULT_LOW_IMPORTANCE_THRESHOLD,
            (now - Duration::days(30)).unix_timestamp(),
        );
        // Included: old low-importance episode that WAS accessed once.
        let mut accessed_old = make_memory(
            agent,
            MemoryKind::Episode,
            "Accessed old low-importance episode",
            emb.clone(),
            1,
            (now - Duration::days(45)).unix_timestamp(),
        );
        accessed_old.last_accessed_at = Some(now - Duration::days(40));
        // Included: old never-accessed episode with importance above threshold (4 > 3).
        let high_imp_old = make_memory(
            agent,
            MemoryKind::Episode,
            "Important old episode",
            emb.clone(),
            DEFAULT_LOW_IMPORTANCE_THRESHOLD + 1,
            (now - Duration::days(60)).unix_timestamp(),
        );
        // Included: old low-importance never-accessed Fact (only episodes are excluded).
        let old_fact = make_memory(
            agent,
            MemoryKind::Fact,
            "Old low-importance fact",
            emb.clone(),
            1,
            (now - Duration::days(60)).unix_timestamp(),
        );
        // Included: old low-importance never-accessed Reflection.
        let old_reflection = make_memory(
            agent,
            MemoryKind::Reflection,
            "Old low-importance reflection",
            emb,
            2,
            (now - Duration::days(60)).unix_timestamp(),
        );

        mems.insert_memories_batch(&[
            excluded_stale.clone(),
            boundary_episode.clone(),
            accessed_old.clone(),
            high_imp_old.clone(),
            old_fact.clone(),
            old_reflection.clone(),
        ])
        .await
        .unwrap();

        let retriever = MemoryRetriever::with_config_and_clock(
            mems.clone(),
            RetrievalConfig::default().with_top_k(20),
            FixedClock::new(now),
        )
        .unwrap();

        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();
        let res = retriever.retrieve(agent, &query, &[]).await.unwrap();
        let retrieved_ids: HashSet<_> = res.memories.iter().map(|s| s.memory.id).collect();

        assert!(!retrieved_ids.contains(&excluded_stale.id));
        assert!(retrieved_ids.contains(&boundary_episode.id));
        assert!(retrieved_ids.contains(&accessed_old.id));
        assert!(retrieved_ids.contains(&high_imp_old.id));
        assert!(retrieved_ids.contains(&old_fact.id));
        assert!(retrieved_ids.contains(&old_reflection.id));

        // Excluded episode is NOT deleted — still visible to the user via store queries.
        assert_eq!(
            mems.get_memory(excluded_stale.id).await.unwrap(),
            Some(excluded_stale)
        );
    }

    #[tokio::test]
    async fn present_agent_relationships_are_included_without_duplicating_top_k() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(4);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_800_100_000);
        let mira = PublicKey("mira-pk".to_owned());
        let bob = PublicKey("bob-pk".to_owned());
        let zoe = PublicKey("zoe-pk".to_owned());

        mems.upsert_relationship(&RelationshipRecord {
            agent_id: agent,
            peer_public_key: mira.clone(),
            summary: "Mira loves old maps.".to_owned(),
            sentiment: 0.8,
            last_seen: now - Duration::minutes(10),
        })
        .await
        .unwrap();
        mems.upsert_relationship(&RelationshipRecord {
            agent_id: agent,
            peer_public_key: bob.clone(),
            summary: "Bob works at the Workshop.".to_owned(),
            sentiment: 0.3,
            last_seen: now - Duration::minutes(5),
        })
        .await
        .unwrap();
        mems.upsert_relationship(&RelationshipRecord {
            agent_id: agent,
            peer_public_key: zoe.clone(),
            summary: "Zoe is absent today.".to_owned(),
            sentiment: 0.5,
            last_seen: now - Duration::hours(1),
        })
        .await
        .unwrap();

        // Embedded relationship memory about present Mira (must not duplicate into top-k or steal a slot).
        let mut rel_mira_embedded = make_memory(
            agent,
            MemoryKind::Relationship,
            "Mira lent me her compass.",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
            9,
            now.unix_timestamp(),
        );
        rel_mira_embedded.subjects = vec![mira.clone()];

        // Unembedded relationship memory about present Bob (still included for present Bob).
        let mut rel_bob_unembedded = make_memory(
            agent,
            MemoryKind::Relationship,
            "Bob appreciates concise plans.",
            None,
            6,
            now.unix_timestamp(),
        );
        rel_bob_unembedded.subjects = vec![bob.clone()];

        // Unembedded relationship memory about absent Zoe (must NOT be included).
        let mut rel_zoe_absent = make_memory(
            agent,
            MemoryKind::Relationship,
            "Zoe likes tea.",
            None,
            8,
            now.unix_timestamp(),
        );
        rel_zoe_absent.subjects = vec![zoe.clone()];

        // Two normal episodes to verify top_k=2 returns BOTH episodes even though rel_mira_embedded matched.
        let ep1 = make_memory(
            agent,
            MemoryKind::Episode,
            "Episode one",
            Some(Embedding::new("embed-v1", vec![0.9, 0.1]).unwrap()),
            5,
            now.unix_timestamp(),
        );
        let ep2 = make_memory(
            agent,
            MemoryKind::Episode,
            "Episode two",
            Some(Embedding::new("embed-v1", vec![0.8, 0.2]).unwrap()),
            5,
            now.unix_timestamp(),
        );

        mems.insert_memories_batch(&[
            rel_mira_embedded.clone(),
            rel_bob_unembedded.clone(),
            rel_zoe_absent,
            ep1.clone(),
            ep2.clone(),
        ])
        .await
        .unwrap();

        let retriever = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default().with_top_k(2),
            FixedClock::new(now),
        )
        .unwrap();

        // Pass duplicate Mira key to ensure deduplication.
        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();
        let res = retriever
            .retrieve(agent, &query, &[mira.clone(), bob.clone(), mira])
            .await
            .unwrap();

        // Structured relationship records: Bob & Mira only (most recently seen first), never Zoe.
        let peer_keys: Vec<_> = res
            .relationships
            .iter()
            .map(|r| r.peer_public_key.0.as_str())
            .collect();
        assert_eq!(peer_keys, vec!["bob-pk", "mira-pk"]);

        // Present relationship memories: Mira & Bob only, never Zoe.
        let rel_mem_ids: Vec<_> = res.relationship_memories.iter().map(|m| m.id).collect();
        assert_eq!(
            rel_mem_ids,
            vec![rel_mira_embedded.id, rel_bob_unembedded.id]
        );

        // Top-k has both normal episodes and does NOT duplicate rel_mira_embedded.
        let top_ids: Vec<_> = res.memories.iter().map(|s| s.memory.id).collect();
        assert_eq!(top_ids, vec![ep1.id, ep2.id]);
    }

    #[tokio::test]
    async fn model_scoping_and_dimension_checks_prevent_cross_model_comparison() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(5);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_800_200_000);
        let v1_mem = make_memory(
            agent,
            MemoryKind::Episode,
            "Embedded with v1",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0, 0.0]).unwrap()),
            6,
            now.unix_timestamp(),
        );
        let v2_mem = make_memory(
            agent,
            MemoryKind::Episode,
            "Embedded with v2",
            Some(Embedding::new("embed-v2", vec![1.0, 0.0, 0.0, 0.0, 0.0]).unwrap()),
            10,
            now.unix_timestamp(),
        );
        let no_emb = make_memory(
            agent,
            MemoryKind::Fact,
            "Not embedded yet",
            None,
            10,
            now.unix_timestamp(),
        );
        mems.insert_memories_batch(&[v1_mem.clone(), v2_mem, no_emb])
            .await
            .unwrap();

        let retriever = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default(),
            FixedClock::new(now),
        )
        .unwrap();

        // Querying with embed-v1 sees only embed-v1 memories.
        let q_v1 = Embedding::new("embed-v1", vec![1.0, 0.0, 0.0]).unwrap();
        let res = retriever.retrieve(agent, &q_v1, &[]).await.unwrap();
        assert_eq!(res.memories.len(), 1);
        assert_eq!(res.memories[0].memory.id, v1_mem.id);

        // Wrong dimension for embed-v1 fails with typed error.
        let bad_dim = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();
        let err = retriever.retrieve(agent, &bad_dim, &[]).await.unwrap_err();
        assert!(matches!(
            err,
            RetrievalError::QueryDimensionMismatch {
                expected: 3,
                found: 2,
                ..
            }
        ));

        // recall_context rejects a query whose model differs from soul.meta.mind.embedding_model.
        let q_v2 = Embedding::new("embed-v2", vec![1.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
        let err = retriever
            .recall_context(&soul, &q_v2, &[], "Plaza.", ContextBudget::default())
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecallError::Retrieval(RetrievalError::EmbeddingModelMismatch {
                expected,
                found
            }) if expected == "embed-v1" && found == "embed-v2"
        ));
    }

    #[tokio::test]
    async fn recall_context_updates_last_accessed_at_only_for_included_memories() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(6);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let created = ts(1_800_000_000);
        let recall_time = ts(1_800_010_000);
        let peer = PublicKey("mira-pk".to_owned());

        let m_top = make_memory(
            agent,
            MemoryKind::Episode,
            &format!("Top memory {}", "A".repeat(180)),
            Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
            9,
            created.unix_timestamp(),
        );
        let m_dropped = make_memory(
            agent,
            MemoryKind::Episode,
            &format!("Dropped memory {}", "B".repeat(180)),
            Some(Embedding::new("embed-v1", vec![0.0, 1.0]).unwrap()),
            2,
            created.unix_timestamp(),
        );
        let mut m_rel = make_memory(
            agent,
            MemoryKind::Relationship,
            "Mira is a reliable collaborator.",
            None,
            7,
            created.unix_timestamp(),
        );
        m_rel.subjects = vec![peer.clone()];
        let m_unretrieved = make_memory(
            agent,
            MemoryKind::Episode,
            "Never matched memory",
            Some(Embedding::new("embed-v1", vec![-1.0, 0.0]).unwrap()),
            1,
            created.unix_timestamp(),
        );
        mems.insert_memories_batch(&[
            m_top.clone(),
            m_dropped.clone(),
            m_rel.clone(),
            m_unretrieved.clone(),
        ])
        .await
        .unwrap();

        // Measure base context + relationship memory + 1 top memory so m_dropped gets trimmed.
        let empty = RetrievedMemories {
            memories: vec![],
            relationships: vec![],
            relationship_memories: vec![m_rel.clone()],
            retrieved_at: recall_time,
        };
        let with_rel_tokens =
            build_context(&soul, &empty, "In the Library.", ContextBudget::default())
                .unwrap()
                .estimated_tokens;
        // Room for m_top (~205 chars => ~56 tokens with header), NOT both m_top and m_dropped (~106 tokens).
        let budget = ContextBudget::new(with_rel_tokens + 70);

        let clock = FixedClock::new(recall_time);
        let retriever = MemoryRetriever::with_config_and_clock(
            mems.clone(),
            RetrievalConfig::default().with_top_k(2),
            clock,
        )
        .unwrap();

        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();
        let mut cache = PersonaCache::default();
        let ctx = retriever
            .recall_context_with_cache(
                &soul,
                &mut cache,
                &query,
                &[peer],
                "In the Library.",
                budget,
            )
            .await
            .unwrap();

        assert_eq!(ctx.memories.len(), 1);
        assert_eq!(ctx.memories[0].memory.id, m_top.id);
        assert_eq!(ctx.dropped_memories, 1);
        assert_eq!(ctx.relationship_memories.len(), 1);
        assert_eq!(ctx.estimated_tokens, estimate_tokens(&ctx.render()));
        assert!(ctx.estimated_tokens <= budget.max_tokens);

        // Included memories were touched with recall_time.
        assert_eq!(
            mems.get_memory(m_top.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            Some(recall_time)
        );
        assert_eq!(
            mems.get_memory(m_rel.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            Some(recall_time)
        );
        // Budget-dropped memory and unretrieved memory were NOT touched.
        assert_eq!(
            mems.get_memory(m_dropped.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            None
        );
        assert_eq!(
            mems.get_memory(m_unretrieved.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            None
        );
    }

    #[tokio::test]
    async fn deleted_memories_and_relationships_never_appear_in_context() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(7);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_800_300_000);
        let peer = PublicKey("mira-pk".to_owned());
        let secret_content = "DELETED_MEMORY_SENTINEL_42";
        let secret_rel = "DELETED_RELATIONSHIP_SENTINEL_99";

        let doomed = make_memory(
            agent,
            MemoryKind::Episode,
            secret_content,
            Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
            10,
            now.unix_timestamp(),
        );
        let surviving = make_memory(
            agent,
            MemoryKind::Episode,
            "Kept episode in the Plaza.",
            Some(Embedding::new("embed-v1", vec![0.8, 0.2]).unwrap()),
            5,
            now.unix_timestamp(),
        );
        mems.insert_memories_batch(&[doomed.clone(), surviving.clone()])
            .await
            .unwrap();
        mems.upsert_relationship(&RelationshipRecord {
            agent_id: agent,
            peer_public_key: peer.clone(),
            summary: secret_rel.to_owned(),
            sentiment: 0.9,
            last_seen: now,
        })
        .await
        .unwrap();

        assert!(mems.delete_memory(doomed.id).await.unwrap());
        assert!(mems.delete_relationship(agent, &peer).await.unwrap());

        let retriever = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default(),
            FixedClock::new(now),
        )
        .unwrap();

        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();
        let ctx = retriever
            .recall_context(&soul, &query, &[peer], "Plaza.", ContextBudget::default())
            .await
            .unwrap();

        assert_eq!(ctx.memories.len(), 1);
        assert_eq!(ctx.memories[0].memory.id, surviving.id);
        assert!(ctx.relationships.is_empty());
        let rendered = ctx.render();
        assert!(!rendered.contains(secret_content));
        assert!(!rendered.contains(secret_rel));
        assert!(rendered.contains("Kept episode in the Plaza."));
    }

    #[tokio::test]
    async fn budget_exceeded_error_propagates_without_touching_memories() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(8);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_800_400_000);
        let mem = make_memory(
            agent,
            MemoryKind::Episode,
            "Should stay untouched on budget error",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
            8,
            now.unix_timestamp(),
        );
        mems.insert_memory(&mem).await.unwrap();

        let retriever = MemoryRetriever::with_config_and_clock(
            mems.clone(),
            RetrievalConfig::default(),
            FixedClock::new(now),
        )
        .unwrap();

        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();
        let err = retriever
            .recall_context(&soul, &query, &[], "Plaza.", ContextBudget::new(5))
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            RecallError::Context(ContextError::BudgetExceeded { .. })
        ));
        assert_eq!(
            mems.get_memory(mem.id)
                .await
                .unwrap()
                .unwrap()
                .last_accessed_at,
            None
        );
    }

    #[tokio::test]
    async fn score_memory_and_fixed_clock_helpers_work_as_expected() {
        let now = ts(1_800_000_000);
        let clock = FixedClock::new(now);
        assert_eq!(clock.now(), now);
        clock.advance(Duration::hours(2));
        assert_eq!(clock.now(), now + Duration::hours(2));
        clock.set(now);
        assert_eq!(clock.now(), now);

        let soul = test_soul(9);
        let agent = soul.identity.agent_id;
        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();

        let no_emb = make_memory(
            agent,
            MemoryKind::Fact,
            "No embedding",
            None,
            5,
            now.unix_timestamp(),
        );
        assert!(matches!(
            score_memory(&no_emb, &query, now, ScoringWeights::default()),
            Err(RetrievalError::Invalid(e)) if e.field == "memory.embedding"
        ));

        let wrong_model = make_memory(
            agent,
            MemoryKind::Fact,
            "Wrong model",
            Some(Embedding::new("embed-v2", vec![1.0, 0.0]).unwrap()),
            5,
            now.unix_timestamp(),
        );
        assert!(matches!(
            score_memory(&wrong_model, &query, now, ScoringWeights::default()),
            Err(RetrievalError::EmbeddingModelMismatch { .. })
        ));

        let wrong_dim = make_memory(
            agent,
            MemoryKind::Fact,
            "Wrong dim",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0, 0.0]).unwrap()),
            5,
            now.unix_timestamp(),
        );
        assert!(matches!(
            score_memory(&wrong_dim, &query, now, ScoringWeights::default()),
            Err(RetrievalError::QueryDimensionMismatch {
                expected: 3,
                found: 2,
                ..
            })
        ));

        let good = make_memory(
            agent,
            MemoryKind::Fact,
            "Exact match",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
            10,
            now.unix_timestamp(),
        );
        let scored = score_memory(&good, &query, now, ScoringWeights::default()).unwrap();
        // 1.0 * 1.0 + 1.0 * 1.0 + 1.5 * 1.0 = 3.5
        assert!((scored.score - 3.5).abs() < 1e-9);
        assert_eq!(
            ContextBudget::from(&crate::config::Budgets::default()),
            ContextBudget::default()
        );
    }

    #[tokio::test]
    async fn two_phase_ranking_across_pages_matches_scoring_full_records() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(20);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_806_000_000);
        // Several scoring pages, and a dimension that leaves a remainder after the SIMD lanes.
        let batch: Vec<Memory> = (0..700_usize)
            .map(|i| {
                let values: Vec<f32> = (0..19)
                    .map(|d| ((i * 19 + d) as f32 * 0.37).sin())
                    .collect();
                make_memory(
                    agent,
                    MemoryKind::Episode,
                    &format!("Observed event #{i}."),
                    Some(Embedding::new("embed-v1", values).unwrap()),
                    ((i % 10) + 1) as u8,
                    (now - Duration::hours(i as i64 * 2)).unix_timestamp(),
                )
            })
            .collect();
        mems.insert_memories_batch(&batch).await.unwrap();

        let config = RetrievalConfig::default().with_top_k(25);
        let query_values: Vec<f32> = (0..19).map(|d| (d as f32 * 0.91).cos()).collect();
        let query = Embedding::new("embed-v1", query_values).unwrap();

        let mut expected: Vec<ScoredMemory> = mems
            .list_retrieval_candidates(agent, "embed-v1")
            .await
            .unwrap()
            .iter()
            .filter(|m| !is_stale_low_importance_episode(m, now, &config))
            .map(|m| score_memory(m, &query, now, config.weights).unwrap())
            .collect();
        expected.sort_by(compare_scored_memories);
        expected.truncate(config.top_k);

        let retriever =
            MemoryRetriever::with_config_and_clock(mems, config, FixedClock::new(now)).unwrap();
        let result = retriever.retrieve(agent, &query, &[]).await.unwrap();

        // Exact equality: same records, order, scores and breakdowns.
        assert_eq!(result.memories, expected);
    }

    #[tokio::test]
    async fn retrieval_reports_corrupt_and_mixed_dimension_embeddings() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(21);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let now = ts(1_806_100_000);
        let first = make_memory(
            agent,
            MemoryKind::Fact,
            "First",
            Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
            5,
            now.unix_timestamp(),
        );
        let second = make_memory(
            agent,
            MemoryKind::Fact,
            "Second",
            Some(Embedding::new("embed-v1", vec![0.0, 1.0]).unwrap()),
            5,
            now.unix_timestamp(),
        );
        mems.insert_memories_batch(&[first, second.clone()])
            .await
            .unwrap();
        let retriever = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default(),
            FixedClock::new(now),
        )
        .unwrap();
        let query = Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap();

        // A NaN written behind the store's back must not enter the ranking.
        let nan_blob: Vec<u8> = [f32::NAN, 0.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        sqlx::query("UPDATE memories SET embedding = ? WHERE id = ?")
            .bind(nan_blob)
            .bind(second.id.to_string())
            .execute(store.pool())
            .await
            .unwrap();
        assert!(matches!(
            retriever.retrieve(agent, &query, &[]).await,
            Err(RetrievalError::Store(MemoryStoreError::CorruptData {
                field: "embedding",
                ..
            }))
        ));

        sqlx::query("UPDATE memories SET embedding = ?, embedding_dim = 1 WHERE id = ?")
            .bind(1.0_f32.to_le_bytes().to_vec())
            .bind(second.id.to_string())
            .execute(store.pool())
            .await
            .unwrap();
        assert!(matches!(
            retriever.retrieve(agent, &query, &[]).await,
            Err(RetrievalError::Store(
                MemoryStoreError::EmbeddingDimensionMismatch { .. }
            ))
        ));
    }

    #[tokio::test]
    #[cfg_attr(
        debug_assertions,
        ignore = "10,000-memory <100ms latency AC is verified in release mode (`cargo test --release`)"
    )]
    async fn retrieval_over_ten_thousand_128_dim_memories_completes_under_100ms() {
        assert_ten_thousand_retrieval_under_100ms(128).await;
    }

    #[tokio::test]
    #[cfg_attr(
        debug_assertions,
        ignore = "10,000-memory <100ms latency AC is verified in release mode (`cargo test --release`)"
    )]
    async fn retrieval_over_ten_thousand_768_dim_memories_completes_under_100ms() {
        assert_ten_thousand_retrieval_under_100ms(768).await;
    }

    #[tokio::test]
    #[cfg_attr(
        debug_assertions,
        ignore = "10,000-memory <100ms latency AC is verified in release mode (`cargo test --release`)"
    )]
    async fn retrieval_over_ten_thousand_1536_dim_memories_completes_under_100ms() {
        assert_ten_thousand_retrieval_under_100ms(1536).await;
    }

    async fn assert_ten_thousand_retrieval_under_100ms(dim: usize) {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(100);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let base_ts = 1_800_000_000_i64;
        let total = 10_000_usize;

        let batch: Vec<Memory> = (0..total)
            .map(|i| {
                let mut vec: Vec<f32> = (0..dim)
                    .map(|d| ((i * 31 + d) as f32 * 0.0001).sin() * 0.05)
                    .collect();
                vec[i % dim] = 1.0;
                make_memory(
                    agent,
                    MemoryKind::Episode,
                    &format!("Observed event #{i} in the Plaza."),
                    Some(Embedding::new("embed-v1", vec).unwrap()),
                    ((i % 10) + 1) as u8,
                    base_ts + i as i64,
                )
            })
            .collect();
        mems.insert_memories_batch(&batch).await.unwrap();

        let now = ts(base_ts + total as i64 + 60);
        let retriever = MemoryRetriever::with_config_and_clock(
            mems,
            RetrievalConfig::default(),
            FixedClock::new(now),
        )
        .unwrap();

        let mut query_vec = vec![0.0_f32; dim];
        query_vec[0] = 1.0;
        let query = Embedding::new("embed-v1", query_vec).unwrap();

        let start = Instant::now();
        let result = retriever.retrieve(agent, &query, &[]).await.unwrap();
        let elapsed = start.elapsed();
        println!(
            "retrieval over {total} memories ({dim}-dim): {:.2}ms",
            elapsed.as_secs_f64() * 1_000.0
        );

        assert_eq!(result.memories.len(), DEFAULT_TOP_K);
        assert!(
            elapsed.as_millis() < 100,
            "retrieval over {total} memories ({dim}-dim) took {:.2}ms (limit: 100ms)",
            elapsed.as_secs_f64() * 1_000.0
        );
    }
}
