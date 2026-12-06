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
        self.rows
            .lock()
            .map_err(|_| ())?
            .insert(row.agent.clone(), row.clone());
        Ok(())
    }
}

impl EventLog for MemoryWorldStore {
    async fn append(&self, event: &LogEvent) -> Result<i64, ()> {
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
    assert_eq!(store.logged(), [EventKind::Arrived]);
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
    assert_eq!(
        store.logged(),
        [EventKind::Arrived, EventKind::Left, EventKind::Arrived]
    );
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
    assert_eq!(store.logged(), [EventKind::Left]);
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
