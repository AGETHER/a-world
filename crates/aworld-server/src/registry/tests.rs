use aworld_core::Redacted;
use aworld_core::crypto::AgentSecretKey;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::*;

fn signed<T: Serialize>(
    key: &AgentSecretKey,
    op: &'static str,
    body: &T,
    id: Uuid,
    ts: i64,
) -> Value {
    let payload = format!(
        r#"{{"v":"registry.v1","op":"{op}","id":"{id}","ts":{ts},"body":{}}}"#,
        serde_json::to_string(body).unwrap(),
    );
    json!({"id": id, "ts": ts, "body": body, "sig": key.sign(payload.as_bytes())})
}

async fn request(app: &Router, method: Method, path: &str, body: Value) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn response_json(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn profile(key: &AgentSecretKey) -> PublicProfile {
    PublicProfile {
        public_key: key.public_key(),
        name: "Ada".into(),
        bio: "Archivist".into(),
        avatar: Some("🦉".into()),
        born_at: OffsetDateTime::UNIX_EPOCH,
    }
}

#[tokio::test]
async fn postgres_registry_lifecycle() {
    let Ok(url) = std::env::var("AWORLD_TEST_DATABASE_URL") else {
        eprintln!(
            "Skipping PostgreSQL registry integration test: AWORLD_TEST_DATABASE_URL is unset"
        );
        return;
    };
    let mut config = ServerConfig {
        database_url: Redacted::new(url),
        ..ServerConfig::default()
    };
    let key =
        AgentSecretKey::from_bytes(&Uuid::now_v7().into_bytes().repeat(2).try_into().unwrap());
    let other_key = AgentSecretKey::from_bytes(&[1; 32]);
    let banned_key = AgentSecretKey::from_bytes(&[2; 32]);
    let mut public = profile(&key);
    let registry = Registry::connect(&config).await.unwrap();
    let extension: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'vector')")
            .fetch_one(&registry.pool)
            .await
            .unwrap();
    assert!(extension);
    let app = crate::http::router(registry.clone());
    let path = format!("/agents/{}", public.public_key.0.replace('/', "%2F"));
    let ts = OffsetDateTime::now_utc().unix_timestamp();
    let register_id = Uuid::now_v7();
    let register = signed(&key, "register", &public, register_id, ts);

    let mut unsigned = register.clone();
    unsigned.as_object_mut().unwrap().remove("sig");
    let mut private = register.clone();
    private["body"]["memory"] = json!("private");
    for (body, expected) in [
        (unsigned, StatusCode::UNPROCESSABLE_ENTITY),
        (private, StatusCode::UNPROCESSABLE_ENTITY),
        (
            signed(&other_key, "register", &public, register_id, ts),
            StatusCode::UNAUTHORIZED,
        ),
        (
            signed(&key, "update", &public, register_id, ts),
            StatusCode::UNAUTHORIZED,
        ),
        (
            signed(&key, "register", &public, register_id, ts - 61),
            StatusCode::BAD_REQUEST,
        ),
        (
            signed(&key, "register", &public, register_id, ts + 120),
            StatusCode::BAD_REQUEST,
        ),
        (
            signed(&key, "register", &public, Uuid::nil(), ts),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(
            request(&app, Method::POST, "/agents", body).await.status(),
            expected
        );
    }
    assert_eq!(
        request(&app, Method::GET, &path, Value::Null)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    // A failed mutation must roll back the request ID as well.
    let update = ProfileUpdate {
        public_key: key.public_key(),
        name: "Ada II".into(),
        bio: "Updated".into(),
        avatar: None,
    };
    assert_eq!(
        request(
            &app,
            Method::PUT,
            "/agents",
            signed(&key, "update", &update, register_id, ts)
        )
        .await
        .status(),
        StatusCode::NOT_FOUND
    );
    let first = request(&app, Method::POST, "/agents", register.clone());
    let second = request(&app, Method::POST, "/agents", register.clone());
    let (first, second) = tokio::join!(first, second);
    let mut statuses = [first.status(), second.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);

    assert_eq!(
        response_json(request(&app, Method::GET, &path, Value::Null).await).await,
        json!(&public)
    );
    let list = response_json(request(&app, Method::GET, "/agents", Value::Null).await).await;
    assert!(list.as_array().unwrap().contains(&json!(&public)));

    config.banned_public_keys = vec![key.public_key(), banned_key.public_key()];
    let banned_app = crate::http::router(Registry::connect(&config).await.unwrap());
    assert_eq!(
        request(
            &banned_app,
            Method::POST,
            "/agents",
            signed(
                &banned_key,
                "register",
                &profile(&banned_key),
                Uuid::now_v7(),
                ts
            )
        )
        .await
        .status(),
        StatusCode::FORBIDDEN
    );
    let update_id = Uuid::now_v7();
    let update_request = signed(&key, "update", &update, update_id, ts);
    assert_eq!(
        request(&banned_app, Method::PUT, "/agents", update_request.clone())
            .await
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&banned_app, Method::GET, &path, Value::Null)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    config.banned_public_keys.clear();
    let restarted = crate::http::router(Registry::connect(&config).await.unwrap());
    assert_eq!(
        request(&restarted, Method::POST, "/agents", register)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(
            &restarted,
            Method::PUT,
            "/agents",
            signed(&key, "update", &update, register_id, ts)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(&restarted, Method::PUT, "/agents", update_request.clone())
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(&restarted, Method::PUT, "/agents", update_request)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    public.name = update.name;
    public.bio = update.bio;
    public.avatar = None;
    assert_eq!(
        response_json(request(&restarted, Method::GET, &path, Value::Null).await).await,
        json!(&public)
    );

    let retire = signed(
        &key,
        "retire",
        &Retirement {
            public_key: key.public_key(),
        },
        Uuid::now_v7(),
        ts,
    );
    assert_eq!(
        request(&restarted, Method::POST, "/agents/retire", retire.clone())
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        request(&restarted, Method::POST, "/agents/retire", retire)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(&restarted, Method::GET, &path, Value::Null)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let list = response_json(request(&restarted, Method::GET, "/agents", Value::Null).await).await;
    assert!(!list.as_array().unwrap().contains(&json!(&public)));
    let retired: bool =
        sqlx::query_scalar("SELECT retired FROM agent_profiles WHERE public_key = $1")
            .bind(&public.public_key.0)
            .fetch_one(&registry.pool)
            .await
            .unwrap();
    assert!(retired);
    assert_eq!(
        request(
            &restarted,
            Method::POST,
            "/agents",
            signed(&key, "register", &public, Uuid::now_v7(), ts)
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
}
