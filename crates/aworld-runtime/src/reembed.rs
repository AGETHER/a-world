//! Background re-embedding job after an embedding model change (ROADMAP D17, MVP-10).
//!
//! When an agent's configured embedding model changes, existing memories still carry the old
//! model name and vector dimension. This job re-embeds all memories whose `embedding_model` is
//! `NULL` or differs from `target_model`, committing one batch at a time so work is resumable
//! after interruptions and idempotent when re-run.
//!
//! Until every memory is migrated, [`crate::MemoryStore::list_retrieval_candidates`] returns
//! only memories embedded with `target_model`, ensuring vectors from different models are never
//! compared.
//!
//! The job depends only on the small [`Embedder`] trait (no LLM or network dependency in this
//! crate); MVP-17 backs [`Embedder`] with `aworld_mind::LlmProvider`.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use aworld_core::ValidationError;
use aworld_core::memory::{Embedding, MemoryId, limits};
use aworld_core::soul::AgentId;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tracing::Instrument;

use crate::memory_store::{MemoryStore, MemoryStoreError};
use crate::telemetry;

/// Default number of memories re-embedded per batch.
pub const DEFAULT_BATCH_SIZE: usize = 64;

/// Failure returned by an [`Embedder`] backend.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("embedding backend failed: {0}")]
pub struct EmbedError(pub String);

impl EmbedError {
    /// Creates an [`EmbedError`] with a message that contains no secrets.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

/// Boxed future returned by [`Embedder::embed`].
pub type EmbedFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<Vec<f32>>, EmbedError>> + Send + 'a>>;

/// Minimal embedding interface used by [`ReembedJob`].
///
/// Decouples memory persistence from LLM providers and transport code; MVP-17 adapts
/// `aworld_mind::LlmProvider` to this trait.
pub trait Embedder: Send + Sync {
    /// Returns one embedding vector per input text, in input order.
    fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a>;
}

impl<T: Embedder + ?Sized> Embedder for &T {
    fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
        (**self).embed(texts)
    }
}

impl<T: Embedder + ?Sized> Embedder for Box<T> {
    fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
        (**self).embed(texts)
    }
}

impl<T: Embedder + ?Sized> Embedder for Arc<T> {
    fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
        (**self).embed(texts)
    }
}

/// Adapts any [`aworld_mind::LlmProvider`] to [`Embedder`] so [`ReembedJob`] can run against
/// real and mock providers (MVP-17).
#[derive(Debug, Clone)]
pub struct LlmProviderEmbedder<P> {
    provider: P,
}

impl<P> LlmProviderEmbedder<P> {
    /// Wraps `provider` as an [`Embedder`].
    pub fn new(provider: P) -> Self {
        Self { provider }
    }

    /// Returns a reference to the wrapped provider.
    pub fn provider(&self) -> &P {
        &self.provider
    }

    /// Consumes the adapter and returns the wrapped provider.
    pub fn into_inner(self) -> P {
        self.provider
    }
}

impl<P: aworld_mind::LlmProvider> Embedder for LlmProviderEmbedder<P> {
    fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
        Box::pin(async move {
            self.provider
                .embed(texts)
                .await
                .map_err(|err| EmbedError::new(err.to_string()))
        })
    }
}

/// Errors returned by [`ReembedJob`].
#[derive(Debug, thiserror::Error)]
pub enum ReembedError {
    /// Invalid job configuration or invalid embedding returned by the backend.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Local memory store error (including dimension mismatches).
    #[error(transparent)]
    Store(#[from] MemoryStoreError),
    /// Local usage accounting failed before an embedding request.
    #[error(transparent)]
    Budget(#[from] crate::BudgetError),
    /// The embedding backend returned an error.
    #[error(transparent)]
    Embed(#[from] EmbedError),
    /// The embedding backend returned a different number of vectors than input texts.
    #[error("embedding backend returned {found} vectors for {expected} memories")]
    BatchLengthMismatch {
        /// Number of memories in the batch.
        expected: usize,
        /// Number of vectors returned by the backend.
        found: usize,
    },
    /// The background job was cancelled between batches.
    #[error("re-embedding job cancelled")]
    Cancelled,
    /// The background task aborted unexpectedly.
    #[error("re-embedding background task failed to join")]
    TaskPanicked,
}

/// Configuration for [`ReembedJob`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReembedConfig {
    /// Target embedding model name.
    pub target_model: String,
    /// Number of memories processed per batch (must be at least 1).
    pub batch_size: usize,
}

impl ReembedConfig {
    /// Creates a config with [`DEFAULT_BATCH_SIZE`].
    pub fn new(target_model: impl Into<String>) -> Self {
        Self {
            target_model: target_model.into(),
            batch_size: DEFAULT_BATCH_SIZE,
        }
    }

    /// Sets the batch size.
    #[must_use]
    pub fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = batch_size;
        self
    }

    /// Validates the model name and batch size.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.target_model.trim().is_empty() {
            return Err(ValidationError::new(
                "reembed.target_model",
                "must not be blank",
            ));
        }
        if self.target_model.chars().count() > limits::MODEL_NAME {
            return Err(ValidationError::new(
                "reembed.target_model",
                format!("must be at most {} characters", limits::MODEL_NAME),
            ));
        }
        if self.batch_size == 0 {
            return Err(ValidationError::new(
                "reembed.batch_size",
                "must be at least 1",
            ));
        }
        Ok(())
    }
}

/// Outcome of processing a single re-embedding batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchOutcome {
    /// Number of memories updated in this batch.
    pub processed: u64,
    /// Number of memories still waiting to be re-embedded for `target_model`.
    pub remaining: u64,
    /// `true` when no pending memories remain.
    pub finished: bool,
}

/// Cumulative progress of a [`ReembedJob`] run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReembedProgress {
    /// Memories re-embedded during this run.
    pub reembedded: u64,
    /// Batches processed during this run.
    pub batches: u64,
    /// Memories still pending for `target_model` (0 when complete).
    pub remaining: u64,
}

/// Resumable, idempotent job that re-embeds an agent's memories for a new model (ROADMAP D17).
#[derive(Debug, Clone)]
pub struct ReembedJob {
    store: MemoryStore,
    agent_id: AgentId,
    config: ReembedConfig,
}

impl ReembedJob {
    /// Creates a validated re-embedding job for `agent_id`.
    pub fn new(
        store: MemoryStore,
        agent_id: AgentId,
        config: ReembedConfig,
    ) -> Result<Self, ReembedError> {
        config.validate()?;
        Ok(Self {
            store,
            agent_id,
            config,
        })
    }

    /// Owning agent of this job.
    pub fn agent_id(&self) -> AgentId {
        self.agent_id
    }

    /// Target embedding model name.
    pub fn target_model(&self) -> &str {
        &self.config.target_model
    }

    /// Processes at most `batch_size` pending memories whose `embedding_model` is missing or
    /// differs from `target_model`.
    pub async fn run_next_batch(
        &self,
        embedder: &dyn Embedder,
    ) -> Result<BatchOutcome, ReembedError> {
        let pending = self
            .store
            .list_pending_reembed_batch(
                self.agent_id,
                &self.config.target_model,
                self.config.batch_size,
            )
            .await?;

        if pending.is_empty() {
            return Ok(BatchOutcome {
                processed: 0,
                remaining: 0,
                finished: true,
            });
        }

        let texts: Vec<String> = pending.iter().map(|m| m.content.clone()).collect();
        self.store
            .budgets()
            .record_embed_call(self.agent_id, time::OffsetDateTime::now_utc())
            .await?;
        let vectors = embedder.embed(&texts).await?;
        if vectors.len() != pending.len() {
            return Err(ReembedError::BatchLengthMismatch {
                expected: pending.len(),
                found: vectors.len(),
            });
        }

        let mut updates: Vec<(MemoryId, Embedding)> = Vec::with_capacity(pending.len());
        for (memory, vector) in pending.into_iter().zip(vectors) {
            let embedding = Embedding::new(&self.config.target_model, vector)?;
            updates.push((memory.id, embedding));
        }

        let processed = self
            .store
            .update_embeddings_batch(self.agent_id, &updates)
            .await?;
        let remaining = self
            .store
            .count_pending_reembed(self.agent_id, &self.config.target_model)
            .await?;

        tracing::debug!(
            target_model = %self.config.target_model,
            processed,
            remaining,
            "re-embedded memory batch"
        );

        Ok(BatchOutcome {
            processed,
            remaining,
            finished: remaining == 0,
        })
    }

    /// Runs batches sequentially until all of the agent's memories use `target_model`.
    pub async fn run_to_completion(
        &self,
        embedder: &dyn Embedder,
    ) -> Result<ReembedProgress, ReembedError> {
        let span = telemetry::agent_span(&self.agent_id.to_string());
        async {
            let mut progress = ReembedProgress {
                reembedded: 0,
                batches: 0,
                remaining: self
                    .store
                    .count_pending_reembed(self.agent_id, &self.config.target_model)
                    .await?,
            };
            if progress.remaining == 0 {
                return Ok(progress);
            }
            loop {
                let outcome = self.run_next_batch(embedder).await?;
                if outcome.processed > 0 || !outcome.finished {
                    progress.reembedded += outcome.processed;
                    progress.batches += 1;
                }
                progress.remaining = outcome.remaining;
                if outcome.finished {
                    tracing::info!(
                        target_model = %self.config.target_model,
                        reembedded = progress.reembedded,
                        batches = progress.batches,
                        "re-embedding completed"
                    );
                    return Ok(progress);
                }
            }
        }
        .instrument(span)
        .await
    }

    /// Spawns this job on the Tokio runtime so it runs in the background.
    ///
    /// Cancellation stops cleanly between batches; already-committed batches remain persisted
    /// so a subsequent job resumes from where this one stopped.
    pub fn spawn(self, embedder: Arc<dyn Embedder>) -> ReembedHandle {
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (progress_tx, progress_rx) = watch::channel(ReembedProgress::default());
        let span = telemetry::agent_span(&self.agent_id.to_string());

        let join = tokio::spawn(
            async move {
                let mut progress = ReembedProgress {
                    reembedded: 0,
                    batches: 0,
                    remaining: self
                        .store
                        .count_pending_reembed(self.agent_id, &self.config.target_model)
                        .await?,
                };
                let _ = progress_tx.send(progress);
                if progress.remaining == 0 {
                    return Ok(progress);
                }
                loop {
                    if *cancel_rx.borrow() {
                        tracing::info!(
                            target_model = %self.config.target_model,
                            reembedded = progress.reembedded,
                            remaining = progress.remaining,
                            "re-embedding cancelled"
                        );
                        return Err(ReembedError::Cancelled);
                    }
                    let outcome = self.run_next_batch(embedder.as_ref()).await?;
                    if outcome.processed > 0 || !outcome.finished {
                        progress.reembedded += outcome.processed;
                        progress.batches += 1;
                    }
                    progress.remaining = outcome.remaining;
                    let _ = progress_tx.send(progress);
                    if outcome.finished {
                        tracing::info!(
                            target_model = %self.config.target_model,
                            reembedded = progress.reembedded,
                            batches = progress.batches,
                            "background re-embedding completed"
                        );
                        return Ok(progress);
                    }
                }
            }
            .instrument(span),
        );

        ReembedHandle {
            cancel_tx,
            progress_rx,
            join,
        }
    }
}

/// Handle to a background [`ReembedJob`] spawned via [`ReembedJob::spawn`].
pub struct ReembedHandle {
    cancel_tx: watch::Sender<bool>,
    progress_rx: watch::Receiver<ReembedProgress>,
    join: JoinHandle<Result<ReembedProgress, ReembedError>>,
}

impl ReembedHandle {
    /// Requests graceful cancellation after the current batch finishes.
    pub fn cancel(&self) {
        let _ = self.cancel_tx.send(true);
    }

    /// Latest progress snapshot reported by the background task.
    pub fn progress(&self) -> ReembedProgress {
        *self.progress_rx.borrow()
    }

    /// Awaits completion of the background job.
    pub async fn wait(self) -> Result<ReembedProgress, ReembedError> {
        self.join.await.map_err(|_| ReembedError::TaskPanicked)?
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use aworld_core::memory::{Embedding, MemoryKind};

    use super::*;
    use crate::memory_store::tests::{make_memory, test_soul};
    use crate::store::Store;

    /// Deterministic fake embedder for tests (no LLM or network calls).
    struct FakeEmbedder {
        dim: usize,
        fail_on_call: Option<usize>,
        calls: AtomicUsize,
        seen_batches: Mutex<Vec<Vec<String>>>,
    }

    impl FakeEmbedder {
        fn new(dim: usize) -> Self {
            Self {
                dim,
                fail_on_call: None,
                calls: AtomicUsize::new(0),
                seen_batches: Mutex::new(Vec::new()),
            }
        }

        fn failing_on_call(dim: usize, call_index: usize) -> Self {
            Self {
                dim,
                fail_on_call: Some(call_index),
                calls: AtomicUsize::new(0),
                seen_batches: Mutex::new(Vec::new()),
            }
        }

        fn call_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl Embedder for FakeEmbedder {
        fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
            let dim = self.dim;
            let call_idx = self.calls.fetch_add(1, Ordering::SeqCst);
            let should_fail = self.fail_on_call == Some(call_idx);
            let batch_copy = texts.to_vec();
            if let Ok(mut guard) = self.seen_batches.lock() {
                guard.push(batch_copy.clone());
            }
            Box::pin(async move {
                if should_fail {
                    return Err(EmbedError::new("transient backend outage"));
                }
                let vectors = batch_copy
                    .iter()
                    .enumerate()
                    .map(|(i, text)| {
                        let base = (text.len() + i) as f32 * 0.01;
                        (0..dim).map(|d| base + d as f32).collect()
                    })
                    .collect();
                Ok(vectors)
            })
        }
    }

    #[tokio::test]
    async fn model_change_never_mixes_models_in_retrieval_candidates() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        // Seed 5 memories with model-v1 (dim 3) and 1 unembedded memory.
        let mut initial = Vec::new();
        for i in 0..5 {
            initial.push(make_memory(
                agent,
                MemoryKind::Episode,
                &format!("Old episode {i}"),
                Some(Embedding::new("model-v1", vec![1.0, i as f32, 0.5]).unwrap()),
                5,
                1_800_000_000 + i,
            ));
        }
        initial.push(make_memory(
            agent,
            MemoryKind::Fact,
            "Unembedded fact",
            None,
            7,
            1_800_000_010,
        ));
        mems.insert_memories_batch(&initial).await.unwrap();

        // Switch agent to model-v2 (dim 5). Before re-embedding starts, model-v2 candidates = 0.
        assert!(
            mems.list_retrieval_candidates(agent, "model-v2")
                .await
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            mems.list_retrieval_candidates(agent, "model-v1")
                .await
                .unwrap()
                .len(),
            5
        );

        let job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("model-v2").with_batch_size(2),
        )
        .unwrap();
        let embedder = FakeEmbedder::new(5);

        // Step batch by batch, asserting invariant at every intermediate point.
        let mut expected_migrated = 0_usize;
        loop {
            let outcome = job.run_next_batch(&embedder).await.unwrap();
            expected_migrated += outcome.processed as usize;

            let v2_candidates = mems
                .list_retrieval_candidates(agent, "model-v2")
                .await
                .unwrap();
            assert_eq!(v2_candidates.len(), expected_migrated);
            for candidate in &v2_candidates {
                let emb = candidate.embedding.as_ref().unwrap();
                assert_eq!(emb.model, "model-v2");
                assert_eq!(emb.dimension(), 5);
            }

            let v1_candidates = mems
                .list_retrieval_candidates(agent, "model-v1")
                .await
                .unwrap();
            for candidate in &v1_candidates {
                let emb = candidate.embedding.as_ref().unwrap();
                assert_eq!(emb.model, "model-v1");
                assert_eq!(emb.dimension(), 3);
            }
            // No candidate appears in both lists.
            assert!(
                v2_candidates
                    .iter()
                    .all(|v2| v1_candidates.iter().all(|v1| v1.id != v2.id))
            );

            if outcome.finished {
                break;
            }
        }

        // All 6 memories now embedded with model-v2 (dim 5); 0 remain on model-v1.
        assert_eq!(
            mems.list_retrieval_candidates(agent, "model-v2")
                .await
                .unwrap()
                .len(),
            6
        );
        assert!(
            mems.list_retrieval_candidates(agent, "model-v1")
                .await
                .unwrap()
                .is_empty()
        );
        let counts: (i64, i64) = sqlx::query_as(
            "SELECT SUM(chat_calls), SUM(embed_calls) FROM agent_usage_daily WHERE agent_id = ?",
        )
        .bind(agent.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert_eq!(counts, (0, 3));
    }

    #[tokio::test]
    async fn reembed_job_is_resumable_and_idempotent() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let batch: Vec<_> = (0..5)
            .map(|i| {
                make_memory(
                    agent,
                    MemoryKind::Episode,
                    &format!("Memory {i}"),
                    Some(Embedding::new("model-v1", vec![0.1, 0.2]).unwrap()),
                    5,
                    1_800_000_000 + i,
                )
            })
            .collect();
        mems.insert_memories_batch(&batch).await.unwrap();

        let job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("model-v2").with_batch_size(2),
        )
        .unwrap();

        // Fail on the 2nd call (index 1): first batch of 2 commits, second batch fails.
        let flaky = FakeEmbedder::failing_on_call(4, 1);
        let err = job.run_to_completion(&flaky).await.unwrap_err();
        assert!(matches!(err, ReembedError::Embed(_)));
        assert_eq!(
            mems.count_pending_reembed(agent, "model-v2").await.unwrap(),
            3
        );
        assert_eq!(
            mems.list_retrieval_candidates(agent, "model-v2")
                .await
                .unwrap()
                .len(),
            2
        );

        // Resume with a healthy embedder: only the remaining 3 memories (2 batches) are processed.
        let healthy = FakeEmbedder::new(4);
        let progress = job.run_to_completion(&healthy).await.unwrap();
        assert_eq!(
            progress,
            ReembedProgress {
                reembedded: 3,
                batches: 2,
                remaining: 0,
            }
        );
        assert_eq!(healthy.call_count(), 2);

        // Re-running is idempotent: zero embedder calls.
        let second_run = job.run_to_completion(&healthy).await.unwrap();
        assert_eq!(
            second_run,
            ReembedProgress {
                reembedded: 0,
                batches: 0,
                remaining: 0,
            }
        );
        assert_eq!(healthy.call_count(), 2);
    }

    #[tokio::test]
    async fn background_spawn_completes_and_handles_concurrent_delete() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let items: Vec<_> = (0..6)
            .map(|i| {
                make_memory(
                    agent,
                    MemoryKind::Episode,
                    &format!("Bg memory {i}"),
                    Some(Embedding::new("model-v1", vec![1.0, 2.0]).unwrap()),
                    5,
                    1_800_000_000 + i,
                )
            })
            .collect();
        mems.insert_memories_batch(&items).await.unwrap();

        // Delete one memory before spawning; ensure it is never resurrected.
        let deleted_id = items[0].id;
        assert!(mems.delete_memory(deleted_id).await.unwrap());

        let job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("model-v2").with_batch_size(2),
        )
        .unwrap();
        let handle = job.spawn(Arc::new(FakeEmbedder::new(3)));
        let progress = handle.wait().await.unwrap();
        assert_eq!(progress.reembedded, 5);
        assert_eq!(progress.remaining, 0);
        assert_eq!(mems.get_memory(deleted_id).await.unwrap(), None);
        assert_eq!(
            mems.list_retrieval_candidates(agent, "model-v2")
                .await
                .unwrap()
                .len(),
            5
        );
    }

    #[tokio::test]
    async fn reembed_rejects_inconsistent_dimensions_and_bad_config() {
        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        assert!(matches!(
            ReembedJob::new(mems.clone(), agent, ReembedConfig::new("  ")),
            Err(ReembedError::Invalid(e)) if e.field == "reembed.target_model"
        ));
        assert!(matches!(
            ReembedJob::new(
                mems.clone(),
                agent,
                ReembedConfig::new("model-v2").with_batch_size(0)
            ),
            Err(ReembedError::Invalid(e)) if e.field == "reembed.batch_size"
        ));

        // Seed two memories with model-v1; re-embed first with dim 4, then try dim 6 on second.
        let m1 = make_memory(
            agent,
            MemoryKind::Episode,
            "first",
            Some(Embedding::new("model-v1", vec![1.0, 2.0]).unwrap()),
            5,
            1_800_000_001,
        );
        let m2 = make_memory(
            agent,
            MemoryKind::Episode,
            "second",
            Some(Embedding::new("model-v1", vec![3.0, 4.0]).unwrap()),
            5,
            1_800_000_002,
        );
        mems.insert_memories_batch(&[m1, m2]).await.unwrap();

        let job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("model-v2").with_batch_size(1),
        )
        .unwrap();
        job.run_next_batch(&FakeEmbedder::new(4)).await.unwrap();
        let err = job.run_next_batch(&FakeEmbedder::new(6)).await.unwrap_err();
        assert!(matches!(
            err,
            ReembedError::Store(MemoryStoreError::EmbeddingDimensionMismatch {
                expected: 4,
                found: 6,
                ..
            })
        ));
    }

    #[tokio::test]
    async fn reembed_handles_batch_length_mismatch_mid_batch_delete_and_cancel() {
        struct ShortEmbedder;
        impl Embedder for ShortEmbedder {
            fn embed<'a>(&'a self, _texts: &'a [String]) -> EmbedFuture<'a> {
                Box::pin(async { Ok(vec![vec![1.0, 2.0]]) })
            }
        }

        struct DeletingEmbedder {
            store: MemoryStore,
            target: MemoryId,
        }
        impl Embedder for DeletingEmbedder {
            fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
                let store = self.store.clone();
                let target = self.target;
                let count = texts.len();
                Box::pin(async move {
                    let _ = store.delete_memory(target).await;
                    Ok((0..count).map(|i| vec![i as f32, 1.0]).collect())
                })
            }
        }

        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(1);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let items: Vec<_> = (0..4)
            .map(|i| {
                make_memory(
                    agent,
                    MemoryKind::Episode,
                    &format!("Item {i}"),
                    Some(Embedding::new("model-v1", vec![0.5, 0.5]).unwrap()),
                    5,
                    1_800_000_000 + i,
                )
            })
            .collect();
        mems.insert_memories_batch(&items).await.unwrap();

        let job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("model-v2").with_batch_size(2),
        )
        .unwrap();

        // Backend returns 1 vector for 2 memories -> BatchLengthMismatch.
        let err = job.run_next_batch(&ShortEmbedder).await.unwrap_err();
        assert!(matches!(
            err,
            ReembedError::BatchLengthMismatch {
                expected: 2,
                found: 1
            }
        ));

        // Memory deleted while embedder call is in flight is NOT resurrected.
        let pending_before = mems
            .list_pending_reembed_batch(agent, "model-v2", 2)
            .await
            .unwrap();
        let target_id = pending_before[0].id;
        let deleting_embedder = DeletingEmbedder {
            store: mems.clone(),
            target: target_id,
        };
        let outcome = job.run_next_batch(&deleting_embedder).await.unwrap();
        assert_eq!(outcome.processed, 1);
        assert_eq!(mems.get_memory(target_id).await.unwrap(), None);

        // Background handle cancelled before processing remaining batches returns Cancelled.
        let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        struct GatedEmbedder {
            started: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
            release: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
        }
        impl Embedder for GatedEmbedder {
            fn embed<'a>(&'a self, texts: &'a [String]) -> EmbedFuture<'a> {
                let started = self.started.lock().ok().and_then(|mut g| g.take());
                let release = self.release.lock().ok().and_then(|mut g| g.take());
                let count = texts.len();
                Box::pin(async move {
                    if let Some(tx) = started {
                        let _ = tx.send(());
                    }
                    if let Some(rx) = release {
                        let _ = rx.await;
                    }
                    Ok((0..count).map(|i| vec![i as f32, 2.0]).collect())
                })
            }
        }

        let gated = Arc::new(GatedEmbedder {
            started: Mutex::new(Some(started_tx)),
            release: Mutex::new(Some(release_rx)),
        });
        let single_batch_job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("model-v2").with_batch_size(1),
        )
        .unwrap();
        let handle = single_batch_job.clone().spawn(gated);
        started_rx.await.unwrap();
        handle.cancel();
        let _ = release_tx.send(());
        let err = handle.wait().await.unwrap_err();
        assert!(matches!(err, ReembedError::Cancelled));

        // 1 item was committed before cancellation; 1 remains pending and finishes on resume.
        assert_eq!(
            mems.count_pending_reembed(agent, "model-v2").await.unwrap(),
            1
        );
        let resumed = single_batch_job
            .run_to_completion(&FakeEmbedder::new(2))
            .await
            .unwrap();
        assert_eq!(resumed.reembedded, 1);
        assert_eq!(resumed.remaining, 0);
    }

    #[tokio::test]
    async fn llm_provider_embedder_drives_reembed_job_and_maps_errors() {
        use aworld_mind::{MockEmbeddingBatch, MockProvider, ProviderError};

        let store = Store::open_in_memory().await.unwrap();
        let soul = test_soul(7);
        let agent = soul.identity.agent_id;
        store.insert_soul(&soul).await.unwrap();
        let mems = store.memories();

        let old = Embedding::new("old-model", vec![1.0, 0.0]).unwrap();
        for i in 0..3 {
            mems.insert_memory(&make_memory(
                agent,
                MemoryKind::Episode,
                &format!("episode {i}"),
                Some(old.clone()),
                5,
                1_800_000_000 + i,
            ))
            .await
            .unwrap();
        }

        let mock = MockProvider::with_embeddings([
            Ok(MockEmbeddingBatch::from(vec![
                vec![0.1, 0.2, 0.3],
                vec![0.4, 0.5, 0.6],
            ])),
            Err(ProviderError::Timeout),
            Ok(MockEmbeddingBatch::from(vec![vec![0.7, 0.8, 0.9]])),
        ]);
        let embedder = LlmProviderEmbedder::new(&mock);

        let job = ReembedJob::new(
            mems.clone(),
            agent,
            ReembedConfig::new("new-model").with_batch_size(2),
        )
        .unwrap();

        let err = job.run_to_completion(&embedder).await.unwrap_err();
        assert!(matches!(
            err,
            ReembedError::Embed(EmbedError(ref msg)) if msg.contains("timed out")
        ));
        assert_eq!(
            mems.count_pending_reembed(agent, "new-model")
                .await
                .unwrap(),
            1
        );

        let progress = job.run_to_completion(&embedder).await.unwrap();
        assert_eq!(progress.reembedded, 1);
        assert_eq!(progress.remaining, 0);
        assert_eq!(mock.embedding_requests().len(), 3);

        let candidates = mems
            .list_retrieval_candidates(agent, "new-model")
            .await
            .unwrap();
        assert_eq!(candidates.len(), 3);
        assert!(candidates.iter().all(|m| {
            m.embedding
                .as_ref()
                .is_some_and(|e| e.model == "new-model" && e.dimension() == 3)
        }));
    }
}
