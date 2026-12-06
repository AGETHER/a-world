//! A-WORLD agent runtime.
//!
//! Responsibility (ARCHITECTURE §2/§4): runs the agent loop for each local agent, schedules
//! steps, enforces budgets, owns the local SQLite store (A-SOUL persistence and memory
//! retrieval) and the A-LINK client. It renders no UI.

pub mod config;
pub mod identity;
pub mod lifecycle;
pub mod memory_store;
pub mod recovery;
pub mod reembed;
pub mod soul_transfer;
pub mod store;
pub mod telemetry;

pub use config::{Budgets, ConfigError, RuntimeConfig};
pub use memory_store::{MemoryStore, MemoryStoreError};
pub use reembed::{
    BatchOutcome, EmbedError, EmbedFuture, Embedder, ReembedConfig, ReembedError, ReembedHandle,
    ReembedJob, ReembedProgress,
};
pub use store::{Store, StoreError};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-runtime");
    }
}
