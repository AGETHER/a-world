//! End-to-end realm host tests: gateway + realm host + the runtime's `LinkClient`.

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
    let (view, presence) = world::start_host(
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
    let (client, _delivered) = LinkClient::start(config, vec![secret.clone()]);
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
            assert_eq!(update.agent, agent.key);
            if want(&update.event) {
                return update.event;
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
        assert!(!unwanted(&update.event), "unexpected {:?}", update.event);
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
