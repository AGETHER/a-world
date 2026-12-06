//! Realm host: presence of agents (ARCHITECTURE §5, MVP-26).
//!
//! The server owns one [`RealmState`]. An agent becomes present when it authenticates on
//! A-LINK (waking at its last location, or the default location on first wake), can be marked
//! paused by its client, and becomes asleep when it has had no connection for the grace period
//! (default 60 s). Presence and last locations are persisted so they are correct after a
//! restart: agents that were present stay present for one grace period after startup and then
//! sleep unless they reconnect. Arrivals and departures go to the public event log.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aworld_core::PublicKey;
use aworld_realm::{Locations, PresenceState, RealmEvent, RealmState};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::events::{self, EventLog};

/// Default time without a connection before an agent is marked asleep.
pub(crate) const DEFAULT_SLEEP_GRACE: Duration = Duration::from_secs(60);
/// Capacity of the presence signal channel.
pub(crate) const SIGNAL_CAPACITY: usize = 1_024;
const CHECK_INTERVAL: Duration = Duration::from_millis(250);

/// Stored presence of one agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PresenceRow {
    pub agent: PublicKey,
    /// Current location, or the last one while asleep.
    pub location: Option<String>,
    pub state: PresenceState,
}

/// Persistence for presence.
pub(crate) trait PresenceStore: Clone + Send + Sync + 'static {
    /// Every stored row.
    fn load(&self) -> impl Future<Output = Result<Vec<PresenceRow>, ()>> + Send;
    /// Inserts or replaces `row`.
    fn save(&self, row: &PresenceRow) -> impl Future<Output = Result<(), ()>> + Send;
}

/// Changes reported by the A-LINK gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PresenceSignal {
    /// The agent authenticated on a connection.
    Connected(PublicKey),
    /// The agent's last connection closed.
    Disconnected(PublicKey),
    /// The agent's client reported it paused (`true`) or resumed (`false`).
    Paused(PublicKey, bool),
}

/// Shared, read-only view of the realm for queries.
#[derive(Clone)]
pub(crate) struct WorldView {
    state: Arc<Mutex<RealmState>>,
}

impl WorldView {
    fn snapshot(&self) -> Option<RealmState> {
        self.state.lock().ok().map(|state| state.clone())
    }
}

struct World<S> {
    state: Arc<Mutex<RealmState>>,
    /// Last locations of asleep agents.
    last_location: HashMap<PublicKey, String>,
    /// Present agents without a connection, and since when.
    disconnected: HashMap<PublicKey, Instant>,
    store: S,
    grace: Duration,
}

/// Loads presence, then runs the presence task. Returns the query view and the signal sender.
pub(crate) async fn start<S: PresenceStore + EventLog>(
    store: S,
    locations: Locations,
    grace: Duration,
) -> (WorldView, mpsc::Sender<PresenceSignal>) {
    let mut state = RealmState::new(locations);
    let mut last_location = HashMap::new();
    let mut disconnected = HashMap::new();
    let now = Instant::now();
    match store.load().await {
        Ok(rows) => {
            for row in rows {
                match row.state {
                    PresenceState::Awake | PresenceState::Paused => {
                        // Restore without logging a new arrival; the agent must reconnect
                        // within the grace period to stay present.
                        state.join(&row.agent, row.location.as_deref());
                        if row.state == PresenceState::Paused {
                            state.set_paused(&row.agent, true);
                        }
                        disconnected.insert(row.agent, now);
                    }
                    PresenceState::Asleep => {
                        if let Some(location) = row.location {
                            last_location.insert(row.agent, location);
                        }
                    }
                }
            }
        }
        Err(()) => tracing::error!("cannot load presence; starting with an empty realm"),
    }
    let shared = Arc::new(Mutex::new(state));
    let (tx, rx) = mpsc::channel(SIGNAL_CAPACITY);
    let world = World {
        state: Arc::clone(&shared),
        last_location,
        disconnected,
        store,
        grace,
    };
    tokio::spawn(world.run(rx));
    (WorldView { state: shared }, tx)
}

impl<S: PresenceStore + EventLog> World<S> {
    async fn run(mut self, mut signals: mpsc::Receiver<PresenceSignal>) {
        let mut check = tokio::time::interval(CHECK_INTERVAL.min(self.grace));
        loop {
            tokio::select! {
                signal = signals.recv() => match signal {
                    Some(signal) => self.handle(signal).await,
                    None => break,
                },
                _ = check.tick() => self.sleep_expired().await,
            }
        }
    }

    fn with_state<T>(&self, f: impl FnOnce(&mut RealmState) -> T) -> Option<T> {
        self.state.lock().ok().map(|mut state| f(&mut state))
    }

    async fn handle(&mut self, signal: PresenceSignal) {
        match signal {
            PresenceSignal::Connected(agent) => {
                self.disconnected.remove(&agent);
                let last = self.last_location.remove(&agent);
                let arrived = self
                    .with_state(|state| state.join(&agent, last.as_deref()))
                    .flatten();
                if let Some(event) = arrived {
                    events::record(&self.store, &[event], OffsetDateTime::now_utc()).await;
                }
                self.persist(&agent).await;
            }
            PresenceSignal::Disconnected(agent) => {
                let present = self
                    .with_state(|state| state.presence(&agent) != PresenceState::Asleep)
                    .unwrap_or(false);
                if present {
                    self.disconnected.insert(agent, Instant::now());
                }
            }
            PresenceSignal::Paused(agent, paused) => {
                if self
                    .with_state(|state| state.set_paused(&agent, paused))
                    .unwrap_or(false)
                {
                    self.persist(&agent).await;
                }
            }
        }
    }

    async fn sleep_expired(&mut self) {
        let now = Instant::now();
        let expired: Vec<PublicKey> = self
            .disconnected
            .iter()
            .filter(|(_, since)| now.duration_since(**since) >= self.grace)
            .map(|(agent, _)| agent.clone())
            .collect();
        for agent in expired {
            self.disconnected.remove(&agent);
            let left = self.with_state(|state| state.leave(&agent)).flatten();
            if let Some(RealmEvent::Left { location, .. }) = &left {
                self.last_location.insert(agent.clone(), location.clone());
            }
            if let Some(event) = left {
                tracing::debug!("agent marked asleep after connection loss");
                events::record(&self.store, &[event], OffsetDateTime::now_utc()).await;
            }
            self.persist(&agent).await;
        }
    }

    async fn persist(&self, agent: &PublicKey) {
        let row = self.with_state(|state| PresenceRow {
            agent: agent.clone(),
            location: state
                .location_of(agent)
                .map(str::to_owned)
                .or_else(|| self.last_location.get(agent).cloned()),
            state: state.presence(agent),
        });
        if let Some(row) = row
            && self.store.save(&row).await.is_err()
        {
            tracing::warn!("cannot persist presence");
        }
    }
}

pub(crate) fn router(view: WorldView) -> Router {
    Router::new()
        .route("/presence", get(presence))
        .with_state(view)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PresenceParams {
    location: Option<String>,
}

/// One present agent in `GET /presence`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Present {
    pub agent: PublicKey,
    pub location: String,
    pub state: PresenceState,
}

async fn presence(
    State(view): State<WorldView>,
    params: Result<Query<PresenceParams>, axum::extract::rejection::QueryRejection>,
) -> Response {
    let Ok(Query(params)) = params else {
        return (
            StatusCode::BAD_REQUEST,
            "unknown or malformed query parameter",
        )
            .into_response();
    };
    let Some(state) = view.snapshot() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "presence unavailable").into_response();
    };
    if params
        .location
        .as_ref()
        .is_some_and(|location| !state.locations().contains(location))
    {
        return (StatusCode::NOT_FOUND, "unknown location").into_response();
    }
    let present: Vec<Present> = state
        .positions()
        .iter()
        .filter(|(_, location)| params.location.as_ref().is_none_or(|l| l == *location))
        .map(|(agent, location)| Present {
            agent: agent.clone(),
            location: location.clone(),
            state: state.presence(agent),
        })
        .collect();
    Json(present).into_response()
}

#[cfg(test)]
pub(crate) mod tests;
