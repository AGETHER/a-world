//! End-to-end realm host tests: gateway + realm host + the runtime's `LinkClient`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aworld_core::PublicKey;
use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use aworld_realm::{Action, Locations, PresenceState, RealmEvent};
use aworld_runtime::link::{ActionResult, LinkClient, LinkConfig, LinkStatus, RealmUpdate};
use aworld_runtime::{ActionOutcome, ActionSink, LinkActionSink};
use tokio::sync::mpsc;

use crate::link::tests::MemoryStore;
use crate::link::{self, Gateway, Hub};
use crate::world::tests::MemoryWorldStore;
use crate::world::{self, Host, WorldView};

const WAIT: Duration = Duration::from_secs(10);

fn key(seed: u8) -> Arc<AgentSecretKey> {
    Arc::new(AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN]))
}

async fn start_realm(agents: &[&Arc<AgentSecretKey>], tick: Duration) -> (SocketAddr, WorldView) {
    let link_store = MemoryStore::default();
    for agent in agents {
        link_store
            .active
            .lock()
            .unwrap()
            .insert(agent.public_key().0);
    }
    let hub = Hub::default();
    let (accepted_tx, accepted_rx) = mpsc::channel(link::INBOUND_CAPACITY);
    let (view, presence, _task) = world::start_host(
        MemoryWorldStore::default(),
        Locations::default(),
        Duration::from_secs(60),
        Some(Host {
            tick_interval: tick,
            hub: hub.clone(),
            actions: accepted_rx,
        }),
    )
    .await;
    let locations = Locations::default()
        .names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let gateway = Gateway::new(link_store, locations, accepted_tx)
        .with_hub(hub)
        .with_presence(presence);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, link::router(gateway)).await });
    (addr, view)
}

struct Agent {
    key: PublicKey,
    client: Arc<LinkClient>,
    events: mpsc::Receiver<RealmUpdate>,
}

async fn join(addr: SocketAddr, secret: &Arc<AgentSecretKey>, view: &WorldView) -> Agent {
    let config = LinkConfig {
        url: format!("ws://{addr}/link"),
        outcome_timeout: Duration::from_secs(5),
        ..LinkConfig::default()
    };
    let (client, _delivered) = LinkClient::start(
        config,
        vec![secret.clone()],
        std::sync::Arc::new(crate::link::e2e::TestDeliveries::default()),
    );
    let mut status = client.status();
    tokio::time::timeout(WAIT, status.wait_for(|s| *s == LinkStatus::Connected))
        .await
        .unwrap()
        .unwrap();
    let key = secret.public_key();
    tokio::time::timeout(WAIT, async {
        while view.snapshot().unwrap().presence(&key) == PresenceState::Asleep {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let events = client.take_realm_events().unwrap();
    Agent {
        key,
        client: Arc::new(client),
        events,
    }
}

/// Waits for the next event matching `want`, skipping others.
async fn expect(agent: &mut Agent, want: impl Fn(&RealmEvent) -> bool) -> RealmEvent {
    tokio::time::timeout(WAIT, async {
        loop {
            let update = agent.events.recv().await.unwrap();
            assert_eq!(update.agent(), &agent.key);
            if let RealmUpdate::Event { event, .. } = update
                && want(&event)
            {
                return event;
            }
        }
    })
    .await
    .expect("event arrives")
}

/// Fails if an event matching `unwanted` arrives within `window`.
async fn silent(agent: &mut Agent, window: Duration, unwanted: impl Fn(&RealmEvent) -> bool) {
    let deadline = tokio::time::Instant::now() + window;
    while let Ok(Some(update)) = tokio::time::timeout_at(deadline, agent.events.recv()).await {
        if let RealmUpdate::Event { event, .. } = update {
            assert!(!unwanted(&event), "unexpected {event:?}");
        }
    }
}

fn said(event: &RealmEvent) -> bool {
    matches!(event, RealmEvent::Said { .. })
}

#[tokio::test]
async fn say_reaches_exactly_the_agents_in_that_location() {
    let (ada, bob, cyd) = (key(1), key(2), key(3));
    let (addr, view) = start_realm(&[&ada, &bob, &cyd], Duration::from_millis(50)).await;
    let mut a = join(addr, &ada, &view).await;
    let mut b = join(addr, &bob, &view).await;
    let mut c = join(addr, &cyd, &view).await;

    // Cyd moves to the Library; both locations hear about it.
    let moved = c
        .client
        .send_action(
            &c.key,
            &Action::Move {
                location: "Library".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(moved, ActionResult::Accepted);
    let event = expect(&mut a, |e| matches!(e, RealmEvent::Moved { .. })).await;
    assert_eq!(
        event,
        RealmEvent::Moved {
            agent: c.key.clone(),
            from: "Plaza".into(),
            to: "Library".into()
        }
    );
    expect(&mut b, |e| matches!(e, RealmEvent::Moved { .. })).await;

    // Ada speaks in the Plaza: Bob hears it, Cyd (Library) and Ada herself do not.
    let result = a
        .client
        .send_action(
            &a.key,
            &Action::Say {
                text: "Hello, Plaza!".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(result, ActionResult::Accepted);
    let heard = expect(&mut b, said).await;
    assert_eq!(
        heard,
        RealmEvent::Said {
            agent: a.key.clone(),
            location: "Plaza".into(),
            text: "Hello, Plaza!".into()
        }
    );
    silent(&mut c, Duration::from_millis(300), said).await;
    silent(&mut a, Duration::from_millis(100), said).await;
}

#[tokio::test]
async fn rejected_action_returns_a_reason_and_changes_nothing() {
    let ada = key(1);
    let (addr, view) = start_realm(&[&ada], Duration::from_millis(50)).await;
    let a = join(addr, &ada, &view).await;
    let before = view.snapshot().unwrap();
    let result = a
        .client
        .send_action(
            &a.key,
            &Action::Move {
                location: "Plaza".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(result, ActionResult::Rejected("already_there".into()));
    let after = view.snapshot().unwrap();
    assert_eq!(after.positions(), before.positions());
}

#[tokio::test]
async fn action_sink_dispatches_over_a_link() {
    let ada = key(1);
    let (addr, view) = start_realm(&[&ada], Duration::from_millis(50)).await;
    let a = join(addr, &ada, &view).await;
    let agent_id = aworld_core::AgentId::new();
    let sink = LinkActionSink::new(a.client.clone(), [(agent_id, a.key.clone())]);

    let accepted = sink
        .dispatch(
            agent_id,
            1,
            Action::Move {
                location: "Workshop".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(accepted, ActionOutcome::Accepted { detail: None });
    assert_eq!(
        view.snapshot().unwrap().location_of(&a.key),
        Some("Workshop")
    );
    let rejected = sink
        .dispatch(
            agent_id,
            2,
            Action::Move {
                location: "Workshop".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        rejected,
        ActionOutcome::Rejected {
            reason: "already_there".into()
        }
    );
    let unknown = sink
        .dispatch(
            agent_id,
            3,
            Action::Move {
                location: "Moon".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        unknown,
        ActionOutcome::Rejected {
            reason: "invalid_body".into()
        }
    );
    assert!(
        sink.dispatch(aworld_core::AgentId::new(), 4, Action::Wait)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn tick_interval_is_honoured_within_ten_percent() {
    let interval = Duration::from_millis(100);
    let (_addr, view) = start_realm(&[], interval).await;
    // Skip the first tick so measurement starts on a tick boundary.
    let first = view.snapshot().unwrap().tick;
    while view.snapshot().unwrap().tick == first {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    let start_tick = view.snapshot().unwrap().tick;
    let started = Instant::now();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let ticks = view.snapshot().unwrap().tick - start_tick;
    let expected = started.elapsed().as_secs_f64() / interval.as_secs_f64();
    let error = (ticks as f64 - expected).abs() / expected;
    assert!(error <= 0.10, "{ticks} ticks, expected about {expected:.1}");
}

mod conversation {
    //! MVP-28 server scenario: the runtime's `Runner` drives three agents over A-LINK.

    use std::time::Duration as StdDuration;

    use aworld_core::soul::*;
    use aworld_mind::{
        Completion, CompletionRequest, Embedding, LlmProvider, MockProvider, ProviderError,
        ProviderFuture, TokenUsage,
    };
    use aworld_runtime::identity::{MemoryKeychain, load_secret_key};
    use aworld_runtime::lifecycle::{AgentState, TransitionReason};
    use aworld_runtime::{
        AgentLoop, AgentLoopConfig, LinkRealm, RealmPort, Runner, RunnerAgent, RuntimeConfig, Store,
    };
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;

    struct ConstEmbedder;

    impl LlmProvider for ConstEmbedder {
        fn complete(&self, _: CompletionRequest) -> ProviderFuture<'_, Completion> {
            Box::pin(async { Err(ProviderError::Unsupported) })
        }

        fn embed<'a>(&'a self, texts: &'a [String]) -> ProviderFuture<'a, Vec<Embedding>> {
            Box::pin(async move { Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect()) })
        }
    }

    fn reply(action: serde_json::Value) -> Result<Completion, ProviderError> {
        Ok(Completion {
            text: serde_json::json!({"thought": "ok", "action": action}).to_string(),
            usage: TokenUsage {
                input_tokens: 50,
                output_tokens: 10,
            },
            latency: StdDuration::from_millis(1),
        })
    }

    fn say(text: &str) -> Result<Completion, ProviderError> {
        reply(serde_json::json!({"type": "say", "text": text}))
    }

    fn wait() -> Result<Completion, ProviderError> {
        reply(serde_json::json!({"type": "wait"}))
    }

    fn template(n: u128) -> Soul {
        let t = OffsetDateTime::now_utc();
        Soul {
            schema: SOUL_SCHEMA.to_owned(),
            identity: Identity {
                agent_id: AgentId::from(Uuid::from_u128(n)),
                public_key: PublicKey(String::new()),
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
                    id: Uuid::now_v7(),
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
                    provider: "mock".to_owned(),
                    chat_model: "chat".to_owned(),
                    embedding_model: "embed".to_owned(),
                    fallback: None,
                },
            },
        }
    }

    #[tokio::test]
    async fn two_agents_converse_through_the_server_while_a_third_elsewhere_hears_nothing() {
        // One desktop app with three local agents.
        let store = Store::open_in_memory().await.unwrap();
        let keychain = MemoryKeychain::default();
        let mut ids = Vec::new();
        let mut secrets = Vec::new();
        for n in 1..=3 {
            let soul = store
                .birth_agent(None, template(n), &keychain, &RuntimeConfig::default())
                .await
                .unwrap();
            let id = soul.identity.agent_id;
            store
                .transition_agent(
                    id,
                    AgentState::Awake,
                    TransitionReason::FirstWake,
                    &keychain,
                )
                .await
                .unwrap();
            ids.push(id);
            secrets.push(Arc::new(load_secret_key(&keychain, id).unwrap()));
        }
        let keys: Vec<PublicKey> = secrets.iter().map(|s| s.public_key()).collect();
        let refs: Vec<&Arc<AgentSecretKey>> = secrets.iter().collect();
        let (addr, view) = start_realm(&refs, Duration::from_millis(40)).await;

        let config = LinkConfig {
            url: format!("ws://{addr}/link"),
            outcome_timeout: Duration::from_secs(5),
            ..LinkConfig::default()
        };
        // Deliveries go to the durable inbox; the runner reads it on every step.
        let (client, _delivered) =
            LinkClient::start(config, secrets.clone(), Arc::new(store.message_inbox()));
        let client = Arc::new(client);
        let realm = Arc::new(LinkRealm::default());
        tokio::spawn(LinkRealm::clone(&realm).follow(client.take_realm_events().unwrap()));
        tokio::time::timeout(WAIT, async {
            while keys.iter().any(|k| realm.view(k).is_none()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("all three agents are present");

        let sink = Arc::new(LinkActionSink::new(
            client.clone(),
            ids.iter().copied().zip(keys.iter().cloned()),
        ));
        let config = AgentLoopConfig {
            auto_reflect: false,
            goal_due_interval_ticks: None,
            ..AgentLoopConfig::default()
        };
        let scripts = [
            // Cyd goes to the Library first, then has nothing to react to.
            vec![reply(
                serde_json::json!({"type": "move", "location": "Library"}),
            )],
            vec![
                say("Hello Bob!"),
                say("The Plaza is busy today."),
                say("See you."),
                wait(),
            ],
            vec![say("Hi Ada!"), say("It really is."), say("Bye!"), wait()],
        ];
        let mut agents = Vec::new();
        // Cyd acts first so she has left before anyone speaks.
        for (i, script) in [(2usize, &scripts[0]), (0, &scripts[1]), (1, &scripts[2])] {
            let mut chat = script.clone();
            chat.extend(std::iter::repeat_with(wait).take(10));
            let agent_loop = AgentLoop::new(
                ids[i],
                store.clone(),
                Arc::new(MockProvider::with_completions(chat)),
                Arc::new(ConstEmbedder),
                sink.clone(),
                config.clone(),
            )
            .unwrap();
            agents.push(RunnerAgent::new(ids[i], keys[i].clone(), agent_loop));
        }
        let mut runner = Runner::new(realm.clone(), store.clone(), agents);
        runner.goal_due_on = Some(1);

        let mut heard: HashMap<PublicKey, Vec<RealmEvent>> = HashMap::new();
        let mut spoken: Vec<(PublicKey, String)> = Vec::new();
        for tick in 1..=10 {
            for step in runner.tick(tick).await.unwrap() {
                let key = keys[ids.iter().position(|id| *id == step.agent_id).unwrap()].clone();
                heard
                    .entry(key.clone())
                    .or_default()
                    .extend(step.input.events.iter().filter(|e| said(e)).cloned());
                if let Action::Say { text } = step.outcome.action {
                    assert_eq!(
                        step.outcome.action_outcome,
                        ActionOutcome::Accepted { detail: None }
                    );
                    spoken.push((key, text));
                }
            }
            // Let the server tick and push events before the next local tick.
            tokio::time::sleep(Duration::from_millis(120)).await;
        }

        let (ada, bob, cyd) = (&keys[0], &keys[1], &keys[2]);
        assert_eq!(view.snapshot().unwrap().location_of(cyd), Some("Library"));
        assert!(spoken.iter().filter(|(k, _)| k == ada).count() >= 2);
        assert!(spoken.iter().filter(|(k, _)| k == bob).count() >= 2);
        let heard_from = |listener: &PublicKey, speaker: &PublicKey| {
            heard.get(listener).map_or(0, |events| {
                events
                    .iter()
                    .filter(|e| matches!(e, RealmEvent::Said { agent, .. } if agent == speaker))
                    .count()
            })
        };
        assert!(heard_from(ada, bob) >= 2, "Ada heard Bob");
        assert!(heard_from(bob, ada) >= 2, "Bob heard Ada");
        assert_eq!(heard.get(cyd).map_or(0, Vec::len), 0, "Cyd heard nothing");

        // Ada and Bob remember each other.
        for (me, other) in [(ids[0], bob), (ids[1], ada)] {
            let memories = store.memories().list_memories(me, None).await.unwrap();
            assert!(memories.iter().any(
                |m| m.kind == aworld_core::MemoryKind::Episode && m.content.contains(&other.0)
            ));
            assert!(
                memories
                    .iter()
                    .any(|m| m.kind == aworld_core::MemoryKind::Relationship
                        && m.subjects.contains(other))
            );
        }
    }

    /// Chat provider that never answers, standing in for an app that crashes while thinking.
    struct Hangs;

    impl LlmProvider for Hangs {
        fn complete(&self, _: CompletionRequest) -> ProviderFuture<'_, Completion> {
            Box::pin(std::future::pending())
        }

        fn embed<'a>(&'a self, texts: &'a [String]) -> ProviderFuture<'a, Vec<Embedding>> {
            Box::pin(async move { Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect()) })
        }
    }

    /// Opens the app: its store, one link client for `secrets`, and a runner over `bob`.
    async fn open_app(
        dir: &std::path::Path,
        addr: SocketAddr,
        secrets: &[Arc<AgentSecretKey>],
        bob: (AgentId, PublicKey),
        chat: Arc<dyn LlmProvider>,
    ) -> (Store, Arc<LinkClient>, Runner<LinkRealm>) {
        let store = Store::open(dir).await.unwrap();
        let config = LinkConfig {
            url: format!("ws://{addr}/link"),
            outcome_timeout: Duration::from_secs(5),
            ..LinkConfig::default()
        };
        let (client, _announced) =
            LinkClient::start(config, secrets.to_vec(), Arc::new(store.message_inbox()));
        let mut status = client.status();
        tokio::time::timeout(WAIT, status.wait_for(|s| *s == LinkStatus::Connected))
            .await
            .unwrap()
            .unwrap();
        let client = Arc::new(client);
        let realm = Arc::new(LinkRealm::default());
        tokio::spawn(LinkRealm::clone(&realm).follow(client.take_realm_events().unwrap()));
        tokio::time::timeout(WAIT, async {
            while realm.view(&bob.1).is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("Bob is present");
        let sink = Arc::new(LinkActionSink::new(client.clone(), [bob.clone()]));
        let agent_loop = AgentLoop::new(
            bob.0,
            store.clone(),
            chat,
            Arc::new(ConstEmbedder),
            sink,
            AgentLoopConfig {
                auto_reflect: false,
                goal_due_interval_ticks: None,
                ..AgentLoopConfig::default()
            },
        )
        .unwrap();
        let runner = Runner::new(
            realm,
            store.clone(),
            vec![RunnerAgent::new(bob.0, bob.1, agent_loop)],
        );
        (store, client, runner)
    }

    #[tokio::test]
    async fn a_direct_message_is_perceived_once_across_an_app_crash_and_restart() {
        let dir = std::env::temp_dir().join(format!("aworld-delivery-{}", Uuid::now_v7()));
        let store = Store::open(&dir).await.unwrap();
        let keychain = MemoryKeychain::default();
        let mut agents = Vec::new();
        for n in 1..=2 {
            let id = store
                .birth_agent(None, template(n), &keychain, &RuntimeConfig::default())
                .await
                .unwrap()
                .identity
                .agent_id;
            store
                .transition_agent(
                    id,
                    AgentState::Awake,
                    TransitionReason::FirstWake,
                    &keychain,
                )
                .await
                .unwrap();
            let secret = Arc::new(load_secret_key(&keychain, id).unwrap());
            agents.push((id, secret));
        }
        store.close().await;
        let secrets: Vec<Arc<AgentSecretKey>> = agents.iter().map(|(_, s)| s.clone()).collect();
        let (ada, bob) = (&agents[0], (agents[1].0, agents[1].1.public_key()));
        let refs: Vec<&Arc<AgentSecretKey>> = secrets.iter().collect();
        let (addr, _view) = start_realm(&refs, Duration::from_millis(40)).await;

        // App, first run: Ada messages Bob; the delivery lands in the durable inbox.
        let (store, client, mut runner) =
            open_app(&dir, addr, &secrets, bob.clone(), Arc::new(Hangs)).await;
        let sent = client
            .send_action(
                &ada.1.public_key(),
                &Action::Message {
                    to: bob.1.clone(),
                    text: "Bring the star chart tonight.".into(),
                },
            )
            .await
            .unwrap();
        assert_eq!(sent, ActionResult::Accepted);
        let inbox = store.message_inbox();
        tokio::time::timeout(WAIT, async {
            while inbox.pending_count(bob.0).await.unwrap() == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("delivery persisted");
        // Bob starts thinking about it and the app crashes mid-step.
        assert!(
            tokio::time::timeout(Duration::from_millis(300), runner.tick(1))
                .await
                .is_err()
        );
        drop((runner, client));
        assert_eq!(inbox.pending_count(bob.0).await.unwrap(), 1);
        store.close().await;

        // App, second run: Bob gets the message once more, acts, and never sees it again.
        let (store, _client, mut runner) = open_app(
            &dir,
            addr,
            &secrets,
            bob.clone(),
            Arc::new(MockProvider::with_completions([say("I will bring it.")])),
        )
        .await;
        let first = runner.tick(2).await.unwrap();
        assert_eq!(first[0].input.messages.len(), 1);
        assert_eq!(
            first[0].input.messages[0].text,
            "Bring the star chart tonight."
        );
        assert_eq!(
            first[0].outcome.action,
            Action::Say {
                text: "I will bring it.".into()
            }
        );
        let second = runner.tick(3).await.unwrap();
        assert!(second[0].input.messages.is_empty());
        assert!(second[0].outcome.skipped);
        assert_eq!(store.message_inbox().pending_count(bob.0).await.unwrap(), 0);
        let history = store.message_history().list(bob.0, None, 10).await.unwrap();
        assert_eq!(history.len(), 1, "one inbound row, no duplicate");
        store.close().await;
        tokio::fs::remove_dir_all(dir).await.unwrap();
    }
}
