//! Agent identity: Ed25519 key generation and OS keychain storage (MVP-07).
//!
//! The private key is stored only in the OS keychain (macOS Keychain, Windows Credential
//! Manager, Secret Service on Linux), never in SQLite, logs or exports (docs/SECURITY.md §2).
//! [`SecretStore`] abstracts the keychain so tests and the offline sandbox can use
//! [`MemoryKeychain`].

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use aworld_core::soul::{AgentId, PublicKey};

/// Keychain service name for A-WORLD entries.
pub const KEYCHAIN_SERVICE: &str = "dev.agether.a-world";

/// Keychain account name for an agent's private key.
pub fn key_account(agent_id: AgentId) -> String {
    format!("agent-key:{agent_id}")
}

/// Errors from the secret store.
#[derive(Debug, thiserror::Error)]
pub enum KeychainError {
    /// No usable OS keychain (e.g. no Secret Service running on Linux).
    #[error("the OS keychain is unavailable ({0}); A-WORLD needs it to store agent keys")]
    Unavailable(String),
    /// Any other keychain failure.
    #[error("keychain error: {0}")]
    Other(String),
}

/// Minimal secret storage interface.
pub trait SecretStore: Send + Sync {
    /// Stores `secret` under `account`, replacing any existing value.
    fn set(&self, account: &str, secret: &[u8]) -> Result<(), KeychainError>;
    /// Returns the secret, or `None` if there is none.
    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KeychainError>;
    /// Deletes the secret. Returns `false` if there was none.
    fn delete(&self, account: &str) -> Result<bool, KeychainError>;
}

/// The platform keychain via the `keyring` crate.
#[derive(Debug, Clone)]
pub struct OsKeychain {
    service: String,
}

impl Default for OsKeychain {
    fn default() -> Self {
        Self::with_service(KEYCHAIN_SERVICE)
    }
}

impl OsKeychain {
    /// Uses a custom service name (tests use a unique one).
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, account: &str) -> Result<keyring::Entry, KeychainError> {
        keyring::Entry::new(&self.service, account).map_err(map_keyring)
    }
}

fn map_keyring(err: keyring::Error) -> KeychainError {
    match err {
        keyring::Error::NoDefaultStore
        | keyring::Error::NoStorageAccess(_)
        | keyring::Error::PlatformFailure(_) => KeychainError::Unavailable(err.to_string()),
        other => KeychainError::Other(other.to_string()),
    }
}

impl SecretStore for OsKeychain {
    fn set(&self, account: &str, secret: &[u8]) -> Result<(), KeychainError> {
        self.entry(account)?.set_secret(secret).map_err(map_keyring)
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KeychainError> {
        match self.entry(account)?.get_secret() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(map_keyring(err)),
        }
    }

    fn delete(&self, account: &str) -> Result<bool, KeychainError> {
        match self.entry(account)?.delete_credential() {
            Ok(()) => Ok(true),
            Err(keyring::Error::NoEntry) => Ok(false),
            Err(err) => Err(map_keyring(err)),
        }
    }
}

/// In-memory secret store for tests and the offline sandbox. Never persisted.
#[derive(Default)]
pub struct MemoryKeychain {
    secrets: Mutex<HashMap<String, Vec<u8>>>,
}

impl fmt::Debug for MemoryKeychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.secrets.lock().map(|s| s.len()).unwrap_or(0);
        write!(f, "MemoryKeychain({count} secrets)")
    }
}

impl MemoryKeychain {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>>, KeychainError> {
        self.secrets
            .lock()
            .map_err(|_| KeychainError::Other("memory keychain lock poisoned".to_owned()))
    }
}

impl SecretStore for MemoryKeychain {
    fn set(&self, account: &str, secret: &[u8]) -> Result<(), KeychainError> {
        self.lock()?.insert(account.to_owned(), secret.to_vec());
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KeychainError> {
        Ok(self.lock()?.get(account).cloned())
    }

    fn delete(&self, account: &str) -> Result<bool, KeychainError> {
        Ok(self.lock()?.remove(account).is_some())
    }
}

/// Errors from identity operations.
#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    /// Keychain failure.
    #[error(transparent)]
    Keychain(#[from] KeychainError),
    /// Storing a new key failed and the attempt to clear the entry also failed.
    #[error("cannot store new key: {write}; keychain cleanup also failed: {cleanup}")]
    WriteCleanup {
        /// Failed write.
        write: KeychainError,
        /// Failed cleanup.
        cleanup: KeychainError,
    },
    /// The OS random number generator failed.
    #[error("cannot generate a key: {0}")]
    Random(String),
    /// The agent already has a key.
    #[error("agent {0} already has a private key")]
    AlreadyExists(AgentId),
    /// The agent's key is missing from the keychain.
    #[error("private key of agent {0} is missing from the OS keychain")]
    Missing(AgentId),
    /// The signing key belongs to a different public identity.
    #[error("private key of agent {0} does not match its public key")]
    KeyMismatch(AgentId),
    /// The stored key is not a valid Ed25519 key.
    #[error("private key of agent {0} in the OS keychain is corrupt")]
    Corrupt(AgentId),
}

/// Generates a keypair for `agent_id`, stores the private key in `store` and returns the
/// public key. Fails if the agent already has a key.
pub fn create_identity(
    store: &dyn SecretStore,
    agent_id: AgentId,
) -> Result<PublicKey, IdentityError> {
    let account = key_account(agent_id);
    if store.get(&account)?.is_some() {
        return Err(IdentityError::AlreadyExists(agent_id));
    }
    let mut seed = [0u8; SECRET_KEY_LEN];
    getrandom::fill(&mut seed).map_err(|err| IdentityError::Random(err.to_string()))?;
    let key = AgentSecretKey::from_bytes(&seed);
    seed.fill(0);
    let mut bytes = key.to_bytes();
    let stored = store.set(&account, &bytes);
    bytes.fill(0);
    if let Err(write) = stored {
        return match store.delete(&account) {
            Ok(_) => Err(write.into()),
            Err(cleanup) => Err(IdentityError::WriteCleanup { write, cleanup }),
        };
    }
    Ok(key.public_key())
}

/// Loads the private key of `agent_id` from `store`.
pub fn load_secret_key(
    store: &dyn SecretStore,
    agent_id: AgentId,
) -> Result<AgentSecretKey, IdentityError> {
    let mut bytes = store
        .get(&key_account(agent_id))?
        .ok_or(IdentityError::Missing(agent_id))?;
    let key = AgentSecretKey::from_slice(&bytes).map_err(|_| IdentityError::Corrupt(agent_id));
    bytes.fill(0);
    key
}

pub(crate) fn verify_identity(
    store: &dyn SecretStore,
    agent_id: AgentId,
    public_key: &PublicKey,
) -> Result<(), IdentityError> {
    if load_secret_key(store, agent_id)?.public_key() != *public_key {
        return Err(IdentityError::KeyMismatch(agent_id));
    }
    Ok(())
}

/// Deletes the private key of `agent_id`. Returns `false` if there was none.
pub fn delete_identity(store: &dyn SecretStore, agent_id: AgentId) -> Result<bool, IdentityError> {
    Ok(store.delete(&key_account(agent_id))?)
}

#[cfg(test)]
mod tests {
    use aworld_core::crypto::verify;
    use aworld_core::soul::AgentId;
    use base64::Engine;

    use super::*;

    struct NoKeychain;

    impl SecretStore for NoKeychain {
        fn set(&self, _: &str, _: &[u8]) -> Result<(), KeychainError> {
            Err(KeychainError::Unavailable("no secret service".to_owned()))
        }
        fn get(&self, _: &str) -> Result<Option<Vec<u8>>, KeychainError> {
            Err(KeychainError::Unavailable("no secret service".to_owned()))
        }
        fn delete(&self, _: &str) -> Result<bool, KeychainError> {
            Err(KeychainError::Unavailable("no secret service".to_owned()))
        }
    }

    #[test]
    fn created_key_loads_and_signs() {
        let keychain = MemoryKeychain::default();
        let id = AgentId::new();
        let public = create_identity(&keychain, id).unwrap();
        let secret = load_secret_key(&keychain, id).unwrap();
        assert_eq!(secret.public_key(), public);
        let sig = secret.sign(b"hello");
        assert_eq!(verify(&public, b"hello", &sig), Ok(()));
    }

    #[test]
    fn agents_never_share_ids_or_keys() {
        let keychain = MemoryKeychain::default();
        let mut ids = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for _ in 0..50 {
            let id = AgentId::new();
            assert!(ids.insert(id));
            assert!(keys.insert(create_identity(&keychain, id).unwrap()));
        }
    }

    #[test]
    fn second_create_is_rejected() {
        let keychain = MemoryKeychain::default();
        let id = AgentId::new();
        create_identity(&keychain, id).unwrap();
        assert!(matches!(
            create_identity(&keychain, id),
            Err(IdentityError::AlreadyExists(_))
        ));
    }

    #[test]
    fn missing_and_corrupt_keys_are_reported() {
        let keychain = MemoryKeychain::default();
        let id = AgentId::new();
        assert!(matches!(
            load_secret_key(&keychain, id),
            Err(IdentityError::Missing(_))
        ));
        keychain.set(&key_account(id), &[1, 2, 3]).unwrap();
        assert!(matches!(
            load_secret_key(&keychain, id),
            Err(IdentityError::Corrupt(_))
        ));
    }

    #[test]
    fn delete_removes_the_key() {
        let keychain = MemoryKeychain::default();
        let id = AgentId::new();
        create_identity(&keychain, id).unwrap();
        assert!(delete_identity(&keychain, id).unwrap());
        assert!(!delete_identity(&keychain, id).unwrap());
        assert!(matches!(
            load_secret_key(&keychain, id),
            Err(IdentityError::Missing(_))
        ));
    }

    #[test]
    fn unavailable_keychain_gives_a_clear_error() {
        let err = create_identity(&NoKeychain, AgentId::new()).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("OS keychain is unavailable"), "{msg}");
        assert!(msg.contains("no secret service"), "{msg}");
    }

    #[test]
    fn memory_keychain_debug_hides_secrets() {
        let keychain = MemoryKeychain::default();
        create_identity(&keychain, AgentId::new()).unwrap();
        assert_eq!(format!("{keychain:?}"), "MemoryKeychain(1 secrets)");
    }

    /// The private key must never be written to the SQLite store.
    #[tokio::test]
    async fn private_key_is_not_in_the_sqlite_file() {
        use crate::store::Store;
        use aworld_core::soul::*;
        use time::OffsetDateTime;

        let dir = std::env::temp_dir().join(format!("aworld-identity-test-{}", AgentId::new()));
        let keychain = MemoryKeychain::default();
        let id = AgentId::new();
        let public = create_identity(&keychain, id).unwrap();
        let secret = load_secret_key(&keychain, id).unwrap().to_bytes();

        let t = OffsetDateTime::now_utc();
        let soul = Soul {
            schema: SOUL_SCHEMA.to_owned(),
            identity: Identity {
                agent_id: id,
                public_key: public,
                name: "Keyed".to_owned(),
                bio: String::new(),
                avatar: None,
                born_at: t,
                owner_label: None,
            },
            personality: Personality {
                big_five: BigFive {
                    openness: 1,
                    conscientiousness: 2,
                    extraversion: 3,
                    agreeableness: 4,
                    neuroticism: 5,
                },
                values: vec![],
                style: String::new(),
                quirks: vec![],
            },
            motivation: Motivation {
                goals: vec![Goal {
                    id: uuid::Uuid::from_u128(9_000),
                    text: "Meet someone new".to_owned(),
                    origin: GoalOrigin::User,
                    parent_id: None,
                    priority: Priority::Medium,
                    status: GoalStatus::Active,
                    progress_note: String::new(),
                }],
                drives: Drives {
                    social: 0,
                    curiosity: 0,
                    rest: 0,
                },
            },
            meta: Meta {
                soul_version: 1,
                created_at: t,
                updated_at: t,
                mind: MindConfig {
                    provider: "p".to_owned(),
                    chat_model: "c".to_owned(),
                    embedding_model: "e".to_owned(),
                    fallback: None,
                },
            },
        };
        let store = Store::open(&dir).await.unwrap();
        store.insert_soul(&soul).await.unwrap();
        store.close().await;

        let b64 = base64::engine::general_purpose::STANDARD.encode(secret);
        for entry in std::fs::read_dir(&dir).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(
                !bytes.windows(secret.len()).any(|w| w == secret),
                "raw key found"
            );
            assert!(
                !bytes.windows(b64.len()).any(|w| w == b64.as_bytes()),
                "base64 key found"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Round trip against the real OS keychain. Ignored by default (CI has none):
    /// `cargo test -p aworld-runtime -- --ignored os_keychain`.
    #[test]
    #[ignore = "needs an OS keychain (Secret Service / Keychain / Credential Manager)"]
    fn os_keychain_round_trip() {
        let keychain = OsKeychain::with_service(format!("{KEYCHAIN_SERVICE}.test"));
        let id = AgentId::new();
        let public = create_identity(&keychain, id).unwrap();
        assert_eq!(load_secret_key(&keychain, id).unwrap().public_key(), public);
        assert!(delete_identity(&keychain, id).unwrap());
    }
}
