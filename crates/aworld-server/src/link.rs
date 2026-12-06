//! A-LINK v1 WebSocket gateway (ARCHITECTURE §6, docs/protocol/A_LINK_V1.md).
//!
//! One connection per desktop app; several local agents authenticate on it with
//! challenge–response. Every inbound envelope is checked in this order: shape and version,
//! sender authenticated on this connection, signature, timestamp window, body, replay. Accepted
//! envelopes go to an internal channel; relaying them is MVP-22.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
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
use tokio::sync::mpsc;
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

/// Storage the gateway needs: registry lookups and replay protection.
pub(crate) trait LinkStore: Clone + Send + Sync + 'static {
    /// Whether `key` belongs to a registered, active and not banned agent.
    fn is_active_agent(&self, key: &PublicKey) -> impl Future<Output = Result<bool, ()>> + Send;
    /// Records `id`; returns `false` if it was seen before.
    fn claim_envelope_id(&self, id: Uuid) -> impl Future<Output = Result<bool, ()>> + Send;
}

/// An envelope that passed every gateway check, with its realm action.
#[derive(Debug, Clone)]
#[allow(dead_code)] // Consumed by the relay in MVP-22.
pub(crate) struct Accepted {
    pub envelope: Envelope,
    pub action: Action,
}

#[derive(Clone)]
pub(crate) struct Gateway<S> {
    store: S,
    locations: Arc<Vec<String>>,
    inbound: mpsc::Sender<Accepted>,
}

impl<S: LinkStore> Gateway<S> {
    pub fn new(store: S, locations: Vec<String>, inbound: mpsc::Sender<Accepted>) -> Self {
        Self {
            store,
            locations: Arc::new(locations),
            inbound,
        }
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
}

/// Frames sent by the server.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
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
}

impl Session {
    fn agent_count(&self) -> usize {
        self.authenticated.len() + self.pending.len()
    }
}

async fn serve<S: LinkStore>(gateway: Gateway<S>, mut socket: WebSocket) {
    let mut session = Session::default();
    tracing::debug!("a-link connection opened");
    while let Some(Ok(message)) = socket.recv().await {
        let reply = match message {
            Message::Text(text) => handle_text(&gateway, &mut session, text.as_str()).await,
            Message::Binary(_) => error(ErrorCode::BadFrame, None, "binary frames are not used"),
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
        };
        let Ok(json) = serde_json::to_string(&reply) else {
            break;
        };
        if socket.send(Message::Text(json.into())).await.is_err() {
            break;
        }
    }
    tracing::debug!(
        agents = session.authenticated.len(),
        "a-link connection closed"
    );
}

async fn handle_text<S: LinkStore>(
    gateway: &Gateway<S>,
    session: &mut Session,
    text: &str,
) -> ServerFrame {
    let Ok(frame) = serde_json::from_str::<ClientFrame>(text) else {
        return error(
            ErrorCode::BadFrame,
            None,
            "expected a JSON object with type hello, auth or envelope",
        );
    };
    match frame {
        ClientFrame::Hello { agent } => hello(gateway, session, agent).await,
        ClientFrame::Auth { agent, sig } => auth(session, agent, &sig),
        ClientFrame::Envelope { envelope } => match receive(gateway, session, envelope).await {
            Ok(id) => ServerFrame::Ack { id },
            Err(frame) => frame,
        },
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
    match gateway.store.claim_envelope_id(envelope.id).await {
        Ok(true) => {}
        Ok(false) => return Err(error(ErrorCode::Replay, id, "envelope id already used")),
        Err(()) => return Err(error(ErrorCode::Internal, id, "replay check failed")),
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

#[cfg(test)]
mod tests;
