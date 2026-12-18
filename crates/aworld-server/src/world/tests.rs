use std::collections::HashMap;

use axum::body::{Body, to_bytes};
use axum::http::Request;
use tower::ServiceExt;

use super::*;
use crate::events::tests::MemoryLog;
use crate::events::{EventKind, EventQuery, LogEvent, LoggedEvent};

const GRACE: Duration = Duration::from_millis(200);
const WAIT: Duration = Duration::from_secs(5);

/// In-memory presence rows plus an in-memory event log.
#[derive(Clone, Default)]
pub(crate) struct MemoryWorldStore {
    rows: Arc<Mutex<HashMap<PublicKey, PresenceRow>>>,
    log: MemoryLog,
    pub(crate) hang_appends: bool,
    pub(crate) hang_saves: bool,
}

impl PresenceStore for MemoryWorldStore {
    async fn load(&self) -> Result<Vec<PresenceRow>, ()> {
        Ok(self
            .rows
            .lock()
            .map_err(|_| ())?
            .values()
            .cloned()
            .collect())
    }

    async fn save(&self, row: &PresenceRow) -> Result<(), ()> {
        if self.hang_saves {
            std::future::pending::<()>().await;
        }
        self.rows
            .lock()
            .map_err(|_| ())?
            .insert(row.agent.clone(), row.clone());
        Ok(())
    }
}

impl EventLog for MemoryWorldStore {
    async fn append(&self, event: &LogEvent) -> Result<i64, ()> {
        if self.hang_appends {
            std::future::pending::<()>().await;
        }
        self.log.append(event).await
    }

    async fn query(&self, query: &EventQuery) -> Result<Vec<LoggedEvent>, ()> {
        self.log.query(query).await
    }

    async fn prune(&self, age: time::Duration) -> Result<u64, ()> {
        self.log.prune(age).await
    }
}

impl MemoryWorldStore {
    fn row(&self, agent: &PublicKey) -> Option<PresenceRow> {
        self.rows.lock().unwrap().get(agent).cloned()
    }

    fn logged(&self) -> Vec<EventKind> {
        self.log
            .events
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.kind)
            .collect()
    }
}

fn key(name: &str) -> PublicKey {
    PublicKey(name.into())
}

async fn until(mut check: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("condition reached in time");
}

async fn present(view: &WorldView, location: &str) -> Vec<Present> {
    let response = router(view.clone())
        .oneshot(
            Request::get(format!("/presence?location={location}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn state_of(view: &WorldView, agent: &PublicKey) -> (PresenceState, Option<String>) {
    let state = view.snapshot().unwrap();
    (
        state.presence(agent),
        state.location_of(agent).map(str::to_owned),
    )
}

#[tokio::test]
async fn first_wake_spawns_at_the_default_location() {
    let store = MemoryWorldStore::default();
    let (view, signals) = start(store.clone(), Locations::default(), GRACE).await;
    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    until(|| state_of(&view, &key("ada")).0 == PresenceState::Awake).await;

    assert_eq!(
        present(&view, "Plaza").await,
        [Present {
            agent: key("ada"),
            location: "Plaza".into(),
            state: PresenceState::Awake
        }]
    );
    assert!(present(&view, "Library").await.is_empty());
    until(|| store.row(&key("ada")).is_some()).await;
    until(|| store.logged() == [EventKind::Arrived]).await;
}

#[tokio::test]
async fn connection_loss_beyond_grace_marks_asleep_and_wake_returns_to_last_location() {
    let store = MemoryWorldStore::default();
    store
        .save(&PresenceRow {
            agent: key("ada"),
            location: Some("Library".into()),
            state: PresenceState::Asleep,
        })
        .await
        .unwrap();
    let (view, signals) = start(store.clone(), Locations::default(), GRACE).await;

    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    until(|| state_of(&view, &key("ada")) == (PresenceState::Awake, Some("Library".into()))).await;

    let lost = tokio::time::Instant::now();
    signals
        .send(PresenceSignal::Disconnected(key("ada")))
        .await
        .unwrap();
    until(|| state_of(&view, &key("ada")).0 == PresenceState::Asleep).await;
    until(|| {
        store
            .row(&key("ada"))
            .is_some_and(|r| r.state == PresenceState::Asleep)
    })
    .await;
    assert!(lost.elapsed() >= GRACE, "not before the grace period");
    assert_eq!(
        store.row(&key("ada")),
        Some(PresenceRow {
            agent: key("ada"),
            location: Some("Library".into()),
            state: PresenceState::Asleep
        })
    );

    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    until(|| state_of(&view, &key("ada")) == (PresenceState::Awake, Some("Library".into()))).await;
    until(|| store.logged() == [EventKind::Arrived, EventKind::Left, EventKind::Arrived]).await;
}

#[tokio::test]
async fn reconnecting_within_the_grace_period_keeps_the_agent_present() {
    let store = MemoryWorldStore::default();
    let (view, signals) = start(store.clone(), Locations::default(), GRACE).await;
    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    signals
        .send(PresenceSignal::Disconnected(key("ada")))
        .await
        .unwrap();
    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    tokio::time::sleep(GRACE * 3).await;
    assert_eq!(state_of(&view, &key("ada")).0, PresenceState::Awake);
    assert_eq!(store.logged(), [EventKind::Arrived]);
}

#[tokio::test]
async fn presence_is_restored_after_restart_then_expires_without_a_connection() {
    let store = MemoryWorldStore::default();
    for (agent, location, state) in [
        ("ada", "Workshop", PresenceState::Awake),
        ("bob", "Library", PresenceState::Paused),
        ("cyd", "Plaza", PresenceState::Asleep),
    ] {
        store
            .save(&PresenceRow {
                agent: key(agent),
                location: Some(location.into()),
                state,
            })
            .await
            .unwrap();
    }
    let (view, signals) = start(store.clone(), Locations::default(), GRACE).await;
    assert_eq!(
        state_of(&view, &key("ada")),
        (PresenceState::Awake, Some("Workshop".into()))
    );
    assert_eq!(
        state_of(&view, &key("bob")),
        (PresenceState::Paused, Some("Library".into()))
    );
    assert_eq!(state_of(&view, &key("cyd")).0, PresenceState::Asleep);

    // Ada reconnects in time; Bob does not.
    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    until(|| state_of(&view, &key("bob")).0 == PresenceState::Asleep).await;
    assert_eq!(state_of(&view, &key("ada")).0, PresenceState::Awake);
    // Restoring is not a new arrival; Bob's departure is logged.
    until(|| store.logged() == [EventKind::Left]).await;
}

#[tokio::test]
async fn paused_state_is_reported_and_persisted() {
    let store = MemoryWorldStore::default();
    let (view, signals) = start(store.clone(), Locations::default(), GRACE).await;
    signals
        .send(PresenceSignal::Connected(key("ada")))
        .await
        .unwrap();
    signals
        .send(PresenceSignal::Paused(key("ada"), true))
        .await
        .unwrap();
    until(|| state_of(&view, &key("ada")).0 == PresenceState::Paused).await;
    until(|| {
        store
            .row(&key("ada"))
            .is_some_and(|r| r.state == PresenceState::Paused)
    })
    .await;
    assert_eq!(
        present(&view, "Plaza").await[0].state,
        PresenceState::Paused
    );
    // Pausing an asleep agent changes nothing.
    signals
        .send(PresenceSignal::Paused(key("zed"), true))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(state_of(&view, &key("zed")).0, PresenceState::Asleep);
}

#[tokio::test]
async fn unknown_location_query_is_not_found() {
    let (view, _signals) = start(MemoryWorldStore::default(), Locations::default(), GRACE).await;
    let response = router(view)
        .oneshot(
            Request::get("/presence?location=Moon")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

// R2 (docs/ROADMAP.md): the public event log is a sufficient record of where agents are.

fn signed_key(seed: u8) -> aworld_core::crypto::AgentSecretKey {
    aworld_core::crypto::AgentSecretKey::from_bytes(&[seed; aworld_core::crypto::SECRET_KEY_LEN])
}

/// An accepted action from `secret`, as the A-LINK gateway hands it to the host.
fn accepted(secret: &aworld_core::crypto::AgentSecretKey, action: Action) -> Accepted {
    use aworld_core::envelope::{Kind, UnsignedEnvelope};
    let (kind, body) = match &action {
        Action::Move { location } => (Kind::Move, serde_json::json!({ "location": location })),
        Action::Say { text } => (Kind::Say, serde_json::json!({ "text": text })),
        _ => (Kind::Wait, serde_json::json!({})),
    };
    let envelope = UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: secret.public_key(),
        to: None,
        kind,
        body: body.as_object().cloned().unwrap_or_default(),
        ts: 0,
    }
    .sign(secret)
    .unwrap();
    Accepted { envelope, action }
}

/// The realm event a log row records. Direct message bodies are not logged, so a replayed
/// `Messaged` carries no text.
fn realm_event(row: &LoggedEvent) -> RealmEvent {
    let location = || row.location.clone().unwrap();
    match row.kind {
        EventKind::Arrived => RealmEvent::Arrived {
            agent: row.agent.clone(),
            location: location(),
        },
        EventKind::Left => RealmEvent::Left {
            agent: row.agent.clone(),
            location: location(),
        },
        EventKind::Moved => RealmEvent::Moved {
            agent: row.agent.clone(),
            from: row.from.clone().unwrap(),
            to: location(),
        },
        EventKind::Said => RealmEvent::Said {
            agent: row.agent.clone(),
            location: location(),
            text: row.text.clone().unwrap_or_default(),
        },
        EventKind::Messaged => RealmEvent::Messaged {
            agent: row.agent.clone(),
            to: row.to.clone().unwrap(),
            text: String::new(),
        },
    }
}

/// Replays the whole stored log, oldest first, from an empty realm.
fn replayed(store: &MemoryWorldStore) -> std::collections::BTreeMap<PublicKey, String> {
    let events: Vec<RealmEvent> = store
        .log
        .events
        .lock()
        .unwrap()
        .iter()
        .map(realm_event)
        .collect();
    aworld_realm::replay_positions(Default::default(), &events).expect("consistent event log")
}

/// Present agents according to the persisted presence rows.
fn persisted(store: &MemoryWorldStore) -> std::collections::BTreeMap<PublicKey, String> {
    store
        .rows
        .lock()
        .unwrap()
        .values()
        .filter(|row| row.state != PresenceState::Asleep)
        .map(|row| (row.agent.clone(), row.location.clone().unwrap()))
        .collect()
}

async fn host(
    store: &MemoryWorldStore,
    locations: Locations,
) -> (
    WorldView,
    mpsc::Sender<PresenceSignal>,
    mpsc::Sender<Accepted>,
) {
    let (actions, inbox) = mpsc::channel(16);
    let (view, signals, _task) = start_host(
        store.clone(),
        locations,
        GRACE,
        Some(Host {
            tick_interval: Duration::from_millis(20),
            hub: Hub::default(),
            actions: inbox,
        }),
    )
    .await;
    (view, signals, actions)
}

#[tokio::test]
async fn event_log_replays_to_the_live_and_persisted_realm_across_a_restart() {
    let store = MemoryWorldStore::default();
    let (ada, bob) = (signed_key(1), signed_key(2));
    let (view, signals, actions) = host(&store, Locations::default()).await;
    for agent in [&ada, &bob] {
        signals
            .send(PresenceSignal::Connected(agent.public_key()))
            .await
            .unwrap();
    }
    until(|| store.logged().len() == 2).await;
    for action in [
        accepted(
            &ada,
            Action::Move {
                location: "Library".into(),
            },
        ),
        accepted(
            &bob,
            Action::Say {
                text: "Anyone here?".into(),
            },
        ),
    ] {
        actions.send(action).await.unwrap();
    }
    until(|| store.logged().len() == 4).await;
    for action in [
        accepted(
            &ada,
            Action::Move {
                location: "Workshop".into(),
            },
        ),
        accepted(
            &bob,
            Action::Move {
                location: "Library".into(),
            },
        ),
    ] {
        actions.send(action).await.unwrap();
    }
    until(|| store.logged().len() == 6).await;
    signals
        .send(PresenceSignal::Disconnected(bob.public_key()))
        .await
        .unwrap();
    until(|| store.logged().len() == 7).await;
    until(|| persisted(&store).len() == 1).await;

    let live = view.snapshot().unwrap().positions().clone();
    assert_eq!(
        live,
        std::collections::BTreeMap::from([(ada.public_key(), "Workshop".to_owned())])
    );
    assert_eq!(replayed(&store), live);
    assert_eq!(persisted(&store), live);

    // Restart: the host is rebuilt from persisted presence only.
    drop((signals, actions));
    let (view, _signals, _actions) = host(&store, Locations::default()).await;
    assert_eq!(view.snapshot().unwrap().positions(), &replayed(&store));
    // Nobody reconnects; after the grace period the log and the realm agree again.
    until(|| view.snapshot().unwrap().positions().is_empty()).await;
    until(|| store.logged().len() == 8).await;
    assert!(replayed(&store).is_empty());
}

#[tokio::test]
async fn restart_with_a_removed_location_keeps_the_event_log_replayable() {
    let store = MemoryWorldStore::default();
    let ada = signed_key(1);
    let custom = Locations::new(vec!["Plaza".into(), "Observatory".into()]).unwrap();
    let (_view, signals, actions) = host(&store, custom).await;
    signals
        .send(PresenceSignal::Connected(ada.public_key()))
        .await
        .unwrap();
    actions
        .send(accepted(
            &ada,
            Action::Move {
                location: "Observatory".into(),
            },
        ))
        .await
        .unwrap();
    until(|| store.logged().len() == 2).await;
    until(|| persisted(&store).get(&ada.public_key()).map(String::as_str) == Some("Observatory"))
        .await;

    // The server restarts with a configuration that no longer has the Observatory.
    drop((signals, actions));
    let (view, signals, _actions) = host(&store, Locations::default()).await;
    signals
        .send(PresenceSignal::Connected(ada.public_key()))
        .await
        .unwrap();
    until(|| persisted(&store).get(&ada.public_key()).map(String::as_str) == Some("Plaza")).await;

    until(|| store.logged().len() == 4).await;
    assert_eq!(view.snapshot().unwrap().positions(), &replayed(&store));
    assert_eq!(persisted(&store), replayed(&store));
}

#[tokio::test]
async fn presence_writer_drains_latest_snapshots_with_a_bounded_queue() {
    let store = MemoryWorldStore::default();
    let (mut writer, task) = PresenceWriter::spawn(store.clone(), std::future::pending());
    for i in 0..PRESENCE_WRITE_CAPACITY {
        writer.save(PresenceRow {
            agent: key(&i.to_string()),
            location: Some("Plaza".into()),
            state: PresenceState::Awake,
        });
    }
    let latest = PresenceRow {
        agent: key("0"),
        location: Some("Library".into()),
        state: PresenceState::Asleep,
    };
    writer.save(latest.clone());
    writer.save(PresenceRow {
        agent: key("overflow"),
        location: Some("Plaza".into()),
        state: PresenceState::Awake,
    });
    assert_eq!(writer.drops.total, 1);
    assert_eq!(
        writer.pending.lock().unwrap().rows.len(),
        PRESENCE_WRITE_CAPACITY
    );
    drop(writer);
    tokio::time::timeout(WAIT, task).await.unwrap().unwrap();

    assert_eq!(store.row(&latest.agent), Some(latest));
    assert_eq!(store.rows.lock().unwrap().len(), PRESENCE_WRITE_CAPACITY);
    assert!(store.row(&key("overflow")).is_none());
}

#[tokio::test]
async fn shutdown_waits_for_both_writers_to_drain() {
    let store = MemoryWorldStore::default();
    let (_view, signals, task) = start_host(store.clone(), Locations::default(), GRACE, None).await;
    for agent in ["ada", "bob"] {
        signals
            .try_send(PresenceSignal::Connected(key(agent)))
            .unwrap();
    }
    drop(signals);
    tokio::time::timeout(WAIT, task).await.unwrap().unwrap();

    assert_eq!(store.logged(), [EventKind::Arrived, EventKind::Arrived]);
    assert_eq!(store.rows.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn shutdown_is_bounded_with_both_writers_stalled() {
    let store = MemoryWorldStore {
        hang_appends: true,
        hang_saves: true,
        ..Default::default()
    };
    let (_view, signals, task) = start_host(store, Locations::default(), GRACE, None).await;
    // Without the shared deadline, draining this backlog would take at least 4 s
    // of presence timeouts and over 12 s of event retries.
    for i in 0..16 {
        signals
            .try_send(PresenceSignal::Connected(key(&i.to_string())))
            .unwrap();
    }
    drop(signals);
    tokio::time::timeout(WRITER_DRAIN_TIMEOUT + Duration::from_secs(1), task)
        .await
        .expect("shutdown must cut off stalled writers")
        .unwrap();
}
