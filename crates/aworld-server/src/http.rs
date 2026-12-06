//! HTTP routes for health checks and the agent registry.

use std::time::Duration;

use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::Serialize;
use tower_http::timeout::TimeoutLayer;

use crate::registry::{self, Registry};

/// Body of `GET /health`.
#[derive(Debug, Serialize)]
pub struct Health {
    /// Always `ok` while the process serves requests.
    pub status: &'static str,
    /// Server version.
    pub version: &'static str,
}

/// Builds the HTTP router.
pub fn router(registry: Registry, request_timeout_ms: u64) -> Router {
    health_router()
        .merge(registry::router(registry))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_millis(request_timeout_ms),
        ))
}

pub(crate) fn health_router() -> Router {
    Router::new().route("/health", get(health))
}

async fn health() -> Json<Health> {
    tracing::debug!("health check");
    Json(Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// Serialises tests that emit the `health check` event.
///
/// `tracing` caches per-callsite interest globally. A test that hits the callsite on a
/// thread without a subscriber can store "disabled" while another test is installing its
/// capturing subscriber, so the capturing test misses the event. Tests that touch this
/// callsite hold this lock.
#[cfg(test)]
pub(crate) static HEALTH_CALLSITE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    use super::health_router;

    #[test]
    fn health_returns_status_and_version() {
        let _serial = super::HEALTH_CALLSITE_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let response = health_router()
                .oneshot(Request::get("/health").body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["status"], "ok");
            assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
        });
    }

    #[tokio::test]
    async fn unknown_route_is_404() {
        let response = health_router()
            .oneshot(Request::get("/nope").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
