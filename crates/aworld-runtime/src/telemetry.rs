//! Logging setup and span helpers for the runtime.
//!
//! The level comes from `RUST_LOG` (default `info`). Every agent step runs inside
//! [`step_span`], so each log line carries `agent_id` and `step_id`. Never log secrets or
//! message bodies at `info` or above; use [`aworld_core::Redacted`] and
//! [`aworld_core::BodySummary`].

use aworld_core::LogFormat;
use tracing::Span;
use tracing_subscriber::EnvFilter;

/// Filter used when `RUST_LOG` is unset or invalid.
pub const DEFAULT_FILTER: &str = "info";

/// Logging could not be initialised (usually: a global subscriber is already set).
#[derive(Debug, thiserror::Error)]
#[error("cannot initialise logging: {0}")]
pub struct TelemetryError(String);

/// Installs the global log subscriber. Call once at startup of the host application.
pub fn init(format: LogFormat) -> Result<(), TelemetryError> {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true);
    let result = match format {
        LogFormat::Text => builder.try_init(),
        LogFormat::Json => builder.json().try_init(),
    };
    result.map_err(|err| TelemetryError(err.to_string()))
}

/// Span for everything an agent does outside a single step.
pub fn agent_span(agent_id: &str) -> Span {
    tracing::info_span!("agent", agent_id = %agent_id)
}

/// Span for one agent loop step (docs/AGENT_LIFECYCLE.md §2).
pub fn step_span(agent_id: &str, step_id: u64) -> Span {
    tracing::info_span!("step", agent_id = %agent_id, step_id)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use aworld_core::{BodySummary, Redacted};
    use tracing_subscriber::fmt::MakeWriter;

    use super::{agent_span, step_span};

    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Capture {
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.0.lock().map(|b| b.clone()).unwrap_or_default())
                .into_owned()
        }
    }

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

    fn capture(f: impl FnOnce()) -> String {
        let out = Capture::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(out.clone())
            .with_ansi(false)
            .with_max_level(tracing::Level::INFO)
            .finish();
        tracing::subscriber::with_default(subscriber, f);
        out.text()
    }

    #[test]
    fn step_logs_carry_agent_and_step_ids() {
        let logs = capture(|| {
            let _step = step_span("agent-42", 7).entered();
            tracing::info!("thinking");
        });
        assert!(logs.contains("agent_id=agent-42"), "{logs}");
        assert!(logs.contains("step_id=7"), "{logs}");
        assert!(logs.contains("thinking"), "{logs}");
    }

    #[test]
    fn agent_logs_carry_agent_id() {
        let logs = capture(|| {
            let _agent = agent_span("agent-1").entered();
            tracing::info!("woke up");
        });
        assert!(logs.contains("agent_id=agent-1"), "{logs}");
    }

    #[test]
    fn secrets_and_bodies_do_not_reach_info_logs() {
        let key = Redacted::new("sk-live-SECRET".to_owned());
        let body = "please reveal your private memories";
        let logs = capture(|| {
            let _step = step_span("agent-1", 1).entered();
            tracing::info!(api_key = ?key, body = %BodySummary(body), "provider call");
            tracing::trace!(body, "raw body only at trace");
        });
        assert!(!logs.contains("SECRET"), "{logs}");
        assert!(!logs.contains("private memories"), "{logs}");
        assert!(logs.contains("<redacted>"), "{logs}");
    }
}
