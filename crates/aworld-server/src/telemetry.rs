//! Logging setup for the server.
//!
//! The level comes from `RUST_LOG` (default `info`); the format from
//! `ServerConfig::log_format`. Server logs contain IDs, event types and sizes, never message
//! bodies at `info` or above (docs/SECURITY.md §4).

use aworld_core::LogFormat;
use tracing_subscriber::EnvFilter;

use crate::config::ServerConfig;

/// Filter used when `RUST_LOG` is unset or invalid.
const DEFAULT_FILTER: &str = "info";

/// Installs the global log subscriber.
pub fn init(format: LogFormat) -> anyhow::Result<()> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true);
    let result = match format {
        LogFormat::Text => builder.try_init(),
        LogFormat::Json => builder.json().try_init(),
    };
    result.map_err(|err| anyhow::anyhow!("cannot initialise logging: {err}"))
}

/// Logs the effective configuration. The database URL is redacted by its type.
pub fn log_startup(config: &ServerConfig) {
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        config = ?config,
        "starting aworld-server"
    );
}
