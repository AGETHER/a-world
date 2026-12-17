use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;

use crate::store::{self, Store};

const COOKIE: &str = "aworld_session";

#[derive(Clone)]
struct Origin {
    host: HeaderValue,
    value: HeaderValue,
    secure: bool,
}

pub(crate) fn router(
    store: Store,
    agents: crate::agents::AgentStores,
    model_keys: crate::providers::ModelKeys,
    origin: &str,
) -> anyhow::Result<Router> {
    let uri: Uri = origin.parse()?;
    let scheme = uri.scheme_str().unwrap_or_default();
    let authority = uri
        .authority()
        .ok_or_else(|| anyhow::anyhow!("missing web origin host"))?;
    anyhow::ensure!(
        matches!(scheme, "http" | "https")
            && origin == format!("{scheme}://{authority}")
            && !authority.as_str().contains('@'),
        "AWORLD_WEB_ORIGIN must be a bare HTTP(S) origin"
    );
    anyhow::ensure!(
        scheme == "https" || matches!(authority.host(), "localhost" | "127.0.0.1" | "[::1]"),
        "plain HTTP is allowed only for loopback origins"
    );
    let origin = Origin {
        host: authority.as_str().parse()?,
        value: origin.parse()?,
        secure: scheme == "https",
    };
    Ok(Router::new()
        .route("/api/session", get(session).post(login).delete(logout))
        .route("/api/workspaces", get(list).post(create))
        .route("/api/workspaces/{id}/select", post(select))
        .merge(crate::agents::routes())
        .merge(crate::memory::routes())
        .merge(crate::messages::routes())
        .merge(crate::workers::routes())
        .merge(crate::world::routes())
        .with_state(store)
        .layer(DefaultBodyLimit::max(4096))
        .layer(axum::Extension(origin.secure))
        .layer(axum::Extension(agents))
        .layer(axum::Extension(model_keys))
        .layer(axum::Extension(crate::workers::Workers::default()))
        .layer(middleware::from_fn_with_state(origin, guard)))
}

async fn guard(State(origin): State<Origin>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let allowed = headers.get(header::HOST) == Some(&origin.host)
        && (matches!(*request.method(), Method::GET | Method::HEAD)
            || headers.get(header::ORIGIN) == Some(&origin.value));
    let mut response = if allowed {
        next.run(request).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

pub(crate) fn token(headers: &HeaderMap) -> Result<&str, StatusCode> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(name, value)| (name == COOKIE && store::valid_token(value)).then_some(value))
        .ok_or(StatusCode::UNAUTHORIZED)
}

fn cookie(value: &str, secure: bool, expired: bool) -> Result<HeaderValue, StatusCode> {
    let secure = if secure { "; Secure" } else { "" };
    let expiry = if expired { "; Max-Age=0" } else { "" };
    format!("{COOKIE}={value}; HttpOnly; SameSite=Strict; Path=/api{secure}{expiry}")
        .parse()
        .map_err(internal)
}

pub(crate) fn internal<E>(_: E) -> StatusCode {
    StatusCode::INTERNAL_SERVER_ERROR
}

async fn session(
    State(store): State<Store>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    let session = store
        .session(token(&headers)?, store::now())
        .await
        .map_err(internal)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok(Json(session))
}

#[derive(Deserialize)]
struct Credentials {
    key: String,
}

async fn login(
    State(store): State<Store>,
    axum::Extension(secure): axum::Extension<bool>,
    headers: HeaderMap,
    Json(input): Json<Credentials>,
) -> Result<impl IntoResponse, StatusCode> {
    let key = input.key.trim();
    if !store::valid_token(key) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let value = store
        .login(key, store::now())
        .await
        .map_err(internal)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if let Ok(previous) = token(&headers) {
        store.logout(previous).await.map_err(internal)?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, cookie(&value, secure, false)?)],
    ))
}

async fn logout(
    State(store): State<Store>,
    axum::Extension(secure): axum::Extension<bool>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    if let Ok(value) = token(&headers) {
        store.logout(value).await.map_err(internal)?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, cookie("", secure, true)?)],
    ))
}

async fn list(
    State(store): State<Store>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, StatusCode> {
    let token = token(&headers)?;
    let now = store::now();
    store
        .session(token, now)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok(Json(store.list(token, now).await.map_err(internal)?))
}

#[derive(Deserialize)]
struct WorkspaceInput {
    name: String,
}

async fn create(
    State(store): State<Store>,
    headers: HeaderMap,
    Json(input): Json<WorkspaceInput>,
) -> Result<impl IntoResponse, StatusCode> {
    let token = token(&headers)?;
    let name = input.name.trim();
    if !store::valid_name(name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let workspace = store
        .create(token, name, store::now())
        .await
        .map_err(internal)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    Ok((StatusCode::CREATED, Json(workspace)))
}

async fn select(
    State(store): State<Store>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let token = token(&headers)?;
    let now = store::now();
    store
        .session(token, now)
        .await
        .map_err(internal)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if store.select(token, &id, now).await.map_err(internal)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    use super::{Store, router};

    #[tokio::test]
    async fn api_requires_configured_host_origin_and_session() -> anyhow::Result<()> {
        let app = router(
            Store::open(Path::new(":memory:")).await?,
            crate::agents::AgentStores::new(std::env::temp_dir()),
            crate::providers::ModelKeys::for_database(&std::env::temp_dir())?,
            "http://127.0.0.1:5173",
        )?;
        let foreign_host = Request::get("/api/session")
            .header("host", "other:5173")
            .body(Body::empty())?;
        let anonymous = Request::get("/api/session")
            .header("host", "127.0.0.1:5173")
            .body(Body::empty())?;
        let foreign_origin = Request::post("/api/workspaces")
            .header("host", "127.0.0.1:5173")
            .header("origin", "https://other.example")
            .body(Body::empty())?;
        assert_eq!(app.clone().oneshot(foreign_host).await?.status(), 403);
        assert_eq!(app.clone().oneshot(anonymous).await?.status(), 401);
        assert_eq!(app.oneshot(foreign_origin).await?.status(), 403);
        Ok(())
    }
}
