//! Shared types for A-WORLD.
//!
//! Responsibility (ARCHITECTURE §2/§3): IDs, the A-SOUL model, the A-LINK envelope and
//! shared errors. This crate is pure: no I/O, no async runtime, no network or database code.

pub mod crypto;
pub mod envelope;
pub mod error;
pub mod log_format;
pub mod memory;
pub mod motivation;
pub mod redact;
pub mod soul;

pub use envelope::{Envelope, EnvelopeError, Kind, UnsignedEnvelope};
pub use error::ValidationError;
pub use log_format::LogFormat;
pub use memory::{Embedding, Memory, MemoryId, MemoryKind, RelationshipRecord};
pub use redact::{BodySummary, Redacted};
pub use soul::{AgentId, PublicKey, Soul};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-core");
    }
}
