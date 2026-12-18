//! A-WORLD server.
//!
//! Responsibility (ARCHITECTURE §1/§2): hosts the shared realm, the WebSocket gateway and the
//! A-LINK relay. It never runs an LLM and never stores private agent memories (ROADMAP D1).
//! Serves health checks, public agent profiles and the A-LINK WebSocket gateway (`/link`).
//!
//! Usage: `aworld-server [CONFIG.toml]`. Settings can also come from `AWORLD_SERVER_*`
//! environment variables; `DATABASE_URL` is required. Log level: `RUST_LOG`.

mod config;
mod events;
mod http;
mod link;
mod registry;
mod telemetry;
mod world;

#[cfg(test)]
mod realm_e2e;

use std::path::PathBuf;

use anyhow::Context;

use crate::config::ServerConfig;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let file = std::env::args_os().nth(1).map(PathBuf::from);
    let config = ServerConfig::load(file.as_deref()).context("invalid server configuration")?;
    telemetry::init(config.log_format)?;
    telemetry::log_startup(&config);

    let registry = registry::Registry::connect(&config).await?;
    let (inbound, accepted) = tokio::sync::mpsc::channel(link::INBOUND_CAPACITY);
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let queue_ttl =
        time::Duration::seconds(i64::try_from(config.message_queue_ttl_secs).unwrap_or(i64::MAX));
    // Already checked by `ServerConfig::validate`, which applies the realm's rules.
    let locations = aworld_realm::Locations::new(config.locations.clone())
        .context("invalid realm locations")?;
    let hub = link::Hub::default();
    let (world_view, presence, world_task) = world::start_host(
        registry.clone(),
        locations,
        std::time::Duration::from_secs(config.sleep_grace_secs),
        Some(world::Host {
            tick_interval: std::time::Duration::from_millis(config.tick_interval_ms),
            hub: hub.clone(),
            actions: accepted,
        }),
    )
    .await;
    let gateway = link::Gateway::new(registry.clone(), config.locations.clone(), inbound)
        .with_hub(hub)
        .with_presence(presence)
        .with_queue(config.message_queue_max, queue_ttl)
        .with_rate_limits(
            config.rate_limit_agent_per_minute,
            config.rate_limit_connection_per_minute,
        )
        .with_shutdown(stopped);
    tokio::spawn(events::retention_loop(
        registry.clone(),
        config.event_retention_days,
    ));
    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("cannot bind {}", config.bind_addr))?;
    tracing::info!(addr = %listener.local_addr()?, "listening");

    let served = axum::serve(
        listener,
        http::router(registry.clone(), config.request_timeout_ms)
            .merge(events::router(registry))
            .merge(world::router(world_view))
            .merge(link::router(gateway)),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        // Close WebSocket connections so the graceful shutdown can finish.
        let _ = stop.send(true);
    })
    .await;
    stop_realm_host(world_task, config::REALM_STOP_TIMEOUT)
        .await
        .context("realm host failed")?;
    served.context("server error")?;
    tracing::info!("stopped");
    Ok(())
}

/// Waits for the realm host to drain, but never longer than `limit`.
///
/// The host only stops once every gateway connection has released its presence sender, and a
/// connection can stay blocked (for example on a client that stops reading or a hung database
/// call). Shutdown must not hang on it, so queued persistence writes are abandoned instead.
async fn stop_realm_host(
    task: tokio::task::JoinHandle<()>,
    limit: std::time::Duration,
) -> Result<(), tokio::task::JoinError> {
    match tokio::time::timeout(limit, task).await {
        Ok(joined) => joined,
        Err(_) => {
            tracing::warn!(
                timeout_ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX),
                "realm host did not stop in time; abandoning queued persistence writes"
            );
            Ok(())
        }
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! {
                () = wait_for_ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
        Err(err) => tracing::warn!(error = %err, "cannot listen for SIGTERM"),
    }

    wait_for_ctrl_c().await;
}

async fn wait_for_ctrl_c() {
    if let Err(err) = tokio::signal::ctrl_c().await {
        tracing::warn!(error = %err, "cannot listen for Ctrl+C");
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;
    use tracing_subscriber::fmt::MakeWriter;

    use crate::config::ServerConfig;

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Write for Capture {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if let Ok(mut b) = self.0.lock() {
                b.extend_from_slice(buf);
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Capture {
        type Writer = Capture;
        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[tokio::test]
    async fn realm_host_stop_is_bounded_when_a_connection_never_releases_it() {
        let task = tokio::spawn(std::future::pending::<()>());
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            super::stop_realm_host(task, std::time::Duration::from_millis(50)),
        )
        .await
        .expect("a host that never stops must not hang shutdown")
        .unwrap();
    }

    #[tokio::test]
    async fn realm_host_stop_returns_once_the_host_finishes() {
        let task = tokio::spawn(async {});
        super::stop_realm_host(task, crate::config::REALM_STOP_TIMEOUT)
            .await
            .unwrap();
    }

    #[test]
    fn startup_and_requests_do_not_log_secrets() {
        let _serial = crate::http::HEALTH_CALLSITE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let out = Capture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(out.clone())
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        // Callsites registered by earlier tests without a subscriber are cached as
        // disabled; recompute their interest now that the capturing subscriber is set.
        tracing::callsite::rebuild_interest_cache();

        let config = ServerConfig {
            database_url: aworld_core::Redacted::new(
                "postgres://aworld:TOPSECRET@localhost/aworld".to_owned(),
            ),
            ..ServerConfig::default()
        };
        crate::telemetry::log_startup(&config);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let _ = crate::http::health_router()
                .oneshot(Request::get("/health").body(Body::empty()).unwrap())
                .await
                .unwrap();
        });

        let logs = String::from_utf8_lossy(&out.0.lock().unwrap()).into_owned();
        assert!(logs.contains("starting aworld-server"), "{logs}");
        assert!(logs.contains("health check"), "{logs}");
        assert!(!logs.contains("TOPSECRET"), "{logs}");
    }
}
