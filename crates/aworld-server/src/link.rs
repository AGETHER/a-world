//! A-LINK v1 WebSocket gateway (ARCHITECTURE §6, docs/protocol/A_LINK_V1.md).
//!
//! One connection per desktop app; several local agents authenticate on it with
//! challenge–response. Every inbound envelope is checked in this order: shape and version,
//! sender authenticated on this connection, signature, timestamp window, body, replay.
//!
//! Direct messages (`kind = message`) are stored in a bounded per-recipient queue with expiry
//! and pushed to the recipient's connection as soon as it is online; queued messages are
//! delivered in order when the recipient authenticates (wakes). A message leaves the queue only
//! when the recipient's client confirms it with `received`. Every accepted envelope is also
//! handed to the realm channel (`say`, `move`, `wait` are applied by the realm host, MVP-27).

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aworld_core::crypto::{AgentSignature, validate_public_key, verify};
use aworld_core::envelope::{Envelope, EnvelopeError, Kind, auth_signing_bytes};
use aworld_core::{BodySummary, PublicKey};
use aworld_realm::Action;
use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use tokio::sync::{mpsc, watch};
use uuid::Uuid;

/// Largest accepted WebSocket message.
pub(crate) const MAX_FRAME_BYTES: usize = 64 * 1024;
/// How long a challenge nonce stays valid.
pub(crate) const NONCE_TTL: Duration = Duration::from_secs(30);
/// Maximum agents (authenticated or pending) per connection.
pub(crate) const MAX_AGENTS_PER_CONNECTION: usize = 16;
/// Random bytes in a challenge nonce.
const NONCE_BYTES: usize = 32;
/// Capacity of the accepted-envelope channel.
pub(crate) const INBOUND_CAPACITY: usize = 1_024;
/// Default maximum queued direct messages per recipient.
pub(crate) const DEFAULT_QUEUE_MAX: u32 = 100;
/// Default lifetime of a queued direct message.
pub(crate) const DEFAULT_QUEUE_TTL: time::Duration = time::Duration::hours(24);
/// Capacity of a connection's push channel.
const NOTIFY_CAPACITY: usize = 256;

/// Result of adding a message to a recipient's queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Enqueued {
    Queued,
    Full,
}

/// Storage the gateway needs: registry lookups and replay protection.
pub(crate) trait LinkStore: Clone + Send + Sync + 'static {
    /// Whether `key` belongs to a registered, active and not banned agent.
    fn is_active_agent(&self, key: &PublicKey) -> impl Future<Output = Result<bool, ()>> + Send;
    /// Records `id`; returns `false` if it was seen before.
    fn claim_envelope_id(&self, id: Uuid) -> impl Future<Output = Result<bool, ()>> + Send;
    /// Appends a direct message to its recipient's queue unless the recipient already has
    /// `max` unexpired messages. Expired messages (older than `ttl`) are removed first.
    fn enqueue(
        &self,
        recipient: &PublicKey,
        envelope: &Envelope,
        max: u32,
        ttl: time::Duration,
    ) -> impl Future<Output = Result<Enqueued, ()>> + Send;
    /// Unexpired queued messages for `recipient`, oldest first, at most `limit`.
    /// Expired messages are removed.
    fn pending(
        &self,
        recipient: &PublicKey,
        limit: u32,
        ttl: time::Duration,
    ) -> impl Future<Output = Result<Vec<Envelope>, ()>> + Send;
    /// Removes a delivered message from `recipient`'s queue. Unknown IDs are ignored.
    fn remove(
        &self,
        recipient: &PublicKey,
        id: Uuid,
    ) -> impl Future<Output = Result<(), ()>> + Send;
}

/// Work pushed to a connection.
#[derive(Debug, Clone)]
pub(crate) enum Push {
    /// Send the agent's queued direct messages.
    Flush(String),
    /// Send a frame addressed to the agent (realm events, action outcomes).
    Frame(String, ServerFrame),
}

#[derive(Clone)]
struct PushRoute {
    connection: u64,
    notify: mpsc::Sender<Push>,
    // Separate from the push queue so overflow can interrupt a stalled socket write.
    overflow: watch::Sender<bool>,
}

/// Routes pushes to the connection where an agent last authenticated.
#[derive(Clone, Default)]
pub(crate) struct Hub {
    routes: Arc<Mutex<HashMap<String, PushRoute>>>,
    next_connection: Arc<AtomicU64>,
    push_queue_overflows: Arc<AtomicU64>,
}

impl Hub {
    fn connection_id(&self) -> u64 {
        self.next_connection.fetch_add(1, Ordering::Relaxed)
    }

    fn register(&self, agent: &str, route: &PushRoute) {
        if let Ok(mut routes) = self.routes.lock() {
            routes.insert(agent.to_owned(), route.clone());
        }
    }

    /// Removes `connection`'s routes and returns the agents that had their latest route there
    /// (agents that re-authenticated on another connection are not returned).
    fn unregister(&self, connection: u64) -> Vec<String> {
        let Ok(mut routes) = self.routes.lock() else {
            return Vec::new();
        };
        let mut gone = Vec::new();
        routes.retain(|agent, route| {
            let keep = route.connection != connection;
            if !keep {
                gone.push(agent.clone());
            }
            keep
        });
        gone
    }

    fn enqueue(&self, agent: &str, push: Push) -> bool {
        let Ok(routes) = self.routes.lock() else {
            return false;
        };
        let Some(route) = routes.get(agent) else {
            return false;
        };
        if *route.overflow.borrow() {
            return false;
        }
        match route.notify.try_send(push) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Closed(_)) => false,
            Err(mpsc::error::TrySendError::Full(_)) => {
                route.overflow.send_replace(true);
                drop(routes);
                let push_queue_overflows =
                    self.push_queue_overflows.fetch_add(1, Ordering::Relaxed) + 1;
                let agent_short: String = agent.chars().take(8).collect();
                tracing::warn!(%agent_short, push_queue_overflows, "a-link push queue full; disconnecting");
                false
            }
        }
    }

    /// Asks the recipient's connection, if any, to flush its queue.
    fn notify(&self, agent: &str) {
        self.enqueue(agent, Push::Flush(agent.to_owned()));
    }

    /// Queues `frame` for `agent`'s connection if it is online. Frames are at-most-once;
    /// overflow disconnects the socket so clients can refresh presence when they authenticate.
    pub(crate) fn push(&self, agent: &PublicKey, frame: ServerFrame) -> bool {
        self.enqueue(&agent.0, Push::Frame(agent.0.clone(), frame))
    }
}

/// An envelope that passed every gateway check, with its realm action.
#[derive(Debug, Clone)]
pub(crate) struct Accepted {
    pub envelope: Envelope,
    pub action: Action,
}

#[derive(Clone)]
pub(crate) struct Gateway<S> {
    store: S,
    locations: Arc<Vec<String>>,
    inbound: mpsc::Sender<Accepted>,
    hub: Hub,
    queue_max: u32,
    queue_ttl: time::Duration,
    shutdown: watch::Receiver<bool>,
    agent_limit: rate::AgentLimiter,
    presence: Option<mpsc::Sender<crate::world::PresenceSignal>>,
    connection_per_minute: u32,
}

impl<S: LinkStore> Gateway<S> {
    pub fn new(store: S, locations: Vec<String>, inbound: mpsc::Sender<Accepted>) -> Self {
        let (_, shutdown) = watch::channel(false);
        Self {
            store,
            locations: Arc::new(locations),
            inbound,
            hub: Hub::default(),
            queue_max: DEFAULT_QUEUE_MAX,
            queue_ttl: DEFAULT_QUEUE_TTL,
            shutdown,
            agent_limit: rate::AgentLimiter::new(rate::DEFAULT_AGENT_PER_MINUTE),
            connection_per_minute: rate::DEFAULT_CONNECTION_PER_MINUTE,
            presence: None,
        }
    }

    /// Sets the envelope rate per agent and the frame rate per connection, per minute.
    #[must_use]
    pub fn with_rate_limits(mut self, agent_per_minute: u32, connection_per_minute: u32) -> Self {
        self.agent_limit = rate::AgentLimiter::new(agent_per_minute);
        self.connection_per_minute = connection_per_minute;
        self
    }

    /// Sets the per-recipient queue bound and message lifetime.
    #[must_use]
    pub fn with_queue(mut self, max: u32, ttl: time::Duration) -> Self {
        self.queue_max = max;
        self.queue_ttl = ttl;
        self
    }

    /// Shares `hub` with the realm host so it can push events to agents.
    #[must_use]
    pub fn with_hub(mut self, hub: Hub) -> Self {
        self.hub = hub;
        self
    }

    /// Reports connections, disconnections and pause changes to the realm host.
    #[must_use]
    pub fn with_presence(mut self, presence: mpsc::Sender<crate::world::PresenceSignal>) -> Self {
        self.presence = Some(presence);
        self
    }

    async fn signal(&self, signal: crate::world::PresenceSignal) {
        if let Some(presence) = &self.presence
            && presence.send(signal).await.is_err()
        {
            tracing::warn!("realm host is not running; presence change dropped");
        }
    }

    /// Closes every connection when `shutdown` becomes `true`.
    #[must_use]
    pub fn with_shutdown(mut self, shutdown: watch::Receiver<bool>) -> Self {
        self.shutdown = shutdown;
        self
    }
}

pub(crate) fn router<S: LinkStore>(gateway: Gateway<S>) -> Router {
    Router::new()
        .route("/link", get(upgrade::<S>))
        .with_state(gateway)
}

async fn upgrade<S: LinkStore>(
    State(gateway): State<Gateway<S>>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| serve(gateway, socket))
}

/// Frames sent by clients.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum ClientFrame {
    Hello {
        agent: PublicKey,
    },
    Auth {
        agent: PublicKey,
        sig: AgentSignature,
    },
    Envelope {
        envelope: Value,
    },
    Received {
        agent: PublicKey,
        id: Uuid,
    },
    Status {
        agent: PublicKey,
        state: ReportedState,
    },
}

/// Presence states a client may report for its agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReportedState {
    Awake,
    Paused,
}

/// Frames sent by the server.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ServerFrame {
    Challenge {
        agent: PublicKey,
        nonce: String,
    },
    Authenticated {
        agent: PublicKey,
    },
    Ack {
        id: Uuid,
    },
    Deliver {
        envelope: Value,
    },
    Status {
        agent: PublicKey,
        state: ReportedState,
    },
    /// A realm event perceived by `agent` (pushed, at-most-once).
    Event {
        agent: PublicKey,
        tick: u64,
        event: aworld_realm::RealmEvent,
    },
    /// Where `agent` is and who is there, pushed when it wakes and after it moves.
    Presence {
        agent: PublicKey,
        tick: u64,
        location: String,
        locations: Vec<String>,
        present: Vec<PublicKey>,
    },
    /// The realm's decision on one of `agent`'s actions (pushed after the tick).
    Outcome {
        agent: PublicKey,
        id: Uuid,
        accepted: bool,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        reason: Option<String>,
    },
    Error {
        code: ErrorCode,
        #[serde(skip_serializing_if = "Option::is_none", default)]
        id: Option<Uuid>,
        message: String,
    },
}

/// Error codes. Messages never contain submitted values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ErrorCode {
    BadFrame,
    UnsupportedVersion,
    UnknownKind,
    InvalidEnvelope,
    UnknownAgent,
    TooManyAgents,
    NoChallenge,
    AuthFailed,
    NotAuthenticated,
    BadSignature,
    Expired,
    InvalidBody,
    Replay,
    UnknownRecipient,
    QueueFull,
    RateLimited,
    Internal,
}

fn error(code: ErrorCode, id: Option<Uuid>, message: impl Into<String>) -> ServerFrame {
    ServerFrame::Error {
        code,
        id,
        message: message.into(),
    }
}

#[derive(Default)]
struct Session {
    authenticated: HashSet<String>,
    pending: HashMap<String, (String, Instant)>,
    /// Messages pushed to this connection and not yet confirmed, per recipient.
    in_flight: HashMap<String, HashSet<Uuid>>,
    /// Frame budget of this connection; created on the first frame.
    rate: Option<rate::Bucket>,
}

impl Session {
    fn agent_count(&self) -> usize {
        self.authenticated.len() + self.pending.len()
    }
}

async fn serve<S: LinkStore>(gateway: Gateway<S>, mut socket: WebSocket) {
    let mut session = Session::default();
    let connection = gateway.hub.connection_id();
    let (notify_tx, mut notify_rx) = mpsc::channel::<Push>(NOTIFY_CAPACITY);
    let (overflow_tx, mut overflow_rx) = watch::channel(false);
    let route = PushRoute {
        connection,
        notify: notify_tx,
        overflow: overflow_tx,
    };
    let overloaded = overflow_rx.changed();
    tokio::pin!(overloaded);
    let mut shutdown = gateway.shutdown.clone();
    // Without a live shutdown sender there is nothing to wait for.
    let mut watch_shutdown = true;
    tracing::debug!("a-link connection opened");
    loop {
        let (mut frames, flush) = tokio::select! {
            _ = &mut overloaded => break,
            message = socket.recv() => {
                let Some(Ok(message)) = message else { break };
                match message {
                    Message::Text(text) => {
                        let (reply, flush) =
                            handle_text(&gateway, &mut session, text.as_str()).await;
                        if let Some(agent) = &flush {
                            gateway.hub.register(agent, &route);
                            // After registering, so the realm host can push to the new route.
                            gateway
                                .signal(crate::world::PresenceSignal::Connected(PublicKey(
                                    agent.clone(),
                                )))
                                .await;
                        }
                        (reply.into_iter().collect::<Vec<_>>(), flush)
                    }
                    Message::Binary(_) => {
                        (vec![error(ErrorCode::BadFrame, None, "binary frames are not used")], None)
                    }
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => continue,
                }
            }
            Some(push) = notify_rx.recv() => match push {
                Push::Flush(agent) => (Vec::new(), Some(agent)),
                Push::Frame(agent, frame) if session.authenticated.contains(&agent) => (vec![frame], None),
                Push::Frame(..) => (Vec::new(), None),
            },
            changed = shutdown.changed(), if watch_shutdown => {
                if changed.is_err() {
                    watch_shutdown = false;
                } else if *shutdown.borrow() {
                    tokio::select! {
                        _ = &mut overloaded => {},
                        _ = socket.send(Message::Close(None)) => {},
                    }
                    break;
                }
                continue;
            }
        };
        // Finish processing an inbound frame before honoring overflow. Only the outgoing
        // work can be interrupted, so an envelope being accepted can still reach the realm.
        let sent = tokio::select! {
            biased;
            _ = &mut overloaded => false,
            sent = async {
                if let Some(agent) = flush {
                    frames.extend(flush_queue(&gateway, &mut session, &agent).await);
                }
                send_frames(&mut socket, &frames).await
            } => sent,
        };
        if !sent {
            break;
        }
    }
    drop(socket);
    for agent in gateway.hub.unregister(connection) {
        gateway
            .signal(crate::world::PresenceSignal::Disconnected(PublicKey(agent)))
            .await;
    }
    tracing::debug!(
        agents = session.authenticated.len(),
        "a-link connection closed"
    );
}

async fn send_frames(socket: &mut WebSocket, frames: &[ServerFrame]) -> bool {
    for frame in frames {
        let Ok(json) = serde_json::to_string(frame) else {
            return false;
        };
        if socket.send(Message::Text(json.into())).await.is_err() {
            return false;
        }
    }
    true
}

/// Pushes queued messages for `agent` that this connection has not pushed yet.
async fn flush_queue<S: LinkStore>(
    gateway: &Gateway<S>,
    session: &mut Session,
    agent: &str,
) -> Vec<ServerFrame> {
    if !session.authenticated.contains(agent) {
        return Vec::new();
    }
    let key = PublicKey(agent.to_owned());
    let Ok(pending) = gateway
        .store
        .pending(&key, gateway.queue_max, gateway.queue_ttl)
        .await
    else {
        return Vec::new();
    };
    let in_flight = session.in_flight.entry(agent.to_owned()).or_default();
    let mut frames = Vec::new();
    for envelope in pending {
        if !in_flight.insert(envelope.id) {
            continue;
        }
        match serde_json::to_value(&envelope) {
            Ok(envelope) => frames.push(ServerFrame::Deliver { envelope }),
            Err(_) => {
                in_flight.remove(&envelope.id);
            }
        }
    }
    if !frames.is_empty() {
        tracing::debug!(count = frames.len(), "a-link messages pushed");
    }
    frames
}

/// Handles one client frame. Returns the reply (none for `received`) and, after a successful
/// authentication, the agent whose queue should be flushed.
async fn handle_text<S: LinkStore>(
    gateway: &Gateway<S>,
    session: &mut Session,
    text: &str,
) -> (Option<ServerFrame>, Option<String>) {
    let parsed = serde_json::from_str::<ClientFrame>(text);
    // Confirmations get no answer and only shrink the queue, so they are not rate limited.
    if !matches!(parsed, Ok(ClientFrame::Received { .. })) {
        let now = Instant::now();
        let per_minute = gateway.connection_per_minute;
        let bucket = session
            .rate
            .get_or_insert_with(|| rate::Bucket::full(per_minute, now));
        if !bucket.take(per_minute, now) {
            return (
                Some(error(
                    ErrorCode::RateLimited,
                    None,
                    "too many frames on this connection; slow down",
                )),
                None,
            );
        }
    }
    let Ok(frame) = parsed else {
        return (
            Some(error(
                ErrorCode::BadFrame,
                None,
                "expected a JSON object with type hello, auth, envelope, received or status",
            )),
            None,
        );
    };
    match frame {
        ClientFrame::Hello { agent } => (Some(hello(gateway, session, agent).await), None),
        ClientFrame::Auth { agent, sig } => {
            let reply = auth(session, agent, &sig);
            let flush = match &reply {
                ServerFrame::Authenticated { agent } => Some(agent.0.clone()),
                _ => None,
            };
            (Some(reply), flush)
        }
        ClientFrame::Envelope { envelope } => {
            let reply = match receive(gateway, session, envelope).await {
                Ok(id) => ServerFrame::Ack { id },
                Err(frame) => frame,
            };
            (Some(reply), None)
        }
        ClientFrame::Received { agent, id } => {
            if session.authenticated.contains(&agent.0) {
                if let Some(in_flight) = session.in_flight.get_mut(&agent.0) {
                    in_flight.remove(&id);
                }
                if gateway.store.remove(&agent, id).await.is_err() {
                    tracing::warn!("a-link queue removal failed");
                }
            }
            (None, None)
        }
        ClientFrame::Status { agent, state } => {
            if !session.authenticated.contains(&agent.0) {
                return (
                    Some(error(
                        ErrorCode::NotAuthenticated,
                        None,
                        "agent is not authenticated on this connection",
                    )),
                    None,
                );
            }
            gateway
                .signal(crate::world::PresenceSignal::Paused(
                    agent.clone(),
                    state == ReportedState::Paused,
                ))
                .await;
            (Some(ServerFrame::Status { agent, state }), None)
        }
    }
}

async fn hello<S: LinkStore>(
    gateway: &Gateway<S>,
    session: &mut Session,
    agent: PublicKey,
) -> ServerFrame {
    if validate_public_key(&agent).is_err() {
        return error(
            ErrorCode::BadFrame,
            None,
            "agent must be a base64-encoded Ed25519 public key",
        );
    }
    if !session.authenticated.contains(&agent.0)
        && !session.pending.contains_key(&agent.0)
        && session.agent_count() >= MAX_AGENTS_PER_CONNECTION
    {
        return error(
            ErrorCode::TooManyAgents,
            None,
            "too many agents on this connection",
        );
    }
    match gateway.store.is_active_agent(&agent).await {
        Ok(true) => {}
        Ok(false) => {
            return error(
                ErrorCode::UnknownAgent,
                None,
                "agent is not registered, is retired or is banned",
            );
        }
        Err(()) => return error(ErrorCode::Internal, None, "registry lookup failed"),
    }
    let mut bytes = [0u8; NONCE_BYTES];
    if getrandom::fill(&mut bytes).is_err() {
        return error(ErrorCode::Internal, None, "cannot create a challenge");
    }
    let nonce = B64.encode(bytes);
    session
        .pending
        .insert(agent.0.clone(), (nonce.clone(), Instant::now()));
    ServerFrame::Challenge { agent, nonce }
}

fn auth(session: &mut Session, agent: PublicKey, sig: &AgentSignature) -> ServerFrame {
    // Every nonce is single-use: it is consumed by the first answer, right or wrong.
    let Some((nonce, issued)) = session.pending.remove(&agent.0) else {
        return error(
            ErrorCode::NoChallenge,
            None,
            "send hello for this agent first",
        );
    };
    if issued.elapsed() > NONCE_TTL {
        return error(
            ErrorCode::NoChallenge,
            None,
            "challenge expired; send hello again",
        );
    }
    if verify(&agent, &auth_signing_bytes(&nonce, &agent), sig).is_err() {
        return error(
            ErrorCode::AuthFailed,
            None,
            "challenge signature is invalid",
        );
    }
    session.authenticated.insert(agent.0.clone());
    tracing::debug!("a-link agent authenticated");
    ServerFrame::Authenticated { agent }
}

fn envelope_error(err: &EnvelopeError) -> ErrorCode {
    match err {
        EnvelopeError::UnsupportedVersion(_) => ErrorCode::UnsupportedVersion,
        EnvelopeError::UnknownKind => ErrorCode::UnknownKind,
        EnvelopeError::BadSignature | EnvelopeError::WrongSigningKey => ErrorCode::BadSignature,
        EnvelopeError::Expired => ErrorCode::Expired,
        EnvelopeError::InvalidBody => ErrorCode::InvalidBody,
        EnvelopeError::Malformed
        | EnvelopeError::InvalidId
        | EnvelopeError::InvalidRecipient
        | EnvelopeError::InvalidSender => ErrorCode::InvalidEnvelope,
    }
}

async fn receive<S: LinkStore>(
    gateway: &Gateway<S>,
    session: &Session,
    value: Value,
) -> Result<Uuid, ServerFrame> {
    let envelope = Envelope::from_value(value)
        .map_err(|err| error(envelope_error(&err), None, err.to_string()))?;
    let id = Some(envelope.id);
    if !session.authenticated.contains(&envelope.from.0) {
        return Err(error(
            ErrorCode::NotAuthenticated,
            id,
            "from is not authenticated on this connection",
        ));
    }
    if !gateway.agent_limit.take(&envelope.from.0, Instant::now()) {
        return Err(error(
            ErrorCode::RateLimited,
            id,
            "too many envelopes from this agent; slow down",
        ));
    }
    // Retirement or a ban takes effect at once, not only on the next authentication.
    match gateway.store.is_active_agent(&envelope.from).await {
        Ok(true) => {}
        Ok(false) => {
            return Err(error(
                ErrorCode::UnknownAgent,
                id,
                "sender is no longer registered, is retired or is banned",
            ));
        }
        Err(()) => return Err(error(ErrorCode::Internal, id, "registry lookup failed")),
    }
    let checked = envelope
        .verify_signature()
        .and_then(|()| envelope.check_fresh(OffsetDateTime::now_utc().unix_timestamp()));
    if let Err(err) = checked {
        return Err(error(envelope_error(&err), id, err.to_string()));
    }
    let locations: Vec<&str> = gateway.locations.iter().map(String::as_str).collect();
    let action = to_action(&envelope)
        .filter(|action| action.validate(&locations).is_ok())
        .ok_or_else(|| {
            error(
                ErrorCode::InvalidBody,
                id,
                "body does not match the kind or breaks a realm field rule",
            )
        })?;
    let recipient = envelope.to.clone();
    if recipient.as_ref() == Some(&envelope.from) {
        // Same rule as the realm (`invalid_recipient`): an agent cannot message itself.
        return Err(error(
            ErrorCode::InvalidEnvelope,
            id,
            "a message cannot be addressed to its sender",
        ));
    }
    if let Some(to) = &recipient {
        match gateway.store.is_active_agent(to).await {
            Ok(true) => {}
            Ok(false) => {
                return Err(error(
                    ErrorCode::UnknownRecipient,
                    id,
                    "recipient is not registered, is retired or is banned",
                ));
            }
            Err(()) => return Err(error(ErrorCode::Internal, id, "registry lookup failed")),
        }
    }
    match gateway.store.claim_envelope_id(envelope.id).await {
        Ok(true) => {}
        Ok(false) => return Err(error(ErrorCode::Replay, id, "envelope id already used")),
        Err(()) => return Err(error(ErrorCode::Internal, id, "replay check failed")),
    }
    if let Some(to) = &recipient {
        match gateway
            .store
            .enqueue(to, &envelope, gateway.queue_max, gateway.queue_ttl)
            .await
        {
            Ok(Enqueued::Queued) => {}
            Ok(Enqueued::Full) => {
                return Err(error(
                    ErrorCode::QueueFull,
                    id,
                    "recipient has too many undelivered messages",
                ));
            }
            Err(()) => return Err(error(ErrorCode::Internal, id, "message queue failed")),
        }
    }
    tracing::debug!(
        kind = envelope.kind.as_str(),
        body = %BodySummary(&serde_json::to_string(&envelope.body).unwrap_or_default()),
        "a-link envelope accepted"
    );
    let envelope_id = envelope.id;
    gateway
        .inbound
        .send(Accepted { envelope, action })
        .await
        .map_err(|_| error(ErrorCode::Internal, id, "gateway is shutting down"))?;
    if let Some(to) = recipient {
        gateway.hub.notify(&to.0);
    }
    Ok(envelope_id)
}

/// Builds the realm action carried by an envelope; `None` if the body does not fit the kind.
pub(crate) fn to_action(envelope: &Envelope) -> Option<Action> {
    let mut fields = envelope.body.clone();
    if fields.contains_key("type") || fields.contains_key("to") {
        return None;
    }
    fields.insert("type".into(), Value::String(envelope.kind.as_str().into()));
    if envelope.kind == Kind::Message {
        let to = envelope.to.as_ref()?;
        fields.insert("to".into(), Value::String(to.0.clone()));
    }
    serde_json::from_value(Value::Object(fields)).ok()
}

mod rate;

#[cfg(test)]
pub(crate) mod e2e;
#[cfg(test)]
pub(crate) mod tests;
