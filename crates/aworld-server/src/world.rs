//! Realm host: presence of agents (ARCHITECTURE §5, MVP-26).
//!
//! The server owns one [`RealmState`]. An agent becomes present when it authenticates on
//! A-LINK (waking at its last location, or the default location on first wake), can be marked
//! paused by its client, and becomes asleep when it has had no connection for the grace period
//! (default 60 s). Presence and last locations are persisted so they are correct after a
//! restart: agents that were present stay present for one grace period after startup and then
//! sleep unless they reconnect. An agent restored at a location that is no longer configured
//! is logged as having left it and wakes at the default location on reconnect, so the public
//! event log still replays to the realm's positions. Arrivals and departures go to the public
//! event log.
//! Bounded background writers persist snapshots and events independently.

use std::collections::{HashMap, VecDeque};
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
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::config::{PRESENCE_WRITE_CAPACITY, PRESENCE_WRITE_TIMEOUT, WRITER_DRAIN_TIMEOUT};
use crate::events::{self, EventLog};
use crate::link::{Accepted, Hub, ServerFrame};
use aworld_realm::Action;
use uuid::Uuid;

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

/// One queued snapshot per agent, with the oldest pending agent serviced first.
#[derive(Default)]
struct PendingPresence {
    rows: HashMap<PublicKey, PresenceRow>,
    order: VecDeque<PublicKey>,
}

impl PendingPresence {
    fn insert(&mut self, row: PresenceRow) -> bool {
        if self.rows.len() == PRESENCE_WRITE_CAPACITY && !self.rows.contains_key(&row.agent) {
            return false;
        }
        let agent = row.agent.clone();
        if self.rows.insert(agent.clone(), row).is_none() {
            self.order.push_back(agent);
        }
        true
    }

    fn pop(&mut self) -> Option<PresenceRow> {
        self.order
            .pop_front()
            .and_then(|agent| self.rows.remove(&agent))
    }
}

struct PresenceWriter {
    pending: Arc<Mutex<PendingPresence>>,
    wake: mpsc::Sender<()>,
    drops: events::WriteDrops,
}

impl PresenceWriter {
    fn spawn<S: PresenceStore>(
        store: S,
        deadline: impl Future<Output = ()> + Send + 'static,
    ) -> (Self, JoinHandle<()>) {
        let pending = Arc::new(Mutex::new(PendingPresence::default()));
        let rows = Arc::clone(&pending);
        let (wake, mut ready) = mpsc::channel(1);
        let task = tokio::spawn(async move {
            let mut failures = events::WriteDrops::default();
            let mut in_flight = false;
            tokio::select! {
                biased;
                () = deadline => {
                    let queued = rows.lock().map_or(0, |pending| pending.rows.len());
                    let presence_shutdown_drops = queued + usize::from(in_flight);
                    tracing::warn!(presence_shutdown_drops, "presence writer drain timed out");
                }
                () = async {
                    while ready.recv().await.is_some() {
                        loop {
                            let row = rows.lock().ok().and_then(|mut pending| pending.pop());
                            let Some(row) = row else { break };
                            in_flight = true;
                            let saved = tokio::time::timeout(PRESENCE_WRITE_TIMEOUT, store.save(&row)).await;
                            in_flight = false;
                            if !matches!(saved, Ok(Ok(()))) && failures.increment() {
                                tracing::warn!(
                                    presence_write_failures = failures.total,
                                    "cannot persist presence"
                                );
                            }
                        }
                    }
                } => {}
            }
        });
        (
            Self {
                pending,
                wake,
                drops: events::WriteDrops::default(),
            },
            task,
        )
    }

    fn save(&mut self, row: PresenceRow) {
        let queued = !self.wake.is_closed()
            && self
                .pending
                .lock()
                .is_ok_and(|mut pending| pending.insert(row));
        if queued {
            // A full wake channel already has a notification for the pending map.
            let _ = self.wake.try_send(());
        } else if self.drops.increment() {
            tracing::warn!(
                presence_queue_drops = self.drops.total,
                "presence writer queue unavailable; dropping snapshot"
            );
        }
    }
}

async fn writer_deadline(mut shutdown: watch::Receiver<()>) {
    // The actor drops the sender after it has stopped producing writes.
    let _ = shutdown.changed().await;
    tokio::time::sleep(WRITER_DRAIN_TIMEOUT).await;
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
    pub(crate) fn snapshot(&self) -> Option<RealmState> {
        self.state.lock().ok().map(|state| state.clone())
    }
}

/// Tick clock and routing for a realm host that applies actions (MVP-27).
pub(crate) struct Host {
    /// Interval between ticks.
    pub tick_interval: Duration,
    /// Pushes events and outcomes to connected agents.
    pub hub: Hub,
    /// Actions accepted by the A-LINK gateway.
    pub actions: mpsc::Receiver<Accepted>,
}

struct World {
    state: Arc<Mutex<RealmState>>,
    hub: Option<Hub>,
    /// `move`, `say` and `wait` actions waiting for the next tick, in arrival order.
    pending: Vec<(PublicKey, Uuid, Action)>,
    /// Last locations of asleep agents.
    last_location: HashMap<PublicKey, String>,
    /// Present agents without a connection, and since when.
    disconnected: HashMap<PublicKey, Instant>,
    events: events::Writer,
    presence: PresenceWriter,
    grace: Duration,
}

/// Loads presence, then runs the presence task. Returns the query view and the signal sender.
#[cfg(test)]
pub(crate) async fn start<S: PresenceStore + EventLog>(
    store: S,
    locations: Locations,
    grace: Duration,
) -> (WorldView, mpsc::Sender<PresenceSignal>) {
    let (view, signals, _) = start_host(store, locations, grace, None).await;
    (view, signals)
}

/// Like [`start`], and with a [`Host`] also runs the tick clock: actions are applied with the
/// `aworld-realm` rules each tick, outcomes go to the acting agent, and events go to the agents
/// that perceive them. The returned task finishes after signal senders close and writers drain.
pub(crate) async fn start_host<S: PresenceStore + EventLog>(
    store: S,
    locations: Locations,
    grace: Duration,
    host: Option<Host>,
) -> (WorldView, mpsc::Sender<PresenceSignal>, JoinHandle<()>) {
    let mut state = RealmState::new(locations);
    let mut last_location = HashMap::new();
    let mut disconnected = HashMap::new();
    let now = Instant::now();
    let (shutdown, stopped) = watch::channel(());
    let (mut events, event_task) =
        events::Writer::spawn(store.clone(), writer_deadline(stopped.clone()));
    match store.load().await {
        Ok(rows) => {
            for row in rows {
                let removed = row
                    .location
                    .as_deref()
                    .filter(|location| !state.locations().contains(location))
                    .map(str::to_owned);
                match row.state {
                    PresenceState::Awake | PresenceState::Paused if removed.is_some() => {
                        // Its location was removed from the configuration. Record the
                        // departure instead of silently relocating the agent.
                        let event = RealmEvent::Left {
                            agent: row.agent.clone(),
                            location: removed.unwrap_or_default(),
                        };
                        events.record(&event, OffsetDateTime::now_utc());
                        let asleep = PresenceRow {
                            agent: row.agent,
                            location: None,
                            state: PresenceState::Asleep,
                        };
                        if store.save(&asleep).await.is_err() {
                            tracing::warn!("cannot persist presence");
                        }
                    }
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
    let (hub, tick_interval, actions) = match host {
        Some(host) => (Some(host.hub), Some(host.tick_interval), Some(host.actions)),
        None => (None, None, None),
    };
    let (presence, presence_task) = PresenceWriter::spawn(store, writer_deadline(stopped));
    let world = World {
        state: Arc::clone(&shared),
        hub,
        pending: Vec::new(),
        last_location,
        disconnected,
        events,
        presence,
        grace,
    };
    let task = tokio::spawn(async move {
        world.run(rx, actions, tick_interval).await;
        drop(shutdown);
        let (events, presence) = tokio::join!(event_task, presence_task);
        if events.is_err() || presence.is_err() {
            tracing::error!("realm persistence task stopped unexpectedly");
        }
    });
    (WorldView { state: shared }, tx, task)
}

impl World {
    async fn run(
        mut self,
        mut signals: mpsc::Receiver<PresenceSignal>,
        mut actions: Option<mpsc::Receiver<Accepted>>,
        tick_interval: Option<Duration>,
    ) {
        let mut check = tokio::time::interval(CHECK_INTERVAL.min(self.grace));
        let ticking = tick_interval.is_some();
        let mut ticks = tokio::time::interval_at(
            Instant::now() + tick_interval.unwrap_or(Duration::from_secs(3600)),
            tick_interval.unwrap_or(Duration::from_secs(3600)),
        );
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                signal = signals.recv() => match signal {
                    Some(signal) => self.handle(signal),
                    None => break,
                },
                accepted = async { actions.as_mut()?.recv().await }, if actions.is_some() => {
                    match accepted {
                        Some(accepted) => self.accept(accepted),
                        None => actions = None,
                    }
                }
                _ = ticks.tick(), if ticking => self.tick(),
                _ = check.tick() => self.sleep_expired(),
            }
        }
        // The gateway has stopped sending. Apply any actions buffered before shutdown.
        if let Some(mut actions) = actions {
            actions.close();
            while let Some(accepted) = actions.recv().await {
                self.accept(accepted);
            }
        }
        if !self.pending.is_empty() {
            self.tick();
        }
    }

    fn push(&self, agent: &PublicKey, frame: ServerFrame) {
        if let Some(hub) = &self.hub {
            hub.push(agent, frame);
        }
    }

    /// Tells `agent` its location and who else is there.
    fn send_presence(&self, agent: &PublicKey) {
        let Some(frame) = self.with_state(|state| {
            let location = state.location_of(agent)?.to_owned();
            Some(ServerFrame::Presence {
                agent: agent.clone(),
                tick: state.tick,
                present: state
                    .agents_at(&location)
                    .filter(|other| *other != agent)
                    .cloned()
                    .collect(),
                locations: state
                    .locations()
                    .names()
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                location,
            })
        }) else {
            return;
        };
        if let Some(frame) = frame {
            self.push(agent, frame);
        }
    }

    fn outcome(&self, agent: &PublicKey, id: Uuid, reason: Option<String>) {
        self.push(
            agent,
            ServerFrame::Outcome {
                agent: agent.clone(),
                id,
                accepted: reason.is_none(),
                reason,
            },
        );
    }

    /// Sends `event` to every present agent that perceives it, except its actor.
    fn route(&self, tick: u64, event: &RealmEvent) {
        if let Some(listeners) = self.with_state(|state| state.recipients(event)) {
            self.deliver(tick, event, listeners);
        }
    }

    fn deliver(&self, tick: u64, event: &RealmEvent, listeners: Vec<PublicKey>) {
        for listener in listeners {
            self.push(
                &listener,
                ServerFrame::Event {
                    agent: listener.clone(),
                    tick,
                    event: event.clone(),
                },
            );
        }
    }

    fn accept(&mut self, accepted: Accepted) {
        let agent = accepted.envelope.from.clone();
        let id = accepted.envelope.id;
        match accepted.action {
            // Already queued for the recipient by the gateway; only the public record remains.
            Action::Message { to, text } => {
                let event = RealmEvent::Messaged {
                    agent: agent.clone(),
                    to,
                    text,
                };
                self.events.record(&event, OffsetDateTime::now_utc());
                self.outcome(&agent, id, None);
            }
            action => self.pending.push((agent, id, action)),
        }
    }

    /// Applies the pending actions with the realm rules.
    fn tick(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        let actions: Vec<(PublicKey, Action)> = pending
            .iter()
            .map(|(agent, _, action)| (agent.clone(), action.clone()))
            .collect();
        let Some((tick, routed)) = self.with_state(|state| {
            let routed = state.tick_with_recipients(&actions);
            (state.tick, routed)
        }) else {
            return;
        };
        let now = OffsetDateTime::now_utc();
        for ((agent, id, _), (event, listeners)) in pending.iter().zip(routed) {
            match &event {
                RealmEvent::ActionRejected { reason, .. } => {
                    self.outcome(agent, *id, Some(reason.clone()));
                }
                event => {
                    self.outcome(agent, *id, None);
                    self.deliver(tick, event, listeners);
                    if let RealmEvent::Moved { .. } = event {
                        self.persist(agent);
                        self.send_presence(agent);
                    }
                }
            }
            self.events.record(&event, now);
        }
    }

    fn with_state<T>(&self, f: impl FnOnce(&mut RealmState) -> T) -> Option<T> {
        self.state.lock().ok().map(|mut state| f(&mut state))
    }

    fn handle(&mut self, signal: PresenceSignal) {
        match signal {
            PresenceSignal::Connected(agent) => {
                self.disconnected.remove(&agent);
                let last = self.last_location.remove(&agent);
                let arrived = self
                    .with_state(|state| state.join(&agent, last.as_deref()))
                    .flatten();
                if let Some(event) = arrived {
                    let tick = self.with_state(|state| state.tick).unwrap_or(0);
                    self.route(tick, &event);
                    self.events.record(&event, OffsetDateTime::now_utc());
                }
                self.persist(&agent);
                self.send_presence(&agent);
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
                    self.persist(&agent);
                }
            }
        }
    }

    fn sleep_expired(&mut self) {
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
                let tick = self.with_state(|state| state.tick).unwrap_or(0);
                self.route(tick, &event);
                self.events.record(&event, OffsetDateTime::now_utc());
            }
            self.persist(&agent);
        }
    }

    fn persist(&mut self, agent: &PublicKey) {
        let row = self.with_state(|state| PresenceRow {
            agent: agent.clone(),
            location: state
                .location_of(agent)
                .map(str::to_owned)
                .or_else(|| self.last_location.get(agent).cloned()),
            state: state.presence(agent),
        });
        if let Some(row) = row {
            self.presence.save(row);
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
