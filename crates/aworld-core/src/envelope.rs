//! A-LINK v1 envelope (ARCHITECTURE §6, docs/protocol/A_LINK_V1.md).
//!
//! Every agent-originated message is wrapped in a signed envelope
//! `{v, id, from, to, kind, body, ts, sig}`. The signature covers a canonical encoding of all
//! fields except `sig`, so any change to a signed field invalidates it. Pure: no clock, no
//! I/O. Callers pass the current time to [`Envelope::check_fresh`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::{Uuid, Variant, Version};

use crate::crypto::{AgentSecretKey, AgentSignature, verify};
use crate::soul::PublicKey;

/// The only protocol version this build accepts.
pub const ALINK_VERSION: u32 = 1;

/// Maximum accepted difference between an envelope's `ts` and the receiver's clock.
pub const MAX_CLOCK_SKEW_SECONDS: u64 = 60;

/// Prefix of the bytes signed for an envelope. Separates envelope and auth signatures.
pub const ENVELOPE_SIGNING_PREFIX: &[u8] = b"alink.v1.envelope\n";

/// Prefix of the bytes signed when answering an authentication challenge.
pub const AUTH_SIGNING_PREFIX: &[u8] = b"alink.v1.auth\n";

/// Maximum nesting depth of an envelope body.
pub const MAX_BODY_DEPTH: usize = 8;

/// Message kinds in protocol v1. They mirror the MVP realm actions (ROADMAP D12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Move to a location. Body: `{"location": string}`. No recipient.
    Move,
    /// Public speech at the current location. Body: `{"text": string}`. No recipient.
    Say,
    /// Direct speech to one agent. Body: `{"text": string}`. Recipient required.
    Message,
    /// Take no action. Body: `{}`. No recipient.
    Wait,
}

impl Kind {
    /// Wire name of the kind.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Say => "say",
            Self::Message => "message",
            Self::Wait => "wait",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "move" => Self::Move,
            "say" => Self::Say,
            "message" => Self::Message,
            "wait" => Self::Wait,
            _ => return None,
        })
    }

    /// Whether envelopes of this kind must name a recipient in `to`.
    pub fn requires_recipient(self) -> bool {
        matches!(self, Self::Message)
    }
}

/// Envelope failures. Messages never contain field values.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// The input is not a JSON object with the envelope fields.
    #[error("envelope must be a JSON object with fields v, id, from, to, kind, body, ts, sig")]
    Malformed,
    /// `v` names a protocol version this build does not speak.
    #[error("unsupported A-LINK version {0}; this server speaks version {ALINK_VERSION}")]
    UnsupportedVersion(u64),
    /// `kind` is not a v1 message kind.
    #[error("unknown message kind; v1 kinds are move, say, message and wait")]
    UnknownKind,
    /// `id` is not an RFC 9562 UUIDv7.
    #[error("id must be a UUIDv7")]
    InvalidId,
    /// `to` is missing for `message` or present for another kind, or is not a valid key.
    #[error("to must be a valid public key for message and null for other kinds")]
    InvalidRecipient,
    /// `from` is not a valid Ed25519 public key.
    #[error("from must be a base64-encoded Ed25519 public key")]
    InvalidSender,
    /// `body` is not an object, nests too deep, or holds a non-integer number.
    #[error(
        "body must be a JSON object of at most {MAX_BODY_DEPTH} levels without fractional numbers"
    )]
    InvalidBody,
    /// The signing key does not match `from`.
    #[error("signing key does not match the sender")]
    WrongSigningKey,
    /// The signature is malformed or does not match the signed fields.
    #[error("signature verification failed")]
    BadSignature,
    /// `ts` is more than [`MAX_CLOCK_SKEW_SECONDS`] away from the receiver's clock.
    #[error("ts is outside the accepted window of ±{MAX_CLOCK_SKEW_SECONDS} seconds")]
    Expired,
}

/// The fields of an envelope before signing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsignedEnvelope {
    /// Unique UUIDv7 used for replay protection.
    pub id: Uuid,
    /// Sending agent's public key.
    pub from: PublicKey,
    /// Recipient's public key for `message`; `None` otherwise.
    pub to: Option<PublicKey>,
    /// Message kind.
    pub kind: Kind,
    /// Kind-specific body.
    pub body: Map<String, Value>,
    /// Creation time in Unix seconds.
    pub ts: i64,
}

/// A signed A-LINK v1 envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Envelope {
    /// Protocol version, always [`ALINK_VERSION`] for a parsed envelope.
    pub v: u32,
    /// Unique UUIDv7 used for replay protection.
    pub id: Uuid,
    /// Sending agent's public key.
    pub from: PublicKey,
    /// Recipient's public key for `message`; `None` otherwise.
    pub to: Option<PublicKey>,
    /// Message kind.
    pub kind: Kind,
    /// Kind-specific body.
    pub body: Map<String, Value>,
    /// Creation time in Unix seconds.
    pub ts: i64,
    /// Base64 Ed25519 signature over [`UnsignedEnvelope::signing_bytes`].
    pub sig: AgentSignature,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireEnvelope {
    #[allow(dead_code)]
    v: Value,
    id: Uuid,
    from: PublicKey,
    to: Option<PublicKey>,
    kind: String,
    body: Map<String, Value>,
    ts: i64,
    sig: AgentSignature,
}

impl UnsignedEnvelope {
    /// Checks structural rules shared by signing and parsing.
    pub fn validate(&self) -> Result<(), EnvelopeError> {
        if self.id.get_version() != Some(Version::SortRand)
            || self.id.get_variant() != Variant::RFC4122
        {
            return Err(EnvelopeError::InvalidId);
        }
        crate::crypto::validate_public_key(&self.from).map_err(|_| EnvelopeError::InvalidSender)?;
        match (&self.to, self.kind.requires_recipient()) {
            (Some(to), true) => crate::crypto::validate_public_key(to)
                .map_err(|_| EnvelopeError::InvalidRecipient)?,
            (None, false) => {}
            _ => return Err(EnvelopeError::InvalidRecipient),
        }
        check_body(&self.body)
    }

    /// The exact bytes covered by the signature: [`ENVELOPE_SIGNING_PREFIX`] followed by the
    /// canonical JSON of `{v, id, from, to, kind, body, ts}` (see [`canonical_json`]).
    pub fn signing_bytes(&self) -> Result<Vec<u8>, EnvelopeError> {
        self.validate()?;
        let mut fields = Map::new();
        fields.insert("v".into(), Value::from(ALINK_VERSION));
        fields.insert("id".into(), Value::String(self.id.hyphenated().to_string()));
        fields.insert("from".into(), Value::String(self.from.0.clone()));
        fields.insert(
            "to".into(),
            self.to
                .as_ref()
                .map_or(Value::Null, |to| Value::String(to.0.clone())),
        );
        fields.insert("kind".into(), Value::String(self.kind.as_str().into()));
        fields.insert("body".into(), Value::Object(self.body.clone()));
        fields.insert("ts".into(), Value::from(self.ts));
        let mut bytes = ENVELOPE_SIGNING_PREFIX.to_vec();
        bytes.extend_from_slice(canonical_json(&Value::Object(fields))?.as_bytes());
        Ok(bytes)
    }

    /// Signs the envelope. `key` must belong to `from`.
    pub fn sign(self, key: &AgentSecretKey) -> Result<Envelope, EnvelopeError> {
        if key.public_key() != self.from {
            return Err(EnvelopeError::WrongSigningKey);
        }
        let sig = key.sign(&self.signing_bytes()?);
        Ok(Envelope {
            v: ALINK_VERSION,
            id: self.id,
            from: self.from,
            to: self.to,
            kind: self.kind,
            body: self.body,
            ts: self.ts,
            sig,
        })
    }
}

impl Envelope {
    /// Parses an envelope from JSON, checking the version first so that a client speaking a
    /// different version gets [`EnvelopeError::UnsupportedVersion`] rather than a shape error.
    /// The signature is not checked here; call [`Envelope::verify_signature`].
    pub fn from_value(value: Value) -> Result<Self, EnvelopeError> {
        let Value::Object(fields) = &value else {
            return Err(EnvelopeError::Malformed);
        };
        match fields.get("v").and_then(Value::as_u64) {
            Some(v) if v == u64::from(ALINK_VERSION) => {}
            Some(v) => return Err(EnvelopeError::UnsupportedVersion(v)),
            None => return Err(EnvelopeError::Malformed),
        }
        let wire: WireEnvelope =
            serde_json::from_value(value).map_err(|_| EnvelopeError::Malformed)?;
        let kind = Kind::parse(&wire.kind).ok_or(EnvelopeError::UnknownKind)?;
        let unsigned = UnsignedEnvelope {
            id: wire.id,
            from: wire.from,
            to: wire.to,
            kind,
            body: wire.body,
            ts: wire.ts,
        };
        unsigned.validate()?;
        Ok(Self {
            v: ALINK_VERSION,
            id: unsigned.id,
            from: unsigned.from,
            to: unsigned.to,
            kind: unsigned.kind,
            body: unsigned.body,
            ts: unsigned.ts,
            sig: wire.sig,
        })
    }

    /// The signed fields of this envelope.
    pub fn unsigned(&self) -> UnsignedEnvelope {
        UnsignedEnvelope {
            id: self.id,
            from: self.from.clone(),
            to: self.to.clone(),
            kind: self.kind,
            body: self.body.clone(),
            ts: self.ts,
        }
    }

    /// Verifies `sig` against `from` over the canonical signed bytes.
    pub fn verify_signature(&self) -> Result<(), EnvelopeError> {
        let bytes = self.unsigned().signing_bytes()?;
        verify(&self.from, &bytes, &self.sig).map_err(|_| EnvelopeError::BadSignature)
    }

    /// Checks that `ts` is within [`MAX_CLOCK_SKEW_SECONDS`] of `now_unix`.
    pub fn check_fresh(&self, now_unix: i64) -> Result<(), EnvelopeError> {
        if self.ts.abs_diff(now_unix) <= MAX_CLOCK_SKEW_SECONDS {
            Ok(())
        } else {
            Err(EnvelopeError::Expired)
        }
    }
}

/// The bytes an agent signs to answer an authentication challenge:
/// [`AUTH_SIGNING_PREFIX`], the nonce, a newline, then the agent's public key.
pub fn auth_signing_bytes(nonce: &str, agent: &PublicKey) -> Vec<u8> {
    let mut bytes = AUTH_SIGNING_PREFIX.to_vec();
    bytes.extend_from_slice(nonce.as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(agent.0.as_bytes());
    bytes
}

fn check_body(body: &Map<String, Value>) -> Result<(), EnvelopeError> {
    fn walk(value: &Value, depth: usize) -> Result<(), EnvelopeError> {
        if depth > MAX_BODY_DEPTH {
            return Err(EnvelopeError::InvalidBody);
        }
        match value {
            Value::Number(n) if !(n.is_i64() || n.is_u64()) => Err(EnvelopeError::InvalidBody),
            Value::Array(items) => items.iter().try_for_each(|v| walk(v, depth + 1)),
            Value::Object(map) => map.values().try_for_each(|v| walk(v, depth + 1)),
            _ => Ok(()),
        }
    }
    body.values().try_for_each(|v| walk(v, 1))
}

/// Canonical JSON used for signing: no whitespace, object keys sorted by their UTF-8 bytes at
/// every level, strings escaped as by `serde_json` (only `"`, `\` and control characters are
/// escaped; other characters are raw UTF-8), integers in plain decimal. Fractional numbers
/// are rejected so that no float formatting rule is needed.
pub fn canonical_json(value: &Value) -> Result<String, EnvelopeError> {
    let mut out = String::new();
    write_canonical(value, &mut out)?;
    Ok(out)
}

fn write_canonical(value: &Value, out: &mut String) -> Result<(), EnvelopeError> {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => {
            out.push_str(&serde_json::to_string(value).map_err(|_| EnvelopeError::InvalidBody)?);
        }
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else {
                return Err(EnvelopeError::InvalidBody);
            }
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(item, out)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).map_err(|_| EnvelopeError::InvalidBody)?);
                out.push(':');
                if let Some(item) = map.get(key) {
                    write_canonical(item, out)?;
                }
            }
            out.push('}');
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
