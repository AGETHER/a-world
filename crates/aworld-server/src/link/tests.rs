//! WebSocket integration tests for the A-LINK gateway with an in-memory store.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use aworld_core::envelope::{Kind, UnsignedEnvelope, auth_signing_bytes};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::*;

#[test]
fn full_push_queue_rejects_further_frames_on_the_same_connection() {
    let hub = Hub::default();
    let agent = key(1).public_key();
    let peer = key(2).public_key();
    let connection = hub.connection_id();
    let (tx, mut rx) = mpsc::channel(1);
    let (overflow, disconnect) = watch::channel(false);
    let route = PushRoute {
        connection,
        notify: tx,
        overflow,
    };
    hub.register(&agent.0, &route);
    hub.register(&peer.0, &route);
    let frame = ServerFrame::Status {
        agent: agent.clone(),
        state: ReportedState::Awake,
    };

    assert!(hub.push(&agent, frame.clone()));
    assert!(!hub.push(&agent, frame.clone()));
    assert!(*disconnect.borrow());
    assert!(rx.try_recv().is_ok());
    assert!(!hub.push(&agent, frame.clone()));
    hub.notify(&peer.0);
    assert!(rx.try_recv().is_err());
    assert_eq!(hub.push_queue_overflows.load(Ordering::Relaxed), 1);

    // Reauthentication wins over the old socket's disconnect cleanup.
    let (tx, mut rx) = mpsc::channel(1);
    let (overflow, disconnect) = watch::channel(false);
    hub.register(
        &agent.0,
        &PushRoute {
            connection: hub.connection_id(),
            notify: tx,
            overflow,
        },
    );
    assert_eq!(hub.unregister(connection), [peer.0]);
    assert!(hub.push(&agent, frame));
    assert!(rx.try_recv().is_ok());
    assert!(!*disconnect.borrow());
}

#[tokio::test]
async fn rejoining_sends_a_fresh_presence_snapshot_at_the_last_location() {
    use aworld_realm::{Locations, PresenceState};

    use crate::world::tests::MemoryWorldStore;
    use crate::world::{Host, PresenceRow, PresenceSignal, PresenceStore, start_host};

    let hub = Hub::default();
    let agent = key(1).public_key();
    let peer = key(2).public_key();
    let store = MemoryWorldStore::default();
    for (agent, state) in [
        (&agent, PresenceState::Asleep),
        (&peer, PresenceState::Awake),
    ] {
        store
            .save(&PresenceRow {
                agent: agent.clone(),
                location: Some("Library".into()),
                state,
            })
            .await
            .unwrap();
    }
    let (_actions, inbox) = mpsc::channel(1);
    let (_view, signals, _task) = start_host(
        store,
        Locations::default(),
        Duration::from_secs(60),
        Some(Host {
            tick_interval: Duration::from_secs(60),
            hub: hub.clone(),
            actions: inbox,
        }),
    )
    .await;
    let (notify, mut rx) = mpsc::channel(NOTIFY_CAPACITY);
    let (overflow, _disconnect) = watch::channel(false);
    hub.register(
        &agent.0,
        &PushRoute {
            connection: hub.connection_id(),
            notify,
            overflow,
        },
    );
    signals
        .send(PresenceSignal::Connected(agent.clone()))
        .await
        .unwrap();

    let (location, present) = tokio::time::timeout(LONG, async {
        while let Some(push) = rx.recv().await {
            if let Push::Frame(
                _,
                ServerFrame::Presence {
                    location, present, ..
                },
            ) = push
            {
                return (location, present);
            }
        }
        panic!("presence channel closed before the snapshot");
    })
    .await
    .unwrap();
    assert_eq!(location, "Library");
    assert_eq!(present, [peer]);
}

#[derive(Clone)]
pub(crate) struct MemoryStore {
    pub(crate) active: Arc<Mutex<HashSet<String>>>,
    seen: Arc<Mutex<HashSet<Uuid>>>,
    queue: Arc<Mutex<Vec<(String, Envelope, OffsetDateTime)>>>,
    clock: Arc<Mutex<OffsetDateTime>>,
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self {
            active: Arc::default(),
            seen: Arc::default(),
            queue: Arc::default(),
            clock: Arc::new(Mutex::new(OffsetDateTime::now_utc())),
        }
    }
}

impl MemoryStore {
    fn now(&self) -> OffsetDateTime {
        *self.clock.lock().unwrap()
    }

    fn expire(&self, ttl: time::Duration) {
        let now = self.now();
        self.queue
            .lock()
            .unwrap()
            .retain(|(_, _, at)| *at > now - ttl);
    }

    pub(crate) fn queued(&self) -> usize {
        self.queue.lock().unwrap().len()
    }
}

impl LinkStore for MemoryStore {
    async fn is_active_agent(&self, key: &PublicKey) -> Result<bool, ()> {
        Ok(self.active.lock().map_err(|_| ())?.contains(&key.0))
    }

    async fn claim_envelope_id(&self, id: Uuid) -> Result<bool, ()> {
        Ok(self.seen.lock().map_err(|_| ())?.insert(id))
    }

    async fn enqueue(
        &self,
        recipient: &PublicKey,
        envelope: &Envelope,
        max: u32,
        ttl: time::Duration,
    ) -> Result<Enqueued, ()> {
        self.expire(ttl);
        let now = self.now();
        let mut queue = self.queue.lock().map_err(|_| ())?;
        if queue.iter().filter(|(to, _, _)| *to == recipient.0).count() >= max as usize {
            return Ok(Enqueued::Full);
        }
        queue.push((recipient.0.clone(), envelope.clone(), now));
        Ok(Enqueued::Queued)
    }

    async fn pending(
        &self,
        recipient: &PublicKey,
        limit: u32,
        ttl: time::Duration,
    ) -> Result<Vec<Envelope>, ()> {
        self.expire(ttl);
        Ok(self
            .queue
            .lock()
            .map_err(|_| ())?
            .iter()
            .filter(|(to, _, _)| *to == recipient.0)
            .take(limit as usize)
            .map(|(_, envelope, _)| envelope.clone())
            .collect())
    }

    async fn remove(&self, recipient: &PublicKey, id: Uuid) -> Result<(), ()> {
        self.queue
            .lock()
            .map_err(|_| ())?
            .retain(|(to, envelope, _)| !(*to == recipient.0 && envelope.id == id));
        Ok(())
    }
}

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Harness {
    addr: SocketAddr,
    accepted: mpsc::Receiver<Accepted>,
    store: MemoryStore,
    stop: watch::Sender<bool>,
}

fn key(seed: u8) -> AgentSecretKey {
    AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN])
}

async fn start(registered: &[&AgentSecretKey]) -> Harness {
    start_with_queue(registered, DEFAULT_QUEUE_MAX).await
}

async fn start_with_queue(registered: &[&AgentSecretKey], queue_max: u32) -> Harness {
    start_with(registered, queue_max, 1_000, 1_000).await
}

async fn start_with(
    registered: &[&AgentSecretKey],
    queue_max: u32,
    agent_per_minute: u32,
    connection_per_minute: u32,
) -> Harness {
    let store = MemoryStore::default();
    for k in registered {
        store.active.lock().unwrap().insert(k.public_key().0);
    }
    let (tx, accepted) = mpsc::channel(64);
    let (stop, stopped) = watch::channel(false);
    let gateway = Gateway::new(store.clone(), vec!["Plaza".into(), "Library".into()], tx)
        .with_queue(queue_max, DEFAULT_QUEUE_TTL)
        .with_rate_limits(agent_per_minute, connection_per_minute)
        .with_shutdown(stopped);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(gateway)).await });
    Harness {
        addr,
        accepted,
        store,
        stop,
    }
}

async fn connect(addr: SocketAddr) -> Client {
    tokio_tungstenite::connect_async(format!("ws://{addr}/link"))
        .await
        .unwrap()
        .0
}

async fn send(client: &mut Client, frame: Value) -> ServerFrame {
    client
        .send(WsMessage::Text(frame.to_string().into()))
        .await
        .unwrap();
    loop {
        match client.next().await.unwrap().unwrap() {
            WsMessage::Text(text) => return serde_json::from_str(text.as_str()).unwrap(),
            WsMessage::Ping(_) | WsMessage::Pong(_) => {}
            other => panic!("unexpected frame {other:?}"),
        }
    }
}

fn code(frame: &ServerFrame) -> Option<ErrorCode> {
    match frame {
        ServerFrame::Error { code, .. } => Some(*code),
        _ => None,
    }
}

async fn authenticate(client: &mut Client, agent: &AgentSecretKey) {
    let public = agent.public_key();
    let ServerFrame::Challenge { nonce, .. } =
        send(client, json!({"type": "hello", "agent": public})).await
    else {
        panic!("expected a challenge");
    };
    let sig = agent.sign(&auth_signing_bytes(&nonce, &public));
    let reply = send(client, json!({"type": "auth", "agent": public, "sig": sig})).await;
    assert_eq!(reply, ServerFrame::Authenticated { agent: public });
}

fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

fn say(from: &AgentSecretKey, text: &str, ts: i64) -> Envelope {
    UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: from.public_key(),
        to: None,
        kind: Kind::Say,
        body: json!({"text": text})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ts,
    }
    .sign(from)
    .unwrap()
}

fn frame(envelope: &Envelope) -> Value {
    json!({"type": "envelope", "envelope": envelope})
}

#[tokio::test]
async fn auth_success_then_envelope_is_accepted_and_forwarded() {
    let ada = key(1);
    let mira = key(2);
    let mut h = start(&[&ada, &mira]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;

    let envelope = say(&ada, "Hello, Plaza!", now());
    assert_eq!(
        send(&mut client, frame(&envelope)).await,
        ServerFrame::Ack { id: envelope.id }
    );
    let accepted = h.accepted.recv().await.unwrap();
    assert_eq!(accepted.envelope, envelope);
    assert_eq!(
        accepted.action,
        Action::Say {
            text: "Hello, Plaza!".into()
        }
    );

    let direct = UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: ada.public_key(),
        to: Some(mira.public_key()),
        kind: Kind::Message,
        body: json!({"text": "Hi, Mira"})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ts: now(),
    }
    .sign(&ada)
    .unwrap();
    assert_eq!(
        send(&mut client, frame(&direct)).await,
        ServerFrame::Ack { id: direct.id }
    );
    assert!(matches!(
        h.accepted.recv().await.unwrap().action,
        Action::Message { .. }
    ));
}

#[tokio::test]
async fn several_agents_share_one_connection() {
    let ada = key(1);
    let mira = key(2);
    let h = start(&[&ada, &mira]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    authenticate(&mut client, &mira).await;
    let envelope = say(&mira, "Hi", now());
    assert_eq!(
        send(&mut client, frame(&envelope)).await,
        ServerFrame::Ack { id: envelope.id }
    );
}

#[tokio::test]
async fn nonce_is_single_use() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    let public = ada.public_key();
    let ServerFrame::Challenge { nonce, .. } =
        send(&mut client, json!({"type": "hello", "agent": public})).await
    else {
        panic!("expected a challenge");
    };
    let sig = ada.sign(&auth_signing_bytes(&nonce, &public));
    let auth = json!({"type": "auth", "agent": public, "sig": sig});
    assert!(matches!(
        send(&mut client, auth.clone()).await,
        ServerFrame::Authenticated { .. }
    ));
    // Replaying the same answer, on this or another connection, fails.
    assert_eq!(
        code(&send(&mut client, auth.clone()).await),
        Some(ErrorCode::NoChallenge)
    );
    let mut other = connect(h.addr).await;
    assert_eq!(
        code(&send(&mut other, auth).await),
        Some(ErrorCode::NoChallenge)
    );
}

#[tokio::test]
async fn failed_answer_consumes_the_nonce() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    let public = ada.public_key();
    let ServerFrame::Challenge { nonce, .. } =
        send(&mut client, json!({"type": "hello", "agent": public})).await
    else {
        panic!("expected a challenge");
    };
    let wrong = key(9).sign(&auth_signing_bytes(&nonce, &public));
    let right = ada.sign(&auth_signing_bytes(&nonce, &public));
    assert_eq!(
        code(
            &send(
                &mut client,
                json!({"type": "auth", "agent": public, "sig": wrong})
            )
            .await
        ),
        Some(ErrorCode::AuthFailed)
    );
    assert_eq!(
        code(
            &send(
                &mut client,
                json!({"type": "auth", "agent": public, "sig": right})
            )
            .await
        ),
        Some(ErrorCode::NoChallenge)
    );
}

#[tokio::test]
async fn unregistered_agent_gets_no_challenge() {
    let h = start(&[]).await;
    let mut client = connect(h.addr).await;
    let reply = send(
        &mut client,
        json!({"type": "hello", "agent": key(1).public_key()}),
    )
    .await;
    assert_eq!(code(&reply), Some(ErrorCode::UnknownAgent));
}

#[tokio::test]
async fn envelope_before_auth_is_rejected() {
    let ada = key(1);
    let mut h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    let reply = send(&mut client, frame(&say(&ada, "hi", now()))).await;
    assert_eq!(code(&reply), Some(ErrorCode::NotAuthenticated));
    assert!(h.accepted.try_recv().is_err());
}

#[tokio::test]
async fn client_cannot_send_as_another_agent() {
    let ada = key(1);
    let mira = key(2);
    let mut h = start(&[&ada, &mira]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;

    // A validly signed envelope from an agent not authenticated on this connection.
    let reply = send(&mut client, frame(&say(&mira, "I am Mira", now()))).await;
    assert_eq!(code(&reply), Some(ErrorCode::NotAuthenticated));

    // An envelope claiming to be from Ada but signed with another key.
    let mut forged = say(&ada, "I am Ada", now());
    forged.sig = mira.sign(&forged.unsigned().signing_bytes().unwrap());
    assert_eq!(
        code(&send(&mut client, frame(&forged)).await),
        Some(ErrorCode::BadSignature)
    );
    assert!(h.accepted.try_recv().is_err());
}

#[tokio::test]
async fn tampered_envelope_is_rejected() {
    let ada = key(1);
    let mut h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    let mut wire = serde_json::to_value(say(&ada, "original", now())).unwrap();
    wire["body"]["text"] = json!("tampered");
    let reply = send(&mut client, json!({"type": "envelope", "envelope": wire})).await;
    assert_eq!(code(&reply), Some(ErrorCode::BadSignature));
    assert!(h.accepted.try_recv().is_err());
}

#[tokio::test]
async fn replayed_envelope_is_rejected() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    let envelope = say(&ada, "once", now());
    assert!(matches!(
        send(&mut client, frame(&envelope)).await,
        ServerFrame::Ack { .. }
    ));
    assert_eq!(
        code(&send(&mut client, frame(&envelope)).await),
        Some(ErrorCode::Replay)
    );

    // The same envelope on a fresh, authenticated connection is still a replay.
    let mut other = connect(h.addr).await;
    authenticate(&mut other, &ada).await;
    assert_eq!(
        code(&send(&mut other, frame(&envelope)).await),
        Some(ErrorCode::Replay)
    );
}

#[tokio::test]
async fn expired_and_future_envelopes_are_rejected() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    for ts in [now() - 120, now() + 120] {
        let reply = send(&mut client, frame(&say(&ada, "late", ts))).await;
        assert_eq!(code(&reply), Some(ErrorCode::Expired));
    }
}

#[tokio::test]
async fn unsupported_version_gets_a_clear_error() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    let mut wire = serde_json::to_value(say(&ada, "hi", now())).unwrap();
    wire["v"] = json!(2);
    let reply = send(&mut client, json!({"type": "envelope", "envelope": wire})).await;
    let ServerFrame::Error { code, message, .. } = reply else {
        panic!("expected an error");
    };
    assert_eq!(code, ErrorCode::UnsupportedVersion);
    assert!(message.contains("version 2"), "{message}");
}

#[tokio::test]
async fn body_must_match_kind_and_realm_rules() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    let bodies = [
        (Kind::Say, json!({"text": "   "})),
        (Kind::Say, json!({"text": "x".repeat(1_001)})),
        (Kind::Say, json!({"words": "hi"})),
        (Kind::Move, json!({"location": "Moon"})),
        (Kind::Wait, json!({"x": 1})),
    ];
    for (kind, body) in bodies {
        let envelope = UnsignedEnvelope {
            id: Uuid::now_v7(),
            from: ada.public_key(),
            to: None,
            kind,
            body: body.as_object().cloned().unwrap_or_default(),
            ts: now(),
        }
        .sign(&ada)
        .unwrap();
        let reply = send(&mut client, frame(&envelope)).await;
        assert_eq!(code(&reply), Some(ErrorCode::InvalidBody), "{kind:?}");
    }
}

#[tokio::test]
async fn malformed_frames_do_not_close_the_connection() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    assert_eq!(
        code(&send(&mut client, json!({"type": "shout"})).await),
        Some(ErrorCode::BadFrame)
    );
    assert_eq!(
        code(&send(&mut client, json!({"type": "hello", "agent": "nope"})).await),
        Some(ErrorCode::BadFrame)
    );
    authenticate(&mut client, &ada).await;
}

#[tokio::test]
async fn agents_per_connection_are_bounded() {
    let keys: Vec<AgentSecretKey> = (1..=(MAX_AGENTS_PER_CONNECTION as u8 + 1))
        .map(key)
        .collect();
    let refs: Vec<&AgentSecretKey> = keys.iter().collect();
    let h = start(&refs).await;
    let mut client = connect(h.addr).await;
    for k in &keys[..MAX_AGENTS_PER_CONNECTION] {
        authenticate(&mut client, k).await;
    }
    let reply = send(
        &mut client,
        json!({"type": "hello", "agent": keys[MAX_AGENTS_PER_CONNECTION].public_key()}),
    )
    .await;
    assert_eq!(code(&reply), Some(ErrorCode::TooManyAgents));
}

#[test]
fn error_frames_serialize_with_snake_case_codes() {
    let frame = error(ErrorCode::NotAuthenticated, None, "m");
    assert_eq!(
        serde_json::to_value(&frame).unwrap(),
        json!({"type": "error", "code": "not_authenticated", "message": "m"})
    );
}

fn message(from: &AgentSecretKey, to: &AgentSecretKey, text: &str) -> Envelope {
    UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: from.public_key(),
        to: Some(to.public_key()),
        kind: Kind::Message,
        body: json!({"text": text})
            .as_object()
            .cloned()
            .unwrap_or_default(),
        ts: now(),
    }
    .sign(from)
    .unwrap()
}

/// Reads the next server frame, failing after `timeout`.
async fn next_frame(client: &mut Client, timeout: std::time::Duration) -> Option<ServerFrame> {
    let read = async {
        loop {
            match client.next().await? {
                Ok(WsMessage::Text(text)) => return serde_json::from_str(text.as_str()).ok(),
                Ok(WsMessage::Ping(_) | WsMessage::Pong(_)) => {}
                _ => return None,
            }
        }
    };
    tokio::time::timeout(timeout, read).await.ok().flatten()
}

fn delivered_text(frame: &ServerFrame) -> Option<(Uuid, String)> {
    let ServerFrame::Deliver { envelope } = frame else {
        return None;
    };
    let envelope = Envelope::from_value(envelope.clone()).ok()?;
    envelope.verify_signature().ok()?;
    Some((envelope.id, envelope.body.get("text")?.as_str()?.to_owned()))
}

async fn confirm(client: &mut Client, agent: &AgentSecretKey, id: Uuid) {
    let frame = json!({"type": "received", "agent": agent.public_key(), "id": id});
    client
        .send(WsMessage::Text(frame.to_string().into()))
        .await
        .unwrap();
}

const SHORT: std::time::Duration = std::time::Duration::from_millis(300);
const LONG: std::time::Duration = std::time::Duration::from_secs(5);

#[tokio::test]
async fn message_to_online_agent_is_pushed_quickly() {
    let ada = key(1);
    let mira = key(2);
    let h = start(&[&ada, &mira]).await;
    let mut sender = connect(h.addr).await;
    let mut receiver = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    authenticate(&mut receiver, &mira).await;

    let started = std::time::Instant::now();
    let envelope = message(&ada, &mira, "Hello, Mira");
    assert_eq!(
        send(&mut sender, frame(&envelope)).await,
        ServerFrame::Ack { id: envelope.id }
    );
    let pushed = next_frame(&mut receiver, LONG).await.unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(
        delivered_text(&pushed),
        Some((envelope.id, "Hello, Mira".to_owned()))
    );
    confirm(&mut receiver, &mira, envelope.id).await;
    // The confirmation is processed before the next frame from the same client.
    authenticate(&mut receiver, &mira).await;
    assert_eq!(h.store.queued(), 0);
}

#[tokio::test]
async fn messages_to_a_sleeping_agent_are_delivered_on_wake_in_order() {
    let ada = key(1);
    let mira = key(2);
    let h = start(&[&ada, &mira]).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    let mut ids = Vec::new();
    for text in ["one", "two", "three"] {
        let envelope = message(&ada, &mira, text);
        ids.push(envelope.id);
        assert!(matches!(
            send(&mut sender, frame(&envelope)).await,
            ServerFrame::Ack { .. }
        ));
    }
    assert_eq!(h.store.queued(), 3);

    let mut receiver = connect(h.addr).await;
    authenticate(&mut receiver, &mira).await;
    let mut texts = Vec::new();
    for _ in 0..3 {
        let (id, text) = delivered_text(&next_frame(&mut receiver, LONG).await.unwrap()).unwrap();
        texts.push(text);
        confirm(&mut receiver, &mira, id).await;
    }
    assert_eq!(texts, ["one", "two", "three"]);
    assert!(next_frame(&mut receiver, SHORT).await.is_none());
}

#[tokio::test]
async fn unconfirmed_messages_are_delivered_again_after_reconnect() {
    let ada = key(1);
    let mira = key(2);
    let h = start(&[&ada, &mira]).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    let envelope = message(&ada, &mira, "are you there?");
    send(&mut sender, frame(&envelope)).await;

    let mut first = connect(h.addr).await;
    authenticate(&mut first, &mira).await;
    assert!(delivered_text(&next_frame(&mut first, LONG).await.unwrap()).is_some());
    drop(first);

    let mut second = connect(h.addr).await;
    authenticate(&mut second, &mira).await;
    let (id, _) = delivered_text(&next_frame(&mut second, LONG).await.unwrap()).unwrap();
    assert_eq!(id, envelope.id);
}

#[tokio::test]
async fn queue_is_bounded_per_recipient() {
    let ada = key(1);
    let mira = key(2);
    let h = start_with_queue(&[&ada, &mira], 2).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    for _ in 0..2 {
        assert!(matches!(
            send(&mut sender, frame(&message(&ada, &mira, "hi"))).await,
            ServerFrame::Ack { .. }
        ));
    }
    let reply = send(&mut sender, frame(&message(&ada, &mira, "one too many"))).await;
    assert_eq!(code(&reply), Some(ErrorCode::QueueFull));
    assert_eq!(h.store.queued(), 2);
}

#[tokio::test]
async fn expired_messages_are_dropped() {
    let ada = key(1);
    let mira = key(2);
    let h = start(&[&ada, &mira]).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    send(&mut sender, frame(&message(&ada, &mira, "old news"))).await;
    *h.store.clock.lock().unwrap() += DEFAULT_QUEUE_TTL + time::Duration::seconds(1);

    let mut receiver = connect(h.addr).await;
    authenticate(&mut receiver, &mira).await;
    assert!(next_frame(&mut receiver, SHORT).await.is_none());
    assert_eq!(h.store.queued(), 0);
}

#[tokio::test]
async fn message_to_unknown_recipient_is_rejected() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    let reply = send(&mut sender, frame(&message(&ada, &key(7), "hello?"))).await;
    assert_eq!(code(&reply), Some(ErrorCode::UnknownRecipient));
    assert_eq!(h.store.queued(), 0);
}

#[tokio::test]
async fn message_to_self_is_rejected() {
    let ada = key(1);
    let mut h = start(&[&ada]).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    let reply = send(&mut sender, frame(&message(&ada, &ada, "note to self"))).await;
    assert_eq!(code(&reply), Some(ErrorCode::InvalidEnvelope));
    assert_eq!(h.store.queued(), 0);
    assert!(h.accepted.try_recv().is_err());
}

#[tokio::test]
async fn confirmations_for_other_agents_are_ignored() {
    let ada = key(1);
    let mira = key(2);
    let h = start(&[&ada, &mira]).await;
    let mut sender = connect(h.addr).await;
    authenticate(&mut sender, &ada).await;
    let envelope = message(&ada, &mira, "private");
    send(&mut sender, frame(&envelope)).await;
    // Ada is not Mira: her confirmation must not remove Mira's message.
    confirm(&mut sender, &mira, envelope.id).await;
    authenticate(&mut sender, &ada).await;
    assert_eq!(h.store.queued(), 1);
}

#[tokio::test]
async fn shutdown_closes_connections() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    h.stop.send(true).unwrap();
    let closed = tokio::time::timeout(LONG, async {
        loop {
            match client.next().await {
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => return,
                _ => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok());
}

#[tokio::test]
async fn flooding_agent_is_throttled_while_others_are_not() {
    let ada = key(1);
    let mira = key(2);
    let h = start_with(&[&ada, &mira], DEFAULT_QUEUE_MAX, 5, 1_000).await;
    let mut flooder = connect(h.addr).await;
    let mut neighbour = connect(h.addr).await;
    authenticate(&mut flooder, &ada).await;
    authenticate(&mut neighbour, &mira).await;

    let mut limited = 0;
    for i in 0..20 {
        let reply = send(&mut flooder, frame(&say(&ada, &format!("spam {i}"), now()))).await;
        if code(&reply) == Some(ErrorCode::RateLimited) {
            limited += 1;
        }
    }
    assert_eq!(limited, 15, "a burst of 5 passes, the rest is throttled");

    // Another agent on another connection is unaffected.
    for i in 0..5 {
        let envelope = say(&mira, &format!("hello {i}"), now());
        assert_eq!(
            send(&mut neighbour, frame(&envelope)).await,
            ServerFrame::Ack { id: envelope.id }
        );
    }
    // The throttled agent cannot dodge the limit by opening a new connection.
    let mut second = connect(h.addr).await;
    authenticate(&mut second, &ada).await;
    let reply = send(&mut second, frame(&say(&ada, "again", now()))).await;
    assert_eq!(code(&reply), Some(ErrorCode::RateLimited));
}

#[tokio::test]
async fn flooding_connection_is_throttled() {
    let ada = key(1);
    let h = start_with(&[&ada], DEFAULT_QUEUE_MAX, 1_000, 4).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await; // hello + auth: 2 of 4 frames
    for _ in 0..2 {
        assert_eq!(
            code(&send(&mut client, json!({"type": "nope"})).await),
            Some(ErrorCode::BadFrame)
        );
    }
    assert_eq!(
        code(&send(&mut client, json!({"type": "nope"})).await),
        Some(ErrorCode::RateLimited)
    );
    let mut other = connect(h.addr).await;
    authenticate(&mut other, &ada).await;
}

#[tokio::test]
async fn oversized_text_is_rejected_by_the_server() {
    let ada = key(1);
    let h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    let reply = send(&mut client, frame(&say(&ada, &"x".repeat(1_001), now()))).await;
    assert_eq!(code(&reply), Some(ErrorCode::InvalidBody));
    let reply = send(&mut client, frame(&say(&ada, &"x".repeat(1_000), now()))).await;
    assert!(matches!(reply, ServerFrame::Ack { .. }));
}

#[tokio::test]
async fn gateway_reports_presence_changes() {
    use crate::world::PresenceSignal;

    let ada = key(1);
    let store = MemoryStore::default();
    store.active.lock().unwrap().insert(ada.public_key().0);
    let (tx, _accepted) = mpsc::channel(16);
    let (presence_tx, mut presence) = mpsc::channel(16);
    let gateway = Gateway::new(store, vec!["Plaza".into()], tx).with_presence(presence_tx);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(gateway)).await });

    let mut client = connect(addr).await;
    let status = json!({"type": "status", "agent": ada.public_key(), "state": "paused"});
    // Status before authentication is refused.
    assert_eq!(
        code(&send(&mut client, status.clone()).await),
        Some(ErrorCode::NotAuthenticated)
    );
    authenticate(&mut client, &ada).await;
    assert_eq!(
        presence.recv().await,
        Some(PresenceSignal::Connected(ada.public_key()))
    );
    assert_eq!(
        send(&mut client, status).await,
        ServerFrame::Status {
            agent: ada.public_key(),
            state: ReportedState::Paused
        }
    );
    assert_eq!(
        presence.recv().await,
        Some(PresenceSignal::Paused(ada.public_key(), true))
    );

    // A second connection takes over; closing the first one reports nothing.
    let mut second = connect(addr).await;
    authenticate(&mut second, &ada).await;
    assert_eq!(
        presence.recv().await,
        Some(PresenceSignal::Connected(ada.public_key()))
    );
    drop(client);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(presence.try_recv().is_err());
    drop(second);
    assert_eq!(
        tokio::time::timeout(LONG, presence.recv()).await.unwrap(),
        Some(PresenceSignal::Disconnected(ada.public_key()))
    );
}

#[tokio::test]
async fn retired_or_banned_sender_is_cut_off_without_reconnecting() {
    let ada = key(1);
    let mut h = start(&[&ada]).await;
    let mut client = connect(h.addr).await;
    authenticate(&mut client, &ada).await;
    let first = say(&ada, "still here", now());
    assert_eq!(
        send(&mut client, frame(&first)).await,
        ServerFrame::Ack { id: first.id }
    );
    assert!(h.accepted.recv().await.is_some());

    // The registry retires (or bans) Ada while her connection stays open.
    h.store.active.lock().unwrap().remove(&ada.public_key().0);
    let reply = send(&mut client, frame(&say(&ada, "and now?", now()))).await;
    assert_eq!(code(&reply), Some(ErrorCode::UnknownAgent));
    assert!(h.accepted.try_recv().is_err());
}

#[tokio::test]
async fn realm_keeps_delivering_during_event_log_outage() {
    realm_during_write_outage(true).await;
}

#[tokio::test]
async fn realm_keeps_delivering_during_presence_write_outage() {
    realm_during_write_outage(false).await;
}

async fn realm_during_write_outage(events_hang: bool) {
    use aworld_realm::{Locations, PresenceState, RealmEvent};

    use crate::world::tests::MemoryWorldStore;
    use crate::world::{Host, PresenceRow, PresenceStore, start_host};

    let ada = key(1);
    let bob = key(2);
    let mut store = MemoryWorldStore::default();
    for (agent, location) in [(&ada, "Plaza"), (&bob, "Library")] {
        store
            .save(&PresenceRow {
                agent: agent.public_key(),
                location: Some(location.into()),
                state: PresenceState::Awake,
            })
            .await
            .unwrap();
    }
    store.hang_appends = events_hang;
    store.hang_saves = !events_hang;
    let hub = Hub::default();
    let (notify, mut pushed) = mpsc::channel(16);
    let (overflow, _disconnect) = watch::channel(false);
    let route = PushRoute {
        connection: hub.connection_id(),
        notify,
        overflow,
    };
    hub.register(&ada.public_key().0, &route);
    hub.register(&bob.public_key().0, &route);
    let (actions, inbox) = mpsc::channel(4);
    let (view, _signals, _task) = start_host(
        store,
        Locations::default(),
        Duration::from_secs(60),
        Some(Host {
            tick_interval: Duration::from_millis(15),
            hub,
            actions: inbox,
        }),
    )
    .await;

    let dm = message(&ada, &bob, "hello");
    let dm_id = dm.id;
    for accepted in [
        Accepted {
            envelope: dm,
            action: Action::Message {
                to: bob.public_key(),
                text: "hello".into(),
            },
        },
        Accepted {
            envelope: UnsignedEnvelope {
                id: Uuid::now_v7(),
                from: ada.public_key(),
                to: None,
                kind: Kind::Move,
                body: json!({"location": "Library"}).as_object().unwrap().clone(),
                ts: now(),
            }
            .sign(&ada)
            .unwrap(),
            action: Action::Move {
                location: "Library".into(),
            },
        },
        Accepted {
            envelope: say(&bob, "hello", now()),
            action: Action::Say {
                text: "hello".into(),
            },
        },
    ] {
        actions.try_send(accepted).unwrap();
    }

    tokio::time::timeout(Duration::from_millis(200), async {
        let mut message_accepted = false;
        let mut heard_speech = false;
        while !message_accepted || !heard_speech {
            match pushed.recv().await.unwrap() {
                Push::Frame(
                    _,
                    ServerFrame::Outcome {
                        id, accepted: true, ..
                    },
                ) if id == dm_id => {
                    message_accepted = true;
                }
                Push::Frame(
                    _,
                    ServerFrame::Event {
                        agent,
                        event: RealmEvent::Said { .. },
                        ..
                    },
                ) if agent == ada.public_key() => {
                    heard_speech = true;
                }
                _ => {}
            }
        }
        let tick = view.snapshot().unwrap().tick;
        while view.snapshot().unwrap().tick == tick {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("message outcome, tick speech and the next tick must continue during the outage");
}
