use std::time::Duration as StdDuration;

use aworld_mind::{
    Completion, CompletionRequest, Embedding, LlmProvider, MockProvider, ProviderError,
    ProviderFuture, TokenUsage,
};
use aworld_realm::Locations;

use super::*;
use crate::agent_loop::AgentLoopConfig;
use crate::config::RuntimeConfig;
use crate::identity::MemoryKeychain;
use crate::lifecycle::{AgentState, TransitionReason};
use crate::sandbox::SandboxRealm;

/// Embeds every text as the same unit vector.
struct ConstEmbedder;

impl LlmProvider for ConstEmbedder {
    fn complete(&self, _: CompletionRequest) -> ProviderFuture<'_, Completion> {
        Box::pin(async { Err(ProviderError::Unsupported) })
    }

    fn embed<'a>(&'a self, texts: &'a [String]) -> ProviderFuture<'a, Vec<Embedding>> {
        Box::pin(async move { Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect()) })
    }
}

fn reply(json: &str) -> Result<Completion, ProviderError> {
    Ok(Completion {
        text: json.to_owned(),
        usage: TokenUsage {
            input_tokens: 100,
            output_tokens: 20,
        },
        latency: StdDuration::from_millis(1),
    })
}

fn say(text: &str) -> Result<Completion, ProviderError> {
    reply(
        &serde_json::json!({"thought": "Keep talking.", "action": {"type": "say", "text": text}})
            .to_string(),
    )
}

fn wait() -> Result<Completion, ProviderError> {
    reply(r#"{"thought":"That is enough for now.","action":{"type":"wait"}}"#)
}

async fn awake_agent(store: &Store, keychain: &MemoryKeychain, n: u128) -> (AgentId, PublicKey) {
    let soul = store
        .birth_agent(
            None,
            crate::store::tests::soul(n),
            keychain,
            &RuntimeConfig::default(),
        )
        .await
        .unwrap();
    let id = soul.identity.agent_id;
    store
        .transition_agent(id, AgentState::Awake, TransitionReason::FirstWake, keychain)
        .await
        .unwrap();
    (id, soul.identity.public_key)
}

fn agent_loop<S: crate::ActionSink + 'static>(
    store: &Store,
    id: AgentId,
    chat: Vec<Result<Completion, ProviderError>>,
    sink: Arc<S>,
) -> AgentLoop {
    AgentLoop::new(
        id,
        store.clone(),
        Arc::new(MockProvider::with_completions(chat)),
        Arc::new(ConstEmbedder),
        sink,
        AgentLoopConfig {
            auto_reflect: false,
            goal_due_interval_ticks: None,
            ..AgentLoopConfig::default()
        },
    )
    .unwrap()
}

#[test]
fn mode_follows_the_config() {
    let sandbox = RuntimeConfig {
        sandbox: true,
        ..RuntimeConfig::default()
    };
    assert_eq!(RealmMode::from_config(&sandbox), RealmMode::Sandbox);
    assert_eq!(
        RealmMode::from_config(&RuntimeConfig::default()),
        RealmMode::Server {
            url: "ws://127.0.0.1:8080/link".into()
        }
    );
}

#[test]
fn tracker_ends_a_conversation_after_three_quiet_ticks() {
    let me = PublicKey("me".into());
    let peer = PublicKey("peer".into());
    let mut tracker = ConversationTracker::default();
    let input = |tick, events| StepInput {
        tick,
        location: "Plaza".into(),
        allowed_locations: vec![],
        present_agents: vec![peer.clone()],
        events,
        messages: vec![],
        goal_due: false,
    };
    let heard = RealmEvent::Said {
        agent: peer.clone(),
        location: "Plaza".into(),
        text: "hi".into(),
    };
    let accepted = ActionOutcome::Accepted { detail: None };
    tracker.observe(
        1,
        &me,
        &input(1, vec![heard.clone()]),
        &Action::Wait,
        &accepted,
    );
    tracker.observe(
        2,
        &me,
        &input(2, vec![]),
        &Action::Say { text: "hey".into() },
        &accepted,
    );
    assert!(tracker.ended(4, "Plaza").is_empty());
    let ended = tracker.ended(5, "Plaza");
    assert_eq!(
        ended,
        [ConversationSummary {
            peer: peer.clone(),
            exchanges: 2,
            ticks: (1, 2),
            location: "Plaza".into()
        }]
    );
    assert!(tracker.ended(9, "Plaza").is_empty(), "reported once");
    // Own speech that was rejected is not an exchange.
    let rejected = ActionOutcome::Rejected {
        reason: "paused".into(),
    };
    tracker.observe(
        10,
        &me,
        &input(10, vec![]),
        &Action::Say { text: "x".into() },
        &rejected,
    );
    assert!(tracker.ended(20, "Plaza").is_empty());
}

#[test]
fn link_realm_tracks_presence_from_pushed_updates() {
    let me = PublicKey("me".into());
    let realm = LinkRealm::default();
    assert!(realm.view(&me).is_none());
    realm.apply(&RealmUpdate::Presence {
        agent: me.clone(),
        tick: 1,
        location: "Plaza".into(),
        locations: vec!["Plaza".into(), "Library".into()],
        present: vec![PublicKey("ada".into())],
    });
    let event = |e| RealmUpdate::Event {
        agent: me.clone(),
        tick: 2,
        event: e,
    };
    realm.apply(&event(RealmEvent::Arrived {
        agent: PublicKey("bob".into()),
        location: "Plaza".into(),
    }));
    realm.apply(&event(RealmEvent::Moved {
        agent: PublicKey("ada".into()),
        from: "Plaza".into(),
        to: "Library".into(),
    }));
    let view = realm.view(&me).unwrap();
    assert_eq!(view.present, [PublicKey("bob".into())]);
    let (events, _) = realm.take_input(&me);
    assert_eq!(events.len(), 2);
}

#[tokio::test]
async fn two_agents_converse_in_the_sandbox_and_remember_each_other() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let (ada_id, ada) = awake_agent(&store, &keychain, 1).await;
    let (bob_id, bob) = awake_agent(&store, &keychain, 2).await;
    let sandbox = Arc::new(SandboxRealm::new(Locations::default()));
    sandbox.join(ada_id, ada.clone(), None);
    sandbox.join(bob_id, bob.clone(), None);

    let ada_loop = agent_loop(
        &store,
        ada_id,
        vec![
            say("Hello Bob!"),
            say("Have you seen the Library?"),
            say("Let's go later."),
            wait(),
        ],
        sandbox.clone(),
    );
    let bob_loop = agent_loop(
        &store,
        bob_id,
        vec![
            say("Hi Ada!"),
            say("Not yet, is it nice?"),
            say("Sounds good."),
            wait(),
        ],
        sandbox.clone(),
    );
    let mut runner = Runner::new(
        sandbox.clone(),
        store.clone(),
        vec![
            RunnerAgent::new(ada_id, ada.clone(), ada_loop),
            RunnerAgent::new(bob_id, bob.clone(), bob_loop),
        ],
    );
    runner.goal_due_on = Some(1);

    let mut spoken = Vec::new();
    let mut ended = Vec::new();
    for tick in 1..=8 {
        for step in runner.tick(tick).await.unwrap() {
            if let Action::Say { text } = &step.outcome.action {
                assert_eq!(
                    step.outcome.action_outcome,
                    ActionOutcome::Accepted { detail: None }
                );
                spoken.push(text.clone());
            }
            ended.extend(step.ended.into_iter().map(|s| (step.agent_id, s)));
        }
    }
    assert!(spoken.len() >= 5, "only {} turns: {spoken:?}", spoken.len());
    assert_eq!(spoken[0], "Hello Bob!");
    assert_eq!(spoken[1], "Hi Ada!");

    // Each side noticed the end of the conversation once.
    assert_eq!(ended.len(), 2);
    for (id, peer) in [(ada_id, &bob), (bob_id, &ada)] {
        let memories = store.memories().list_memories(id, None).await.unwrap();
        let episodes_about_peer = memories
            .iter()
            .filter(|m| m.kind == MemoryKind::Episode && m.content.contains(&peer.0))
            .count();
        assert!(episodes_about_peer >= 2, "episodes mention the other agent");
        assert!(
            memories
                .iter()
                .any(|m| m.kind == MemoryKind::Relationship && m.subjects.contains(peer)),
            "relationship memory about the other agent"
        );
        let record = store
            .memories()
            .get_relationship(id, peer)
            .await
            .unwrap()
            .unwrap();
        assert!(record.summary.starts_with("Had a conversation with"));
    }
}

mod live;
