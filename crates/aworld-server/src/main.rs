//! A-WORLD server.
//!
//! Responsibility (ARCHITECTURE §1/§2): hosts the shared realm, the WebSocket gateway and the
//! A-LINK relay. It never runs an LLM and never stores private agent memories (ROADMAP D1).
//! Networking starts in MVP-20.
//!
//! Usage: `aworld-server [CONFIG.toml]`. Settings can also come from `AWORLD_SERVER_*`
//! environment variables; `DATABASE_URL` is required.

mod config;

use std::path::PathBuf;

use anyhow::Context;

use crate::config::ServerConfig;

fn main() -> anyhow::Result<()> {
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    let config = ServerConfig::load(file.as_deref()).context("invalid server configuration")?;
    println!("{}", banner(&config));
    Ok(())
}

fn banner(config: &ServerConfig) -> String {
    format!(
        "aworld-server {}: configuration ok (bind {}, tick {} ms, {} locations); networking not implemented yet (MVP-20)",
        env!("CARGO_PKG_VERSION"),
        config.bind_addr,
        config.tick_interval_ms,
        config.locations.len()
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn banner_names_the_server() {
        let config = super::ServerConfig::default();
        assert!(super::banner(&config).starts_with("aworld-server "));
    }
}
