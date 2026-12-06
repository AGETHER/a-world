use std::sync::Mutex;

use aworld_core::soul::FallbackMind;
use aworld_mind::{FallbackProviderConfig, ProviderConfig, ProviderKind};

use super::*;

const FALLBACK: &str = "backup";
const BACKOFF: [u64; 3] = [2, 4, 8];

struct Harness {
    agent: AgentLoop<FixedClock>,
    store: Store,
    soul: Soul,
    primary: Arc<MockProvider>,
    fallback: Arc<MockProvider>,
    embedding: Arc<MockProvider>,
    sink: Arc<InMemoryActionSink>,
    sleeps: Arc<Mutex<Vec<u64>>>,
    start: OffsetDateTime,
}

impl Harness {
    async fn new(
        primary: impl IntoIterator<Item = Result<Completion, ProviderError>>,
        fallback: impl IntoIterator<Item = Result<Completion, ProviderError>>,
        embedding: impl IntoIterator<Item = Result<MockEmbeddingBatch, ProviderError>>,
    ) -> Self {
        let start = fixed_time(1_740_000_000);
        let (store, _, soul) = setup_awake_agent(start - Duration::minutes(1)).await;
        let primary = Arc::new(MockProvider::with_completions(primary));
        let fallback = Arc::new(MockProvider::with_completions(fallback));
        let embedding = Arc::new(MockProvider::with_embeddings(embedding));
        let sink = Arc::new(InMemoryActionSink::new());
        let sleeps = Arc::new(Mutex::new(Vec::new()));
        let observed = sleeps.clone();
        let agent = AgentLoop::with_clock(
            soul.identity.agent_id,
            store.clone(),
            primary.clone(),
            embedding.clone(),
            sink.clone(),
            AgentLoopConfig {
                auto_reflect: false,
                ..Default::default()
            },
            FixedClock::new(start),
        )
        .unwrap()
        .with_retry_sleeper(move |delay| {
            observed.lock().unwrap().push(delay.as_secs());
            Box::pin(std::future::ready(()))
        });

        Self {
            agent,
            store,
            soul,
            primary,
            fallback,
            embedding,
            sink,
            sleeps,
            start,
        }
    }

    async fn save_metadata(&mut self, config: &FallbackProviderConfig) {
        self.soul.meta.mind.fallback = Some(FallbackMind {
            provider: FALLBACK.to_owned(),
            chat_model: config.provider.chat_model.clone().unwrap(),
            consented_at: config.consented_at,
        });
        self.store.update_soul(&mut self.soul).await.unwrap();
    }

    fn install(&mut self, label: &str, config: FallbackProviderConfig) {
        self.agent
            .set_fallback_chat_provider(self.fallback.clone(), label.to_owned(), config)
            .unwrap();
    }

    async fn approve_fallback(&mut self) -> FallbackProviderConfig {
        let config = fallback_config(self.start);
        self.save_metadata(&config).await;
        self.store
            .record_fallback_consent(self.agent.agent_id(), FALLBACK, &config)
            .await
            .unwrap();
        self.install(FALLBACK, config.clone());
        config
    }

    async fn step(&mut self, tick: u64) -> StepOutcome {
        self.agent
            .step(basic_input(
                tick,
                vec![say_event("mira", "Town Square", "Hello")],
            ))
            .await
            .unwrap()
    }

    async fn assert_failed(&self, step: &StepOutcome, result: StepResult, error: ProviderError) {
        let id = self.agent.agent_id();
        assert_eq!(step.action, Action::Wait);
        assert_eq!(self.sink.actions(), vec![Action::Wait]);
        assert_eq!(step.provider_error, Some(error));
        assert_eq!(step.trace.result, result);
        assert!(step.trace.result.is_failed());
        assert_eq!(
            self.store.traces().list_traces(id).await.unwrap(),
            vec![step.trace.clone()]
        );
        assert_eq!(
            self.store.agent_state(id).await.unwrap(),
            Some(AgentState::Paused)
        );
        assert!(self.pause_reason().await.contains(&error.to_string()));
        assert_eq!(self.store.get_soul(id).await.unwrap().unwrap(), self.soul);
        let episode_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM memories WHERE agent_id = ?")
                .bind(id.to_string())
                .fetch_one(self.store.pool())
                .await
                .unwrap();
        assert_eq!(episode_count, 1, "only the birth memory remains");
        assert_eq!(step.episode_id, None);
        assert!(!self.agent.is_on_fallback());
    }

    async fn pause_reason(&self) -> String {
        sqlx::query_scalar("SELECT reason FROM agent_lifecycle_events WHERE agent_id = ? ORDER BY sequence DESC LIMIT 1")
            .bind(self.agent.agent_id().to_string())
            .fetch_one(self.store.pool())
            .await.unwrap()
    }

    async fn usage(&self) -> crate::UsageSummary {
        self.store
            .budgets()
            .usage_summary_at(
                self.agent.agent_id(),
                &self.agent.config.budgets(),
                None,
                self.agent.clock().now(),
            )
            .await
            .unwrap()
    }
}

fn fallback_config(at: OffsetDateTime) -> FallbackProviderConfig {
    FallbackProviderConfig {
        provider: ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            base_url: "http://localhost:9000/v1".to_owned(),
            chat_model: Some("backup-model".to_owned()),
            embedding_model: None,
            keychain_id: None,
        },
        consented_at: at,
    }
}

fn embedded() -> Result<MockEmbeddingBatch, ProviderError> {
    unit_embed(1.0, 0.0)
}

fn reply() -> Result<Completion, ProviderError> {
    Ok(completion(
        r#"{"thought":"Reply","action":{"type":"say","text":"Hello"}}"#,
        25,
        10,
        8,
    ))
}

#[tokio::test]
async fn each_error_class_pauses_with_wait_and_only_transient_errors_retry() {
    for error in [
        ProviderError::Auth,
        ProviderError::ModelNotFound,
        ProviderError::InvalidResponse,
        ProviderError::Unsupported,
        ProviderError::RateLimit,
        ProviderError::Timeout,
        ProviderError::Unavailable,
    ] {
        let mut h = Harness::new(std::iter::repeat_n(Err(error), 3), [], [embedded()]).await;
        let step = h.step(1).await;
        h.assert_failed(&step, StepResult::ProviderError { error }, error)
            .await;
        let expected_calls = if error.is_retryable() { 3 } else { 1 };
        let delays: &[u64] = if error.is_retryable() { &BACKOFF } else { &[] };
        assert_eq!(step.llm_calls, expected_calls);
        assert_eq!(
            h.primary.completion_requests().len(),
            expected_calls as usize
        );
        assert_eq!(h.usage().await.calls_this_hour, expected_calls);
        assert_eq!(h.sleeps.lock().unwrap().as_slice(), delays);
        assert_eq!(step.trace.provider, "openai-compat");
    }
}

#[tokio::test]
async fn retry_recovers_without_switching_providers() {
    let mut h = Harness::new(
        [
            Err(ProviderError::Timeout),
            Err(ProviderError::Unavailable),
            reply(),
        ],
        [reply()],
        [embedded(), embedded()],
    )
    .await;
    h.approve_fallback().await;
    let step = h.step(1).await;
    assert_eq!(step.llm_calls, 3);
    assert_eq!(step.trace.result, StepResult::Accepted { detail: None });
    assert_eq!(step.trace.provider, "openai-compat");
    assert_eq!(h.sleeps.lock().unwrap().as_slice(), &[2, 4]);
    assert!(h.fallback.completion_requests().is_empty());
    assert!(!h.agent.is_on_fallback());
}

#[tokio::test]
async fn consented_fallback_and_recovery_probes_share_the_budget() {
    let mut h = Harness::new(
        [
            Err(ProviderError::Auth),
            Err(ProviderError::Timeout),
            reply(),
        ],
        [reply(), reply(), reply(), reply()],
        std::iter::repeat_with(embedded).take(10),
    )
    .await;
    h.approve_fallback().await;

    for (tick, seconds, provider, primary_calls) in [
        (1, 0, FALLBACK, 1),
        (2, 599, FALLBACK, 1),
        (3, 600, FALLBACK, 2),
        (4, 1199, FALLBACK, 2),
        (5, 1200, "openai-compat", 3),
    ] {
        h.agent.clock().set(h.start + Duration::seconds(seconds));
        let step = h.step(tick).await;
        assert_eq!(step.trace.provider, provider);
        assert_eq!(step.trace.result, StepResult::Accepted { detail: None });
        assert_eq!(h.primary.completion_requests().len(), primary_calls);
        assert_eq!(h.agent.is_on_fallback(), provider == FALLBACK);
    }
    let usage = h.usage().await;
    assert_eq!(h.fallback.completion_requests().len(), 4);
    assert!(h.fallback.embedding_requests().is_empty());
    assert_eq!(usage.calls_this_hour, 7);
    assert_eq!(usage.tokens_today.input_tokens, 125);
    assert_eq!(usage.tokens_today.output_tokens, 50);
    assert!(
        h.sleeps.lock().unwrap().is_empty(),
        "a failed recovery probe is a single call"
    );
}

#[tokio::test]
async fn missing_or_changed_consent_never_sends_a_fallback_request() {
    for case in [
        "missing_metadata",
        "missing_fingerprint",
        "provider",
        "kind",
        "model",
        "url",
        "timestamp",
        "revoked",
    ] {
        let mut h = Harness::new([Err(ProviderError::Auth)], [reply()], [embedded()]).await;
        let mut config = fallback_config(h.start);
        let mut label = FALLBACK;
        match case {
            "missing_metadata" => {}
            "missing_fingerprint" => h.save_metadata(&config).await,
            _ => {
                config = h.approve_fallback().await;
                match case {
                    "provider" => label = "another-provider",
                    "kind" => config.provider.kind = ProviderKind::Anthropic,
                    "model" => config.provider.chat_model = Some("changed-model".to_owned()),
                    "url" => config.provider.base_url = "https://other.example/v1".to_owned(),
                    "timestamp" => config.consented_at += Duration::seconds(1),
                    "revoked" => {
                        h.soul.meta.mind.fallback = None;
                        h.store.update_soul(&mut h.soul).await.unwrap();
                        h.save_metadata(&config).await;
                    }
                    _ => unreachable!(),
                }
            }
        }
        h.install(label, config);
        let step = h.step(1).await;
        let error = ProviderError::Auth;
        h.assert_failed(&step, StepResult::ProviderError { error }, error)
            .await;
        assert_eq!(step.llm_calls, 1, "{case}");
        assert!(h.fallback.completion_requests().is_empty(), "{case}");
    }
}

#[tokio::test]
async fn both_providers_fail_and_the_trace_and_pause_record_both_errors() {
    let primary_error = ProviderError::ModelNotFound;
    let fallback_error = ProviderError::RateLimit;
    let mut h = Harness::new(
        [Err(primary_error)],
        std::iter::repeat_n(Err(fallback_error), 3),
        [embedded()],
    )
    .await;
    h.approve_fallback().await;
    let step = h.step(1).await;
    h.assert_failed(
        &step,
        StepResult::FallbackProviderError {
            primary_error,
            fallback_error,
        },
        fallback_error,
    )
    .await;
    assert_eq!(step.trace.provider, FALLBACK);
    assert_eq!(step.llm_calls, 4);
    assert_eq!(h.usage().await.calls_this_hour, 4);
    assert_eq!(h.sleeps.lock().unwrap().as_slice(), &BACKOFF);
    assert!(h.pause_reason().await.contains(&primary_error.to_string()));
}

#[tokio::test]
async fn embedding_failure_before_dispatch_retries_then_waits_without_chat_fallback() {
    for fail_during_recall in [true, false] {
        let error = ProviderError::Unavailable;
        let embeddings = (!fail_during_recall)
            .then(embedded)
            .into_iter()
            .chain(std::iter::repeat_n(Err(error), 3));
        let mut h = Harness::new([reply()], [reply()], embeddings).await;
        h.approve_fallback().await;
        let step = h.step(1).await;
        h.assert_failed(&step, StepResult::ProviderError { error }, error)
            .await;
        assert_eq!(step.embed_calls, if fail_during_recall { 3 } else { 4 });
        assert_eq!(
            step.embed_calls as usize,
            h.embedding.embedding_requests().len()
        );
        assert_eq!(step.llm_calls, u32::from(!fail_during_recall));
        assert_eq!(
            step.trace.provider,
            if fail_during_recall {
                "embedding"
            } else {
                "openai-compat"
            }
        );
        assert!(h.fallback.completion_requests().is_empty());
        assert!(h.fallback.embedding_requests().is_empty());
        assert_eq!(h.sleeps.lock().unwrap().as_slice(), &BACKOFF);
    }
}

#[tokio::test]
async fn budget_denial_before_retry_or_fallback_stops_all_provider_calls() {
    for error in [ProviderError::Auth, ProviderError::Timeout] {
        let mut h = Harness::new([Err(error), reply()], [reply()], [embedded()]).await;
        h.approve_fallback().await;
        h.agent.config_mut().calls_per_hour = 1;
        let step = h.step(1).await;
        assert_eq!(step.llm_calls, 1);
        assert_eq!(step.provider_error, None);
        assert_eq!(
            step.trace.result,
            StepResult::BudgetExceeded {
                calls_used: 1,
                calls_limit: 1
            }
        );
        assert_eq!(h.pause_reason().await, "budget_exceeded");
        assert_eq!(h.primary.completion_requests().len(), 1);
        assert!(h.fallback.completion_requests().is_empty());
        assert!(h.sink.actions().is_empty());
        assert!(!h.agent.is_on_fallback());
    }
}

#[tokio::test]
async fn fallback_retry_also_requires_a_budget_slot() {
    let mut h = Harness::new(
        [Err(ProviderError::Auth)],
        [Err(ProviderError::RateLimit), reply()],
        [embedded()],
    )
    .await;
    h.approve_fallback().await;
    h.agent.config_mut().calls_per_hour = 2;

    let step = h.step(1).await;
    assert_eq!(step.trace.provider, FALLBACK);
    assert_eq!(
        step.trace.result,
        StepResult::BudgetExceeded {
            calls_used: 2,
            calls_limit: 2
        }
    );
    assert_eq!(h.pause_reason().await, "budget_exceeded");
    assert_eq!(h.fallback.completion_requests().len(), 1);
    assert_eq!(h.sleeps.lock().unwrap().as_slice(), &[2]);
    assert!(!h.agent.is_on_fallback());
}

#[tokio::test]
async fn trace_write_failure_prevents_provider_pause_and_dispatch() {
    let mut h = Harness::new([Err(ProviderError::Auth)], [], [embedded()]).await;
    sqlx::query(
        "CREATE TRIGGER fail_trace BEFORE INSERT ON step_traces
         BEGIN SELECT RAISE(ABORT, 'trace write failed'); END",
    )
    .execute(h.store.pool())
    .await
    .unwrap();

    let id = h.agent.agent_id();
    let input = basic_input(1, vec![say_event("mira", "Town Square", "Hello")]);
    assert!(matches!(
        h.agent.step(input).await,
        Err(LoopError::Trace(_))
    ));
    assert_eq!(
        h.store.agent_state(id).await.unwrap(),
        Some(AgentState::Awake)
    );
    assert!(h.sink.actions().is_empty());
    assert_eq!(h.store.get_soul(id).await.unwrap().unwrap(), h.soul);
    assert!(h.store.traces().list_traces(id).await.unwrap().is_empty());
    assert_eq!(h.usage().await.calls_this_hour, 1);
}

#[tokio::test]
async fn reflection_embedding_failure_pauses_without_writing_reflections() {
    let error = ProviderError::Timeout;
    let chat = Ok(completion(
        r#"{"reflections":["The plaza is quiet."]}"#,
        25,
        10,
        8,
    ));
    let mut h = Harness::new([chat], [reply()], std::iter::repeat_n(Err(error), 3)).await;
    h.approve_fallback().await;
    h.agent.config_mut().reflection_importance_threshold = 1;

    assert!(matches!(
        h.agent.maybe_reflect().await.unwrap(),
        ReflectionOutcome::Failed {
            provider_error: Some(ProviderError::Timeout),
            ..
        }
    ));
    let id = h.agent.agent_id();
    assert_eq!(
        h.store.agent_state(id).await.unwrap(),
        Some(AgentState::Paused)
    );
    assert!(
        h.store
            .memories()
            .latest_reflection(id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(h.fallback.embedding_requests().is_empty());
    assert!(h.fallback.completion_requests().is_empty());
    assert_eq!(h.sleeps.lock().unwrap().as_slice(), &BACKOFF);
}
