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

#[derive(Clone, Default)]
struct MemoryStore {
    active: Arc<Mutex<HashSet<String>>>,
    seen: Arc<Mutex<HashSet<Uuid>>>,
}

impl LinkStore for MemoryStore {
    async fn is_active_agent(&self, key: &PublicKey) -> Result<bool, ()> {
        Ok(self.active.lock().map_err(|_| ())?.contains(&key.0))
    }

    async fn claim_envelope_id(&self, id: Uuid) -> Result<bool, ()> {
        Ok(self.seen.lock().map_err(|_| ())?.insert(id))
    }
}

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Harness {
    addr: SocketAddr,
    accepted: mpsc::Receiver<Accepted>,
}

fn key(seed: u8) -> AgentSecretKey {
    AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN])
}

async fn start(registered: &[&AgentSecretKey]) -> Harness {
    let store = MemoryStore::default();
    for k in registered {
        store.active.lock().unwrap().insert(k.public_key().0);
    }
    let (tx, accepted) = mpsc::channel(16);
    let gateway = Gateway::new(store, vec!["Plaza".into(), "Library".into()], tx);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router(gateway)).await });
    Harness { addr, accepted }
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
