//! Agent signatures (Ed25519, ARCHITECTURE §6).
//!
//! Pure: keys are passed in. Key generation and keychain storage live in
//! `aworld-runtime::identity`; the private key never leaves the OS keychain except in memory.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use ed25519_dalek::ed25519::Signature;
use ed25519_dalek::ed25519::signature::Signer;
use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::soul::PublicKey;

/// Length of an Ed25519 private key in bytes.
pub const SECRET_KEY_LEN: usize = 32;

/// Errors from key parsing and signature checks.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CryptoError {
    /// The public key is not 32 bytes of valid base64 or not a valid curve point.
    #[error("invalid public key")]
    InvalidPublicKey,
    /// The private key does not have 32 bytes.
    #[error("invalid private key length")]
    InvalidSecretKey,
    /// The signature is not 64 bytes of valid base64.
    #[error("malformed signature")]
    MalformedSignature,
    /// The signature does not match the message and key.
    #[error("signature verification failed")]
    BadSignature,
}

/// An agent's private key. `Debug` never prints it; ed25519-dalek zeroizes it on drop.
pub struct AgentSecretKey(SigningKey);

impl AgentSecretKey {
    /// Builds a key from 32 secret bytes.
    pub fn from_bytes(bytes: &[u8; SECRET_KEY_LEN]) -> Self {
        Self(SigningKey::from_bytes(bytes))
    }

    /// Builds a key from a slice, which must be exactly 32 bytes.
    pub fn from_slice(bytes: &[u8]) -> Result<Self, CryptoError> {
        let bytes: &[u8; SECRET_KEY_LEN] = bytes
            .try_into()
            .map_err(|_| CryptoError::InvalidSecretKey)?;
        Ok(Self::from_bytes(bytes))
    }

    /// Returns the secret bytes. Use only to store the key in the OS keychain.
    pub fn to_bytes(&self) -> [u8; SECRET_KEY_LEN] {
        self.0.to_bytes()
    }

    /// The matching public key (base64).
    pub fn public_key(&self) -> PublicKey {
        PublicKey(B64.encode(self.0.verifying_key().to_bytes()))
    }

    /// Signs `message`.
    pub fn sign(&self, message: &[u8]) -> AgentSignature {
        let signature: Signature = self.0.sign(message);
        AgentSignature(B64.encode(signature.to_bytes()))
    }
}

impl fmt::Debug for AgentSecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AgentSecretKey(<redacted>)")
    }
}

/// A base64-encoded Ed25519 signature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentSignature(pub String);

fn decode_public_key(key: &PublicKey) -> Result<VerifyingKey, CryptoError> {
    let bytes = B64
        .decode(&key.0)
        .map_err(|_| CryptoError::InvalidPublicKey)?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| CryptoError::InvalidPublicKey)?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| CryptoError::InvalidPublicKey)
}

/// Checks that `key` is a well-formed Ed25519 public key.
pub fn validate_public_key(key: &PublicKey) -> Result<(), CryptoError> {
    decode_public_key(key).map(|_| ())
}

/// Verifies `signature` over `message` with `key` (strict verification).
pub fn verify(
    key: &PublicKey,
    message: &[u8],
    signature: &AgentSignature,
) -> Result<(), CryptoError> {
    let verifying = decode_public_key(key)?;
    let bytes = B64
        .decode(&signature.0)
        .map_err(|_| CryptoError::MalformedSignature)?;
    let bytes: [u8; 64] = bytes
        .try_into()
        .map_err(|_| CryptoError::MalformedSignature)?;
    verifying
        .verify_strict(message, &Signature::from_bytes(&bytes))
        .map_err(|_| CryptoError::BadSignature)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seed: u8) -> AgentSecretKey {
        AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN])
    }

    #[test]
    fn valid_signature_verifies() {
        let k = key(7);
        let sig = k.sign(b"hello realm");
        assert_eq!(verify(&k.public_key(), b"hello realm", &sig), Ok(()));
    }

    #[test]
    fn tampered_message_fails() {
        let k = key(7);
        let sig = k.sign(b"hello realm");
        assert_eq!(
            verify(&k.public_key(), b"hello realm!", &sig),
            Err(CryptoError::BadSignature)
        );
    }

    #[test]
    fn wrong_key_fails() {
        let sig = key(7).sign(b"msg");
        assert_eq!(
            verify(&key(8).public_key(), b"msg", &sig),
            Err(CryptoError::BadSignature)
        );
    }

    #[test]
    fn tampered_signature_fails() {
        let k = key(7);
        let mut raw = B64.decode(k.sign(b"msg").0).unwrap();
        raw[0] ^= 1;
        let sig = AgentSignature(B64.encode(raw));
        assert_eq!(
            verify(&k.public_key(), b"msg", &sig),
            Err(CryptoError::BadSignature)
        );
    }

    #[test]
    fn malformed_inputs_are_rejected() {
        let k = key(7);
        let sig = k.sign(b"msg");
        assert_eq!(
            verify(&PublicKey("not base64!".into()), b"msg", &sig),
            Err(CryptoError::InvalidPublicKey)
        );
        assert_eq!(
            verify(&PublicKey(B64.encode([1u8; 31])), b"msg", &sig),
            Err(CryptoError::InvalidPublicKey)
        );
        assert_eq!(
            verify(&k.public_key(), b"msg", &AgentSignature("AAAA".into())),
            Err(CryptoError::MalformedSignature)
        );
        assert!(matches!(
            AgentSecretKey::from_slice(&[0u8; 31]),
            Err(CryptoError::InvalidSecretKey)
        ));
    }

    #[test]
    fn public_key_round_trips_through_bytes() {
        let k = key(9);
        let again = AgentSecretKey::from_slice(&k.to_bytes()).unwrap();
        assert_eq!(again.public_key(), k.public_key());
        assert_eq!(validate_public_key(&k.public_key()), Ok(()));
    }

    #[test]
    fn debug_never_prints_the_secret() {
        let shown = format!("{:?}", key(1));
        assert_eq!(shown, "AgentSecretKey(<redacted>)");
    }
}
