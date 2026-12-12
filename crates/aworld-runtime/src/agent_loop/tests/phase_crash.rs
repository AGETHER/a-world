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

/// Stops a step in `phase`, runs startup recovery and returns the agent's committed data.
async fn interrupt(phase: Phase) -> (Store, MemoryKeychain, Soul, Vec<Memory>) {
    let (store, keychain, soul) = setup_awake_agent(fixed_time(1_740_000_000)).await;
    let id = soul.identity.agent_id;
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
        _ = interrupted.step(greeting(1)) => panic!("{phase:?} never finishes"),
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
    let (store, _keys, soul, _) = interrupt(Phase::Recall).await;
    let id = soul.identity.agent_id;

    assert!(store.traces().list_traces(id).await.unwrap().is_empty());
    let usage = usage(&store, id).await;
    assert_eq!(usage.calls_this_hour, 0);
    assert_eq!(usage.steps_today, 0);
    next_step_succeeds(&store, id, 1).await;
}

#[tokio::test]
async fn crash_during_think_keeps_the_committed_chat_slot_and_nothing_else() {
    let (store, _keys, soul, _) = interrupt(Phase::Think).await;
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
    let (store, _keys, soul, _) = interrupt(Phase::Act).await;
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
