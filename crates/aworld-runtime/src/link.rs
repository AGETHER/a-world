//! A-LINK v1 client (ARCHITECTURE §6, docs/protocol/A_LINK_V1.md).
//!
//! One WebSocket per app, shared by every local agent. The client authenticates each agent
//! with challenge–response, signs outgoing envelopes, verifies every delivered envelope itself
//! (the server cannot forge agent messages), confirms deliveries with `received`, drops
//! duplicates, and reconnects with exponential backoff after the connection drops.
//!
//! Delivery semantics: `send` reports the server's `ack` or error and is never retried by the
//! client (at-most-once). Direct messages are queued by the server and may be delivered more
//! than once after a reconnect. The client hands each delivery to a [`DeliveryStore`] and
//! confirms `received` only after the store has persisted it, so the server deletes its copy
//! only once the device holds one; a delivery the store cannot persist stays unconfirmed and is
//! pushed again on the next authentication. Redeliveries are recognised by envelope ID, in
//! memory within one process and by the store across restarts.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aworld_core::crypto::AgentSecretKey;
use aworld_core::envelope::{Envelope, EnvelopeError, Kind, UnsignedEnvelope, auth_signing_bytes};
use aworld_core::{BodySummary, PublicKey};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

use crate::agent_loop::IncomingMessage;

/// Remembered delivered envelope IDs for duplicate suppression.
const RECENT_IDS: usize = 4_096;
/// Capacity of the delivered-envelope channel.
const DELIVERED_CAPACITY: usize = 256;
/// Capacity of the command channel.
const COMMAND_CAPACITY: usize = 64;
/// Default maximum buffered messages per agent in an [`Inbox`].
pub const DEFAULT_INBOX_LIMIT: usize = 100;

/// Client settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkConfig {
    /// Server endpoint, e.g. `wss://realm.example/link` (or `ws://` for local development).
    pub url: String,
    /// First reconnect delay.
    pub min_backoff: Duration,
    /// Upper bound of the doubling reconnect delay.
    pub max_backoff: Duration,
    /// How long [`LinkClient::send`] waits for the server's answer.
    pub reply_timeout: Duration,
    /// How long [`LinkClient::send_action`] waits for the realm's decision after the ack
    /// (at least one tick).
    pub outcome_timeout: Duration,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            url: "ws://127.0.0.1:8080/link".into(),
            min_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(30),
            reply_timeout: Duration::from_secs(10),
            outcome_timeout: Duration::from_secs(60),
        }
    }
}

/// Connection state, observable with [`LinkClient::status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkStatus {
    /// Connecting, or waiting before the next attempt.
    Connecting,
    /// Connected and every agent's authentication has completed (successfully or not).
    Connected,
    /// The client was shut down.
    Stopped,
}

/// Failures of [`LinkClient::send`]. Messages contain no message text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LinkError {
    /// The client is not connected right now; nothing was sent.
    #[error("not connected to the realm server")]
    NotConnected,
    /// The sender is not one of this client's authenticated agents.
    #[error("agent is not authenticated on this connection")]
    NotAuthenticated,
    /// The server rejected the envelope.
    #[error("server rejected the envelope: {code}")]
    Rejected {
        /// Error code from the protocol (e.g. `queue_full`).
        code: String,
        /// Server explanation (never contains submitted values).
        message: String,
    },
    /// The server did not answer in time; the envelope may or may not have been accepted.
    #[error("no answer from the server in time")]
    Timeout,
    /// The connection closed before the server answered.
    #[error("connection closed before the server answered")]
    Closed,
    /// The envelope could not be built.
    #[error(transparent)]
    Envelope(#[from] EnvelopeError),
    /// The body is not one of the four realm actions or breaks a field rule (e.g. text
    /// longer than 1,000 characters). Nothing was sent.
    #[error("invalid action: {0}")]
    InvalidAction(String),
}

/// Checks that `kind`, `to` and `body` form one of the four realm actions with valid fields,
/// mirroring the server's check, so invalid speech never leaves the device.
pub fn check_outgoing(
    kind: Kind,
    to: Option<&PublicKey>,
    body: &Map<String, Value>,
) -> Result<(), LinkError> {
    let invalid = || LinkError::InvalidAction("body does not match the kind".into());
    if body.contains_key("type") || body.contains_key("to") {
        return Err(invalid());
    }
    let mut fields = body.clone();
    fields.insert("type".into(), Value::String(kind.as_str().into()));
    if kind == Kind::Message {
        fields.insert("to".into(), json!(to.ok_or_else(invalid)?));
    }
    let action: aworld_realm::Action =
        serde_json::from_value(Value::Object(fields)).map_err(|_| invalid())?;
    // The client does not know the realm's locations; the server checks the name.
    let locations: Vec<&str> = match &action {
        aworld_realm::Action::Move { location } => vec![location.as_str()],
        _ => Vec::new(),
    };
    action
        .validate(&locations)
        .map_err(|err| LinkError::InvalidAction(err.to_string()))
}

/// A verified envelope delivered to one of this client's agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivered {
    /// The local recipient.
    pub agent: PublicKey,
    /// The sender-signed envelope, already verified.
    pub envelope: Envelope,
}

impl Delivered {
    /// The direct message as agent-loop input, for `kind = message` envelopes.
    pub fn to_incoming(&self) -> Option<IncomingMessage> {
        if self.envelope.kind != Kind::Message {
            return None;
        }
        let text = self.envelope.body.get("text")?.as_str()?;
        Some(IncomingMessage {
            from: self.envelope.from.clone(),
            text: text.to_owned(),
            envelope_id: Some(self.envelope.id),
        })
    }

    /// The inbound history entry for a direct message, keyed by its envelope ID so a
    /// redelivered envelope maps to the same row. `None` for envelopes that are not messages.
    pub fn to_history_entry(
        &self,
        agent_id: aworld_core::soul::AgentId,
        at: OffsetDateTime,
    ) -> Option<crate::message_history::HistoryEntry> {
        use crate::message_history::{Direction, HistoryEntry, MessageKind};
        let message = self.to_incoming()?;
        Some(HistoryEntry {
            id: self.envelope.id,
            agent_id,
            direction: Direction::In,
            kind: MessageKind::Message,
            sender: message.from,
            recipient: Some(self.agent.clone()),
            location: None,
            text: message.text,
            at,
        })
    }
}

/// Future returned by [`DeliveryStore::persist`].
pub type PersistFuture<'a> = std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<crate::inbox::Persisted, crate::StoreError>>
            + Send
            + 'a,
    >,
>;

/// Durable storage the client writes each delivery to before it confirms `received`.
/// [`crate::inbox::MessageInbox`] is the runtime's implementation.
pub trait DeliveryStore: Send + Sync + 'static {
    /// Persists `delivered`. The client confirms the delivery only after `Ok`.
    fn persist<'a>(&'a self, delivered: &'a Delivered) -> PersistFuture<'a>;
}

/// Realm information pushed to one of this client's agents (at-most-once).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealmUpdate {
    /// A realm event the agent perceived.
    Event {
        /// The local agent that perceived it.
        agent: PublicKey,
        /// Realm tick of the event.
        tick: u64,
        /// What happened.
        event: aworld_realm::RealmEvent,
    },
    /// The agent's location and who else is there (on wake and after each move).
    Presence {
        /// The local agent.
        agent: PublicKey,
        /// Realm tick.
        tick: u64,
        /// Current location.
        location: String,
        /// Every location of the realm.
        locations: Vec<String>,
        /// Other agents present at `location`.
        present: Vec<PublicKey>,
    },
}

impl RealmUpdate {
    /// The local agent the update is for.
    pub fn agent(&self) -> &PublicKey {
        match self {
            Self::Event { agent, .. } | Self::Presence { agent, .. } => agent,
        }
    }
}

/// The realm's decision on an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionResult {
    /// Applied.
    Accepted,
    /// Rejected with a reason code (e.g. `already_there`); no state changed.
    Rejected(String),
}

/// Buffers delivered direct messages per agent until the agent's next step, where they become
/// [`crate::StepInput::messages`] and so part of the agent's perception.
#[derive(Debug, Clone)]
pub struct Inbox {
    messages: Arc<Mutex<HashMap<PublicKey, VecDeque<IncomingMessage>>>>,
    events: Arc<Mutex<HashMap<PublicKey, VecDeque<aworld_realm::RealmEvent>>>>,
    limit: usize,
}

impl Default for Inbox {
    fn default() -> Self {
        Self::with_limit(DEFAULT_INBOX_LIMIT)
    }
}

impl Inbox {
    /// An inbox keeping at most `limit` messages per agent (oldest are dropped first).
    pub fn with_limit(limit: usize) -> Self {
        Self {
            messages: Arc::default(),
            events: Arc::default(),
            limit: limit.max(1),
        }
    }

    /// Stores a delivered direct message. Returns `false` for envelopes that are not messages.
    pub fn push(&self, delivered: &Delivered) -> bool {
        let Some(message) = delivered.to_incoming() else {
            return false;
        };
        let Ok(mut messages) = self.messages.lock() else {
            return false;
        };
        let queue = messages.entry(delivered.agent.clone()).or_default();
        if queue.len() == self.limit {
            queue.pop_front();
            tracing::warn!("inbox full; dropped the oldest unread message");
        }
        queue.push_back(message);
        true
    }

    /// Removes and returns `agent`'s buffered messages, oldest first.
    pub fn take(&self, agent: &PublicKey) -> Vec<IncomingMessage> {
        self.messages
            .lock()
            .ok()
            .and_then(|mut messages| messages.remove(agent))
            .map(Vec::from)
            .unwrap_or_default()
    }

    /// Stores a realm event for its agent's next step ([`crate::StepInput::events`]).
    pub fn push_update(&self, update: &RealmUpdate) {
        let RealmUpdate::Event { agent, event, .. } = update else {
            return;
        };
        let Ok(mut events) = self.events.lock() else {
            return;
        };
        let queue = events.entry(agent.clone()).or_default();
        if queue.len() == self.limit {
            queue.pop_front();
        }
        queue.push_back(event.clone());
    }

    /// Removes and returns `agent`'s buffered realm events, oldest first.
    pub fn take_events(&self, agent: &PublicKey) -> Vec<aworld_realm::RealmEvent> {
        self.events
            .lock()
            .ok()
            .and_then(|mut events| events.remove(agent))
            .map(Vec::from)
            .unwrap_or_default()
    }
}

type OutcomeSender = oneshot::Sender<ActionResult>;

enum Command {
    Send {
        envelope: Envelope,
        reply: oneshot::Sender<Result<Uuid, LinkError>>,
        outcome: Option<OutcomeSender>,
    },
}

/// Handle to the background connection task. Dropping it stops the task.
#[derive(Debug)]
pub struct LinkClient {
    commands: mpsc::Sender<Command>,
    status: watch::Receiver<LinkStatus>,
    authenticated: watch::Receiver<BTreeSet<PublicKey>>,
    keys: Arc<BTreeMap<PublicKey, Arc<AgentSecretKey>>>,
    reply_timeout: Duration,
    outcome_timeout: Duration,
    realm_events: Mutex<Option<mpsc::Receiver<RealmUpdate>>>,
    task: JoinHandle<()>,
}

impl Drop for LinkClient {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Command")
    }
}

impl LinkClient {
    /// Starts the connection task for `agents` on the current Tokio runtime.
    ///
    /// Each verified delivery is persisted to `store` before the client confirms it. Newly
    /// stored direct messages are also announced on the returned receiver; the announcement is
    /// best effort (dropped while the receiver is full or closed), since the store holds them.
    pub fn start(
        config: LinkConfig,
        agents: Vec<Arc<AgentSecretKey>>,
        store: Arc<dyn DeliveryStore>,
    ) -> (Self, mpsc::Receiver<Delivered>) {
        let keys: Arc<BTreeMap<PublicKey, Arc<AgentSecretKey>>> = Arc::new(
            agents
                .into_iter()
                .map(|key| (key.public_key(), key))
                .collect(),
        );
        let (commands, command_rx) = mpsc::channel(COMMAND_CAPACITY);
        let (status_tx, status) = watch::channel(LinkStatus::Connecting);
        let (auth_tx, authenticated) = watch::channel(BTreeSet::new());
        let (delivered_tx, delivered) = mpsc::channel(DELIVERED_CAPACITY);
        let (updates_tx, updates) = mpsc::channel(DELIVERED_CAPACITY);
        let reply_timeout = config.reply_timeout;
        let outcome_timeout = config.outcome_timeout;
        let task = tokio::spawn(run(
            config,
            Arc::clone(&keys),
            command_rx,
            status_tx,
            auth_tx,
            Outputs {
                delivered: delivered_tx,
                updates: updates_tx,
                store,
            },
        ));
        (
            Self {
                commands,
                status,
                authenticated,
                keys,
                reply_timeout,
                outcome_timeout,
                realm_events: Mutex::new(Some(updates)),
                task,
            },
            delivered,
        )
    }

    /// Current and future connection states.
    pub fn status(&self) -> watch::Receiver<LinkStatus> {
        self.status.clone()
    }

    /// Agents authenticated on the current connection.
    pub fn authenticated(&self) -> watch::Receiver<BTreeSet<PublicKey>> {
        self.authenticated.clone()
    }

    /// Realm events perceived by this client's agents. Returns the receiver once.
    pub fn take_realm_events(&self) -> Option<mpsc::Receiver<RealmUpdate>> {
        self.realm_events.lock().ok()?.take()
    }

    /// Signs and sends one envelope from `from`, waiting for the server's `ack`.
    pub async fn send(
        &self,
        from: &PublicKey,
        kind: Kind,
        to: Option<PublicKey>,
        body: Map<String, Value>,
    ) -> Result<Uuid, LinkError> {
        self.send_inner(from, kind, to, body, None).await
    }

    /// Sends a realm action from `from` and waits for the realm's decision: the ack, then for
    /// `move`, `say` and `wait` the outcome pushed after the next tick. A `message` is accepted
    /// once acknowledged (it is queued for its recipient).
    pub async fn send_action(
        &self,
        from: &PublicKey,
        action: &aworld_realm::Action,
    ) -> Result<ActionResult, LinkError> {
        use aworld_realm::Action;
        let (kind, to, body) = match action {
            Action::Move { location } => (Kind::Move, None, json!({ "location": location })),
            Action::Say { text } => (Kind::Say, None, json!({ "text": text })),
            Action::Message { to, text } => {
                (Kind::Message, Some(to.clone()), json!({ "text": text }))
            }
            Action::Wait => (Kind::Wait, None, json!({})),
        };
        let body = body.as_object().cloned().unwrap_or_default();
        if kind == Kind::Message {
            self.send_inner(from, kind, to, body, None).await?;
            return Ok(ActionResult::Accepted);
        }
        let (outcome, decided) = oneshot::channel();
        self.send_inner(from, kind, to, body, Some(outcome)).await?;
        match tokio::time::timeout(self.outcome_timeout, decided).await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(_)) => Err(LinkError::Closed),
            Err(_) => Err(LinkError::Timeout),
        }
    }

    async fn send_inner(
        &self,
        from: &PublicKey,
        kind: Kind,
        to: Option<PublicKey>,
        body: Map<String, Value>,
        outcome: Option<OutcomeSender>,
    ) -> Result<Uuid, LinkError> {
        let key = self.keys.get(from).ok_or(LinkError::NotAuthenticated)?;
        check_outgoing(kind, to.as_ref(), &body)?;
        let envelope = UnsignedEnvelope {
            id: Uuid::now_v7(),
            from: from.clone(),
            to,
            kind,
            body,
            ts: OffsetDateTime::now_utc().unix_timestamp(),
        }
        .sign(key)?;
        let (reply, answer) = oneshot::channel();
        self.commands
            .send(Command::Send {
                envelope,
                reply,
                outcome,
            })
            .await
            .map_err(|_| LinkError::Closed)?;
        match tokio::time::timeout(self.reply_timeout, answer).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(LinkError::Closed),
            Err(_) => Err(LinkError::Timeout),
        }
    }

    /// Stops the connection task.
    pub fn shutdown(self) {
        self.task.abort();
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerFrame {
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
    Event {
        agent: PublicKey,
        tick: u64,
        event: aworld_realm::RealmEvent,
    },
    Presence {
        agent: PublicKey,
        tick: u64,
        location: String,
        locations: Vec<String>,
        present: Vec<PublicKey>,
    },
    Outcome {
        #[allow(dead_code)]
        agent: PublicKey,
        id: Uuid,
        accepted: bool,
        #[serde(default)]
        reason: Option<String>,
    },
    Error {
        code: String,
        #[serde(default)]
        id: Option<Uuid>,
        message: String,
    },
}

enum Expect {
    Hello(PublicKey),
    Auth(PublicKey),
    Envelope(Uuid, oneshot::Sender<Result<Uuid, LinkError>>),
}

/// Where a session hands what it receives.
struct Outputs {
    delivered: mpsc::Sender<Delivered>,
    updates: mpsc::Sender<RealmUpdate>,
    store: Arc<dyn DeliveryStore>,
}

enum SessionEnd {
    Disconnected,
    Shutdown,
}

struct RecentIds {
    order: VecDeque<Uuid>,
    set: HashSet<Uuid>,
}

impl RecentIds {
    fn new() -> Self {
        Self {
            order: VecDeque::new(),
            set: HashSet::new(),
        }
    }

    /// Whether `id` was seen recently.
    fn contains(&self, id: Uuid) -> bool {
        self.set.contains(&id)
    }

    /// Returns `true` the first time `id` is seen.
    fn insert(&mut self, id: Uuid) -> bool {
        if !self.set.insert(id) {
            return false;
        }
        self.order.push_back(id);
        if self.order.len() > RECENT_IDS
            && let Some(old) = self.order.pop_front()
        {
            self.set.remove(&old);
        }
        true
    }
}

async fn run(
    config: LinkConfig,
    keys: Arc<BTreeMap<PublicKey, Arc<AgentSecretKey>>>,
    mut commands: mpsc::Receiver<Command>,
    status: watch::Sender<LinkStatus>,
    authenticated: watch::Sender<BTreeSet<PublicKey>>,
    outputs: Outputs,
) {
    let mut backoff = config.min_backoff;
    let mut recent = RecentIds::new();
    loop {
        status.send_replace(LinkStatus::Connecting);
        authenticated.send_replace(BTreeSet::new());
        if let Ok((socket, _)) = tokio_tungstenite::connect_async(config.url.as_str()).await {
            tracing::debug!("a-link connected");
            backoff = config.min_backoff;
            let end = session(
                socket,
                &keys,
                &mut commands,
                &status,
                &authenticated,
                &outputs,
                &mut recent,
            )
            .await;
            if matches!(end, SessionEnd::Shutdown) {
                break;
            }
            tracing::info!("a-link connection lost; reconnecting");
            status.send_replace(LinkStatus::Connecting);
            authenticated.send_replace(BTreeSet::new());
        }
        // Wait before the next attempt; sends fail fast meanwhile (at-most-once).
        let sleep = tokio::time::sleep(backoff);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                () = &mut sleep => break,
                command = commands.recv() => match command {
                    Some(Command::Send { reply, .. }) => {
                        let _ = reply.send(Err(LinkError::NotConnected));
                    }
                    None => {
                        status.send_replace(LinkStatus::Stopped);
                        return;
                    }
                },
            }
        }
        backoff = (backoff * 2).min(config.max_backoff);
    }
    status.send_replace(LinkStatus::Stopped);
}

async fn session<S>(
    socket: tokio_tungstenite::WebSocketStream<S>,
    keys: &BTreeMap<PublicKey, Arc<AgentSecretKey>>,
    commands: &mut mpsc::Receiver<Command>,
    status: &watch::Sender<LinkStatus>,
    authenticated: &watch::Sender<BTreeSet<PublicKey>>,
    outputs: &Outputs,
    recent: &mut RecentIds,
) -> SessionEnd
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut sink, mut stream) = socket.split();
    let mut expected: VecDeque<Expect> = VecDeque::new();
    let mut authed: BTreeSet<PublicKey> = BTreeSet::new();
    let mut outcomes: HashMap<Uuid, OutcomeSender> = HashMap::new();
    let mut handshakes_left = keys.len();

    for agent in keys.keys() {
        if sink
            .send(json_message(&json!({"type": "hello", "agent": agent})))
            .await
            .is_err()
        {
            return SessionEnd::Disconnected;
        }
        expected.push_back(Expect::Hello(agent.clone()));
    }
    if handshakes_left == 0 {
        status.send_replace(LinkStatus::Connected);
    }

    let end = loop {
        tokio::select! {
            frame = stream.next() => {
                let text = match frame {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => continue,
                    _ => break SessionEnd::Disconnected,
                };
                let Ok(frame) = serde_json::from_str::<ServerFrame>(text.as_str()) else {
                    tracing::warn!("a-link: unreadable server frame");
                    break SessionEnd::Disconnected;
                };
                let frame = match frame {
                    ServerFrame::Event { agent, tick, event } => {
                        if authed.contains(&agent) {
                            // At-most-once: a full channel drops the event.
                            let _ = outputs.updates.try_send(RealmUpdate::Event { agent, tick, event });
                        }
                        continue;
                    }
                    ServerFrame::Presence { agent, tick, location, locations, present } => {
                        if authed.contains(&agent) {
                            let _ = outputs.updates.try_send(RealmUpdate::Presence {
                                agent,
                                tick,
                                location,
                                locations,
                                present,
                            });
                        }
                        continue;
                    }
                    ServerFrame::Outcome { id, accepted, reason, .. } => {
                        if let Some(waiting) = outcomes.remove(&id) {
                            let _ = waiting.send(if accepted {
                                ActionResult::Accepted
                            } else {
                                ActionResult::Rejected(reason.unwrap_or_default())
                            });
                        }
                        continue;
                    }
                    frame => frame,
                };
                if let ServerFrame::Deliver { envelope } = frame {
                    let Some(confirm) = accept_delivery(envelope, &authed, outputs, recent).await
                    else {
                        continue;
                    };
                    if sink.send(json_message(&confirm)).await.is_err() {
                        break SessionEnd::Disconnected;
                    }
                    continue;
                }
                let Some(expect) = expected.pop_front() else {
                    tracing::warn!("a-link: unexpected server frame");
                    break SessionEnd::Disconnected;
                };
                match (expect, frame) {
                    (Expect::Hello(agent), ServerFrame::Challenge { agent: challenged, nonce })
                        if agent == challenged =>
                    {
                        let Some(key) = keys.get(&agent) else { break SessionEnd::Disconnected };
                        let sig = key.sign(&auth_signing_bytes(&nonce, &agent));
                        let frame = json!({"type": "auth", "agent": agent, "sig": sig});
                        if sink.send(json_message(&frame)).await.is_err() {
                            break SessionEnd::Disconnected;
                        }
                        expected.push_back(Expect::Auth(agent));
                    }
                    (Expect::Auth(agent), ServerFrame::Authenticated { agent: confirmed })
                        if agent == confirmed =>
                    {
                        authed.insert(agent);
                        authenticated.send_replace(authed.clone());
                        handshakes_left = handshakes_left.saturating_sub(1);
                    }
                    (Expect::Hello(_) | Expect::Auth(_), ServerFrame::Error { code, .. }) => {
                        tracing::warn!(code = %code, "a-link: agent authentication failed");
                        handshakes_left = handshakes_left.saturating_sub(1);
                    }
                    (Expect::Envelope(id, reply), ServerFrame::Ack { id: acked }) if id == acked => {
                        let _ = reply.send(Ok(id));
                    }
                    (Expect::Envelope(sent, reply), ServerFrame::Error { code, message, id })
                        if id.is_none_or(|id| id == sent) => {
                        outcomes.remove(&sent);
                        let _ = reply.send(Err(LinkError::Rejected { code, message }));
                    }
                    (expect, _) => {
                        if let Expect::Envelope(_, reply) = expect {
                            let _ = reply.send(Err(LinkError::Closed));
                        }
                        tracing::warn!("a-link: server reply out of order");
                        break SessionEnd::Disconnected;
                    }
                }
                if handshakes_left == 0 && *status.borrow() != LinkStatus::Connected {
                    status.send_replace(LinkStatus::Connected);
                }
            }
            command = commands.recv() => {
                let Some(Command::Send { envelope, reply, outcome }) = command else {
                    let _ = sink.send(Message::Close(None)).await;
                    break SessionEnd::Shutdown;
                };
                if !authed.contains(&envelope.from) {
                    let _ = reply.send(Err(LinkError::NotAuthenticated));
                    continue;
                }
                tracing::debug!(
                    kind = envelope.kind.as_str(),
                    body = %BodySummary(&serde_json::to_string(&envelope.body).unwrap_or_default()),
                    "a-link sending envelope"
                );
                let id = envelope.id;
                if sink
                    .send(json_message(&json!({"type": "envelope", "envelope": envelope})))
                    .await
                    .is_err()
                {
                    let _ = reply.send(Err(LinkError::Closed));
                    break SessionEnd::Disconnected;
                }
                if let Some(outcome) = outcome {
                    outcomes.insert(id, outcome);
                }
                expected.push_back(Expect::Envelope(id, reply));
            }
        }
    };
    for expect in expected {
        if let Expect::Envelope(_, reply) = expect {
            let _ = reply.send(Err(LinkError::Closed));
        }
    }
    end
}

/// Verifies a pushed envelope, persists it and announces new messages. Returns the `received`
/// frame to send, or `None` when the envelope is invalid, not addressed to an authenticated
/// local agent, or could not be persisted (the server then keeps it and pushes it again).
async fn accept_delivery(
    value: Value,
    authed: &BTreeSet<PublicKey>,
    outputs: &Outputs,
    recent: &mut RecentIds,
) -> Option<Value> {
    let envelope = match Envelope::from_value(value) {
        Ok(envelope) => envelope,
        Err(_) => {
            tracing::warn!("a-link: dropped malformed delivery");
            return None;
        }
    };
    if envelope.verify_signature().is_err() {
        tracing::warn!("a-link: dropped delivery with an invalid signature");
        return None;
    }
    let agent = envelope.to.clone().filter(|to| authed.contains(to))?;
    let id = envelope.id;
    let confirm = json!({"type": "received", "agent": agent, "id": id});
    if recent.contains(id) {
        // Persisted earlier in this process; the confirmation was lost.
        return Some(confirm);
    }
    let delivered = Delivered { agent, envelope };
    match outputs.store.persist(&delivered).await {
        Ok(persisted) => {
            recent.insert(id);
            if persisted == crate::inbox::Persisted::New {
                // Best effort: the store holds the message whether or not anyone listens.
                let _ = outputs.delivered.try_send(delivered);
            }
            Some(confirm)
        }
        Err(err) => {
            tracing::error!(error = %err, "a-link: cannot persist delivery; not confirming it");
            None
        }
    }
}

fn json_message(value: &Value) -> Message {
    Message::Text(value.to_string().into())
}

/// [`crate::ActionSink`] that sends actions over A-LINK and reports the realm's decision.
pub struct LinkActionSink {
    client: Arc<LinkClient>,
    agents: HashMap<aworld_core::soul::AgentId, PublicKey>,
}

impl LinkActionSink {
    /// A sink for the given local agents (agent ID → public key) on `client`.
    pub fn new(
        client: Arc<LinkClient>,
        agents: impl IntoIterator<Item = (aworld_core::soul::AgentId, PublicKey)>,
    ) -> Self {
        Self {
            client,
            agents: agents.into_iter().collect(),
        }
    }
}

impl crate::ActionSink for LinkActionSink {
    fn dispatch(
        &self,
        agent_id: aworld_core::soul::AgentId,
        _tick: u64,
        action: aworld_realm::Action,
    ) -> crate::ActionFuture<'_> {
        Box::pin(async move {
            let from = self
                .agents
                .get(&agent_id)
                .ok_or_else(|| crate::ActionSinkError::new("agent has no A-LINK identity"))?;
            match self.client.send_action(from, &action).await {
                Ok(ActionResult::Accepted) => Ok(crate::ActionOutcome::Accepted { detail: None }),
                Ok(ActionResult::Rejected(reason)) => Ok(crate::ActionOutcome::Rejected { reason }),
                Err(LinkError::Rejected { code, .. }) => {
                    Ok(crate::ActionOutcome::Rejected { reason: code })
                }
                Err(err) => Err(crate::ActionSinkError::new(err.to_string())),
            }
        })
    }
}

#[cfg(test)]
mod tests;
