//! R3 (docs/ROADMAP.md): a step interrupted at each phase boundary of the agent loop.
//!
//! Each test stops a real [`AgentLoop::step`] while one phase is in flight, as a crash or a
//! cancelled task would, runs startup recovery, and checks the guarantees of
//! AGENT_LIFECYCLE §2: no memory, soul or drive change without a result commit, chat budget
//! slots counted once committed, the action never sent twice, and a fresh loop able to take the
//! next step. Recovery after a process kill inside the result transaction is covered by
//! `recovery::tests::killed_mid_step_recovers_last_commit`.

use tokio::sync::Notify;

use super::*;

const SAY: &str = r#"{"thought":"Greet Mira.","action":{"type":"say","text":"Hello!"}}"#;

/// Where the step is stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// While embedding the recall query.
    Recall,
    /// While the chat completion is in flight.
    Think,
    /// While the action is being dispatched.
    Act,
}

/// Provider that blocks forever in `embed` and/or `complete`, as selected.
struct Blocking {
    entered: Arc<Notify>,
    embed: bool,
    chat: bool,
}

impl LlmProvider for Blocking {
    fn complete(&self, _: CompletionRequest) -> aworld_mind::ProviderFuture<'_, Completion> {
        Box::pin(async {
            if self.chat {
                self.entered.notify_one();
                std::future::pending::<()>().await;
            }
            Ok(completion(SAY, 9, 3, 1))
        })
    }

    fn embed<'a>(
        &'a self,
        texts: &'a [String],
    ) -> aworld_mind::ProviderFuture<'a, Vec<aworld_mind::Embedding>> {
        Box::pin(async move {
            if self.embed {
                self.entered.notify_one();
                std::future::pending::<()>().await;
            }
            Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect())
        })
    }
}

/// Sink that blocks forever.
struct BlockingSink(Arc<Notify>);

impl ActionSink for BlockingSink {
    fn dispatch(&self, _: AgentId, _: u64, _: Action) -> ActionFuture<'_> {
        Box::pin(async {
            self.0.notify_one();
            std::future::pending().await
        })
    }
}

fn agent(
    store: &Store,
    id: AgentId,
    chat: Arc<dyn LlmProvider>,
    embed: Arc<dyn LlmProvider>,
    sink: Arc<dyn ActionSink>,
) -> AgentLoop<FixedClock> {
    AgentLoop::with_clock(
        id,
        store.clone(),
        chat,
        embed,
        sink,
        AgentLoopConfig {
            auto_reflect: false,
            ..AgentLoopConfig::default()
        },
        FixedClock::new(fixed_time(1_740_000_000)),
    )
    .unwrap()
}

fn greeting(tick: u64) -> StepInput {
    basic_input(tick, vec![say_event("mira", "Town Square", "Hello")])
}

async fn memories(store: &Store, id: AgentId) -> Vec<Memory> {
    store.memories().list_memories(id, None).await.unwrap()
}

/// A direct message for `soul`, persisted in its durable inbox as the link client would.
async fn deliver(store: &Store, soul: &Soul, text: &str) -> Uuid {
    use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
    use aworld_core::envelope::{Kind, UnsignedEnvelope};
    let sender = AgentSecretKey::from_bytes(&[7; SECRET_KEY_LEN]);
    let envelope = UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: sender.public_key(),
        to: Some(soul.identity.public_key.clone()),
        kind: Kind::Message,
        body: serde_json::json!({ "text": text })
            .as_object()
            .cloned()
            .unwrap(),
        ts: 0,
    }
    .sign(&sender)
    .unwrap();
    let id = envelope.id;
    let delivered = crate::link::Delivered {
        agent: soul.identity.public_key.clone(),
        envelope,
    };
    store
        .message_inbox()
        .persist(&delivered, fixed_time(1_740_000_000))
        .await
        .unwrap();
    id
}

/// The step input with the agent's unprocessed inbox messages, as the runner builds it.
async fn with_inbox(store: &Store, id: AgentId, tick: u64) -> StepInput {
    StepInput {
        messages: store
            .message_inbox()
            .pending(id, crate::inbox::PENDING_LIMIT)
            .await
            .unwrap(),
        ..greeting(tick)
    }
}

async fn pending(store: &Store, id: AgentId) -> u64 {
    store.message_inbox().pending_count(id).await.unwrap()
}

/// Stops a step in `phase`, runs startup recovery and returns the agent's committed data.
/// With `message`, one direct message waits in the agent's inbox and is part of the step.
async fn interrupt(phase: Phase, message: bool) -> (Store, MemoryKeychain, Soul, Vec<Memory>) {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    if message {
        deliver(&store, &soul, "Are you coming to the Library?").await;
    }
    let input = with_inbox(&store, id, 1).await;
    let before = memories(&store, id).await;
    let entered = Arc::new(Notify::new());
    let provider = |embed, chat| -> Arc<dyn LlmProvider> {
        Arc::new(Blocking {
            entered: entered.clone(),
            embed,
            chat,
        })
    };
    let (chat, embed, sink): (_, _, Arc<dyn ActionSink>) = match phase {
        Phase::Recall => (
            provider(false, false),
            provider(true, false),
            Arc::new(InMemoryActionSink::new()),
        ),
        Phase::Think => (
            provider(false, true),
            provider(false, false),
            Arc::new(InMemoryActionSink::new()),
        ),
        Phase::Act => (
            provider(false, false),
            provider(false, false),
            Arc::new(BlockingSink(entered.clone())),
        ),
    };
    let mut interrupted = agent(&store, id, chat, embed, sink);

    tokio::select! {
        _ = interrupted.step(input) => panic!("{phase:?} never finishes"),
        () = entered.notified() => {}
    }
    drop(interrupted);
    store
        .recover_startup(&RuntimeConfig::default(), &keychain)
        .await
        .unwrap();

    // Nothing the result transaction writes is visible.
    assert_eq!(
        store.get_soul(id).await.unwrap().unwrap(),
        soul,
        "{phase:?}"
    );
    let after = memories(&store, id).await;
    assert_eq!(after.len(), before.len(), "{phase:?}: no episode");
    assert_eq!(
        after.iter().map(|m| m.id).collect::<Vec<_>>(),
        before.iter().map(|m| m.id).collect::<Vec<_>>()
    );
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Awake),
        "{phase:?}: lifecycle unchanged"
    );
    (store, keychain, soul, before)
}

async fn usage(store: &Store, id: AgentId) -> crate::budget::UsageSummary {
    let config = AgentLoopConfig::default();
    store
        .budgets()
        .usage_summary_at(id, &config.budgets(), None, fixed_time(1_740_000_000))
        .await
        .unwrap()
}

/// A fresh loop (as after a restart) takes the next step normally and sends one action.
async fn next_step_succeeds(store: &Store, id: AgentId, expected_step_id: u64) {
    let sink = Arc::new(InMemoryActionSink::new());
    let working = || -> Arc<dyn LlmProvider> {
        Arc::new(Blocking {
            entered: Arc::new(Notify::new()),
            embed: false,
            chat: false,
        })
    };
    let mut resumed = agent(store, id, working(), working(), sink.clone());
    let step = resumed.step(greeting(2)).await.unwrap();
    assert_eq!(step.step_id, expected_step_id);
    assert!(matches!(step.trace.result, StepResult::Accepted { .. }));
    assert!(step.episode_id.is_some());
    assert_eq!(
        sink.actions(),
        vec![Action::Say {
            text: "Hello!".into()
        }]
    );
}

#[tokio::test]
async fn crash_during_recall_leaves_no_trace_and_no_chat_usage() {
    let (store, _keys, soul, _) = interrupt(Phase::Recall, false).await;
    let id = soul.identity.agent_id;

    assert!(store.traces().list_traces(id).await.unwrap().is_empty());
    let usage = usage(&store, id).await;
    assert_eq!(usage.calls_this_hour, 0);
    assert_eq!(usage.steps_today, 0);
    next_step_succeeds(&store, id, 1).await;
}

#[tokio::test]
async fn crash_during_think_keeps_the_committed_chat_slot_and_nothing_else() {
    let (store, _keys, soul, _) = interrupt(Phase::Think, false).await;
    let id = soul.identity.agent_id;

    assert!(store.traces().list_traces(id).await.unwrap().is_empty());
    let usage = usage(&store, id).await;
    assert_eq!(
        usage.calls_this_hour, 1,
        "the slot was committed before the call"
    );
    assert_eq!(usage.steps_today, 0);
    next_step_succeeds(&store, id, 1).await;
}

#[tokio::test]
async fn crash_during_act_leaves_one_pending_trace_and_never_resends() {
    let (store, _keys, soul, _) = interrupt(Phase::Act, false).await;
    let id = soul.identity.agent_id;

    let pending = store.traces().list_traces(id).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].result, StepResult::DispatchPending);
    let usage = usage(&store, id).await;
    assert_eq!(usage.calls_this_hour, 1);
    assert_eq!(usage.steps_today, 1);

    // The next step gets a new step id and sends only its own action; the pending trace
    // stays as recorded (outcome unknown) and is not replayed.
    next_step_succeeds(&store, id, 2).await;
    let traces = store.traces().list_traces(id).await.unwrap();
    assert_eq!(traces.len(), 2);
    assert!(traces.contains(&pending[0]));
}

// Message delivery: a message leaves the inbox only with the intent commit of the step that
// perceived it.

#[tokio::test]
async fn a_message_whose_step_crashed_before_the_intent_is_perceived_again() {
    for phase in [Phase::Recall, Phase::Think] {
        let (store, _keys, soul, _) = interrupt(phase, true).await;
        let id = soul.identity.agent_id;
        assert_eq!(pending(&store, id).await, 1, "{phase:?}: still unprocessed");

        // The next step (after the restart) gets the message again and processes it.
        let sink = Arc::new(InMemoryActionSink::new());
        let working = || -> Arc<dyn LlmProvider> {
            Arc::new(Blocking {
                entered: Arc::new(Notify::new()),
                embed: false,
                chat: false,
            })
        };
        let mut resumed = agent(&store, id, working(), working(), sink.clone());
        let input = with_inbox(&store, id, 2).await;
        assert_eq!(input.messages.len(), 1);
        let step = resumed.step(input).await.unwrap();
        assert!(matches!(step.trace.result, StepResult::Accepted { .. }));
        assert!(
            step.trace
                .perception
                .contains("Are you coming to the Library?")
        );
        assert_eq!(pending(&store, id).await, 0, "{phase:?}: processed once");
        assert_eq!(sink.actions().len(), 1);
    }
}

#[tokio::test]
async fn a_message_whose_intent_was_committed_is_not_perceived_again() {
    let (store, _keys, soul, _) = interrupt(Phase::Act, true).await;
    let id = soul.identity.agent_id;

    assert_eq!(pending(&store, id).await, 0);
    let traces = store.traces().list_traces(id).await.unwrap();
    assert_eq!(traces[0].result, StepResult::DispatchPending);
    assert!(
        traces[0]
            .perception
            .contains("Are you coming to the Library?")
    );
    assert!(with_inbox(&store, id, 2).await.messages.is_empty());
}

#[tokio::test]
async fn a_message_stays_unprocessed_when_the_step_fails_to_think() {
    let (store, _keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    deliver(&store, &soul, "Hello?").await;
    let chat = Arc::new(MockProvider::with_completions([Err(ProviderError::Auth)]));
    let embed = Arc::new(Blocking {
        entered: Arc::new(Notify::new()),
        embed: false,
        chat: false,
    });
    let sink = Arc::new(InMemoryActionSink::new());
    let mut failing = agent(&store, id, chat, embed, sink.clone());

    let step = failing.step(with_inbox(&store, id, 1).await).await.unwrap();

    assert_eq!(step.provider_error, Some(ProviderError::Auth));
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Paused)
    );
    assert_eq!(
        pending(&store, id).await,
        1,
        "kept for the step after resume"
    );
}

/// Chat provider whose completion pauses the agent (the owner presses pause meanwhile).
struct PausingChat {
    store: Store,
    id: AgentId,
    keychain: MemoryKeychain,
}

impl LlmProvider for PausingChat {
    fn complete(&self, _: CompletionRequest) -> aworld_mind::ProviderFuture<'_, Completion> {
        Box::pin(async {
            self.store
                .transition_agent(
                    self.id,
                    AgentState::Paused,
                    TransitionReason::UserPause,
                    &self.keychain,
                )
                .await
                .unwrap();
            Ok(completion(SAY, 9, 3, 1))
        })
    }

    fn embed<'a>(
        &'a self,
        _: &'a [String],
    ) -> aworld_mind::ProviderFuture<'a, Vec<aworld_mind::Embedding>> {
        Box::pin(async { Err(ProviderError::Unsupported) })
    }
}

#[tokio::test]
async fn a_message_stays_unprocessed_when_the_step_is_aborted_by_a_pause() {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
    deliver(&store, &soul, "Hello?").await;
    let chat = Arc::new(PausingChat {
        store: store.clone(),
        id,
        keychain,
    });
    let embed = Arc::new(Blocking {
        entered: Arc::new(Notify::new()),
        embed: false,
        chat: false,
    });
    let sink = Arc::new(InMemoryActionSink::new());
    let mut stepping = agent(&store, id, chat, embed, sink.clone());

    let step = stepping
        .step(with_inbox(&store, id, 1).await)
        .await
        .unwrap();

    assert!(matches!(step.trace.result, StepResult::Aborted { .. }));
    assert!(sink.actions().is_empty());
    assert_eq!(
        pending(&store, id).await,
        1,
        "kept for the step after resume"
    );
}
