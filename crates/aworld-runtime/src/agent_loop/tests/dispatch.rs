//! Pre-dispatch state check and durable trace intent (review B1).

use super::*;

const SAY: &str = r#"{"thought":"Greet Mira.","action":{"type":"say","text":"Hello!"}}"#;

type Hook = Box<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Chat provider that runs a hook while the completion is in flight.
struct ChatWithHook {
    hook: Hook,
    reply: Result<&'static str, ProviderError>,
}

impl LlmProvider for ChatWithHook {
    fn complete(&self, _: CompletionRequest) -> aworld_mind::ProviderFuture<'_, Completion> {
        Box::pin(async {
            (self.hook)().await;
            self.reply.map(|text| completion(text, 9, 3, 1))
        })
    }

    fn embed<'a>(
        &'a self,
        _: &'a [String],
    ) -> aworld_mind::ProviderFuture<'a, Vec<aworld_mind::Embedding>> {
        Box::pin(async { Err(ProviderError::Unsupported) })
    }
}

fn pause_hook(store: &Store, id: AgentId, keychain: MemoryKeychain) -> Hook {
    let (store, keychain) = (store.clone(), Arc::new(keychain));
    Box::new(move || {
        let (store, keychain) = (store.clone(), keychain.clone());
        Box::pin(async move { pause(&store, id, &keychain).await })
    })
}

async fn pause(store: &Store, id: AgentId, keychain: &MemoryKeychain) {
    store
        .transition_agent(
            id,
            AgentState::Paused,
            TransitionReason::UserPause,
            keychain,
        )
        .await
        .unwrap();
}

fn build(
    store: &Store,
    id: AgentId,
    chat: Arc<dyn LlmProvider>,
    sink: Arc<dyn ActionSink>,
    config: AgentLoopConfig,
) -> AgentLoop<FixedClock> {
    let embed = Arc::new(MockProvider::with_embeddings([
        unit_embed(1.0, 0.0),
        unit_embed(1.0, 0.0),
    ]));
    AgentLoop::with_clock(
        id,
        store.clone(),
        chat,
        embed,
        sink,
        AgentLoopConfig {
            auto_reflect: false,
            ..config
        },
        FixedClock::new(fixed_time(1_740_000_000)),
    )
    .unwrap()
}

fn greeting() -> StepInput {
    basic_input(1, vec![say_event("mira", "Town Square", "Hello")])
}

fn idle() -> StepInput {
    StepInput {
        goal_due: false,
        ..basic_input(1, Vec::new())
    }
}

async fn last_reason(store: &Store, id: AgentId) -> String {
    sqlx::query_scalar(
        "SELECT reason FROM agent_lifecycle_events WHERE agent_id = ?
         ORDER BY sequence DESC LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_one(store.pool())
    .await
    .unwrap()
}

async fn memory_count(store: &Store, id: AgentId) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM memories WHERE agent_id = ?")
        .bind(id.to_string())
        .fetch_one(store.pool())
        .await
        .unwrap()
}

async fn assert_aborted(store: &Store, id: AgentId, step: &StepOutcome) {
    assert_eq!(
        step.trace.result,
        StepResult::Aborted {
            state: "paused".to_owned()
        }
    );
    assert_eq!(step.action, Action::Wait);
    assert_eq!(step.episode_id, None);
    assert_eq!(
        store.traces().list_traces(id).await.unwrap(),
        vec![step.trace.clone()]
    );
    assert_eq!(memory_count(store, id).await, 1, "only the birth memory");
    assert_eq!(last_reason(store, id).await, "user_pause");
}

#[tokio::test]
async fn pause_during_completion_prevents_dispatch_and_records_aborted_trace() {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    let chat = Arc::new(ChatWithHook {
        hook: pause_hook(&store, id, keychain),
        reply: Ok(SAY),
    });
    let sink = Arc::new(InMemoryActionSink::new());
    let mut agent = build(&store, id, chat, sink.clone(), AgentLoopConfig::default());

    let result = agent.step(greeting()).await;

    assert!(sink.actions().is_empty());
    let step = result.unwrap();
    assert_aborted(&store, id, &step).await;
    assert!(matches!(step.trace.action, Action::Say { .. }));
    assert_eq!(store.get_soul(id).await.unwrap().unwrap(), soul);
    let usage = store
        .budgets()
        .usage_summary_at(id, &agent.config().budgets(), None, agent.clock().now())
        .await
        .unwrap();
    assert_eq!(usage.calls_this_hour, 1);
    assert_eq!(usage.steps_today, 1);
    assert_eq!(usage.tokens_today.input_tokens, 9);
}

#[tokio::test]
async fn pause_during_failing_completion_prevents_fallback_wait_dispatch() {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    let chat = Arc::new(ChatWithHook {
        hook: pause_hook(&store, id, keychain),
        reply: Err(ProviderError::Auth),
    });
    let sink = Arc::new(InMemoryActionSink::new());
    let mut agent = build(&store, id, chat, sink.clone(), AgentLoopConfig::default());

    let result = agent.step(greeting()).await;

    assert!(sink.actions().is_empty());
    let step = result.unwrap();
    assert_eq!(step.provider_error, Some(ProviderError::Auth));
    assert_aborted(&store, id, &step).await;
}

#[tokio::test]
async fn pause_before_a_denied_retry_still_records_the_step() {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    let chat = Arc::new(ChatWithHook {
        hook: pause_hook(&store, id, keychain),
        reply: Ok("not json"),
    });
    let sink = Arc::new(InMemoryActionSink::new());
    let config = AgentLoopConfig {
        calls_per_hour: 1,
        ..Default::default()
    };
    let mut agent = build(&store, id, chat, sink.clone(), config);

    let step = agent.step(greeting()).await.unwrap();

    assert!(sink.actions().is_empty());
    assert!(!step.paused_by_budget);
    assert_aborted(&store, id, &step).await;
}

/// Sink that checks the durable intent, then lets the owner act while dispatch is in flight.
struct InspectingSink {
    store: Store,
    during: Option<MemoryKeychain>,
    seen: Mutex<Vec<Action>>,
}

impl InspectingSink {
    fn new(store: &Store, pause_with: Option<MemoryKeychain>) -> Arc<Self> {
        Arc::new(Self {
            store: store.clone(),
            during: pause_with,
            seen: Mutex::new(Vec::new()),
        })
    }
}

impl ActionSink for InspectingSink {
    fn dispatch(&self, id: AgentId, tick: u64, action: Action) -> ActionFuture<'_> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(action.clone());
            let traces = self.store.traces().list_traces(id).await.unwrap();
            assert_eq!(traces.len(), 1, "dispatch requires a durable intent");
            assert_eq!(traces[0].result, StepResult::DispatchPending);
            assert_eq!(traces[0].action, action);
            assert_eq!(traces[0].tick, tick);
            let mut soul = self.store.get_soul(id).await.unwrap().unwrap();
            soul.identity.bio = "Edited during dispatch".to_owned();
            self.store.update_soul(&mut soul).await.unwrap();
            if let Some(keychain) = &self.during {
                pause(&self.store, id, keychain).await;
            }
            Ok(ActionOutcome::Accepted { detail: None })
        })
    }
}

#[tokio::test]
async fn owner_edits_during_the_step_are_preserved_and_the_step_is_recorded() {
    let at = fixed_time(1_740_000_000);
    let (store, _, soul) = setup_awake_agent(at).await;
    let id = soul.identity.agent_id;
    let hook_store = store.clone();
    let chat = Arc::new(ChatWithHook {
        hook: Box::new(move || {
            let store = hook_store.clone();
            Box::pin(async move {
                let mut soul = store.get_soul(id).await.unwrap().unwrap();
                soul.identity.name = "Edited during completion".to_owned();
                soul.meta.mind.chat_model = "owner-picked-model".to_owned();
                store.update_soul(&mut soul).await.unwrap();
            })
        }),
        reply: Ok(SAY),
    });
    let sink = InspectingSink::new(&store, None);
    let mut agent = build(&store, id, chat, sink.clone(), AgentLoopConfig::default());

    let step = agent.step(greeting()).await.unwrap();

    assert_eq!(sink.seen.lock().unwrap().len(), 1);
    let saved = store.get_soul(id).await.unwrap().unwrap();
    assert_eq!(saved.identity.name, "Edited during completion");
    assert_eq!(saved.identity.bio, "Edited during dispatch");
    assert_eq!(saved.meta.mind.chat_model, "owner-picked-model");
    assert_ne!(saved.motivation.drives, soul.motivation.drives);
    assert!(
        saved.motivation.goals[0]
            .progress_note
            .contains("Greet Mira.")
    );
    let episode = store.memories().get_memory(step.episode_id.unwrap()).await;
    assert!(episode.unwrap().is_some());
    assert_eq!(step.trace.result, StepResult::Accepted { detail: None });
    assert_eq!(
        store.traces().list_traces(id).await.unwrap(),
        vec![step.trace]
    );
    let usage = store
        .budgets()
        .usage_summary_at(id, &agent.config().budgets(), None, at)
        .await
        .unwrap();
    assert_eq!(usage.steps_today, 1);
    assert_eq!(usage.tokens_today.input_tokens, 9);
}

#[tokio::test]
async fn goal_edited_during_the_step_keeps_the_owner_version() {
    let (store, _, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    let hook_store = store.clone();
    let chat = Arc::new(ChatWithHook {
        hook: Box::new(move || {
            let store = hook_store.clone();
            Box::pin(async move {
                let mut soul = store.get_soul(id).await.unwrap().unwrap();
                soul.motivation.goals[0].text = "A different goal".to_owned();
                store.update_soul(&mut soul).await.unwrap();
            })
        }),
        reply: Ok(SAY),
    });
    let sink = Arc::new(InMemoryActionSink::new());
    let mut agent = build(&store, id, chat, sink.clone(), AgentLoopConfig::default());

    let step = agent.step(greeting()).await.unwrap();

    assert_eq!(sink.actions().len(), 1);
    assert!(step.episode_id.is_some());
    let goal = &store.get_soul(id).await.unwrap().unwrap().motivation.goals[0];
    assert_eq!(goal.text, "A different goal");
    assert_eq!(goal.progress_note, soul.motivation.goals[0].progress_note);
}

#[tokio::test]
async fn pause_during_dispatch_still_records_the_executed_action() {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    let chat = Arc::new(MockProvider::with_completions([Ok(completion(
        SAY, 9, 3, 1,
    ))]));
    let sink = InspectingSink::new(&store, Some(keychain));
    let mut agent = build(&store, id, chat, sink, AgentLoopConfig::default());

    let step = agent.step(greeting()).await.unwrap();

    assert_eq!(step.trace.result, StepResult::Accepted { detail: None });
    assert!(step.episode_id.is_some());
    assert_eq!(
        store.traces().list_traces(id).await.unwrap(),
        vec![step.trace]
    );
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Paused)
    );
    assert_eq!(last_reason(&store, id).await, "user_pause");
}

#[tokio::test]
async fn skip_and_provider_failure_paths_commit_intent_before_dispatch() {
    for (input, expected) in [
        (idle(), StepResult::Skipped),
        (
            greeting(),
            StepResult::ProviderError {
                error: ProviderError::Auth,
            },
        ),
    ] {
        let (store, _, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
        let id = soul.identity.agent_id;
        let chat = Arc::new(MockProvider::with_completions([Err(ProviderError::Auth)]));
        let sink = InspectingSink::new(&store, None);
        let mut agent = build(&store, id, chat, sink.clone(), AgentLoopConfig::default());

        let step = agent.step(input).await.unwrap();

        assert_eq!(*sink.seen.lock().unwrap(), vec![Action::Wait]);
        assert_eq!(step.trace.result, expected);
        assert_eq!(
            store.traces().list_traces(id).await.unwrap(),
            vec![step.trace]
        );
        let saved = store.get_soul(id).await.unwrap().unwrap();
        assert_eq!(saved.identity.bio, "Edited during dispatch");
    }
}

#[tokio::test]
async fn skip_path_does_not_dispatch_when_the_trace_cannot_be_written() {
    let (store, _, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    sqlx::query(
        "CREATE TRIGGER fail_trace BEFORE INSERT ON step_traces
         BEGIN SELECT RAISE(ABORT, 'trace write failed'); END",
    )
    .execute(store.pool())
    .await
    .unwrap();
    let sink = Arc::new(InMemoryActionSink::new());
    let chat = Arc::new(MockProvider::default());
    let mut agent = build(&store, id, chat, sink.clone(), AgentLoopConfig::default());

    assert!(matches!(agent.step(idle()).await, Err(LoopError::Trace(_))));
    assert!(sink.actions().is_empty());
}

/// Sink whose dispatch never finishes, standing in for a crash while an action is in flight.
struct HangingSink(Arc<tokio::sync::Notify>);

impl ActionSink for HangingSink {
    fn dispatch(&self, _: AgentId, _: u64, _: Action) -> ActionFuture<'_> {
        Box::pin(async {
            self.0.notify_one();
            std::future::pending().await
        })
    }
}

#[tokio::test]
async fn interrupted_dispatch_leaves_a_pending_trace_that_recovery_keeps() {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    let chat = Arc::new(MockProvider::with_completions([Ok(completion(
        SAY, 9, 3, 1,
    ))]));
    let entered = Arc::new(tokio::sync::Notify::new());
    let sink = Arc::new(HangingSink(entered.clone()));
    let mut agent = build(&store, id, chat, sink, AgentLoopConfig::default());

    tokio::select! {
        _ = agent.step(greeting()) => panic!("dispatch never finishes"),
        () = entered.notified() => {}
    }
    store
        .recover_startup(&RuntimeConfig::default(), &keychain)
        .await
        .unwrap();

    let traces = store.traces().list_traces(id).await.unwrap();
    assert_eq!(traces.len(), 1);
    assert_eq!(traces[0].result, StepResult::DispatchPending);
    assert!(matches!(traces[0].action, Action::Say { .. }));
    assert_eq!(store.traces().next_step_id(id).await.unwrap(), 2);
}
