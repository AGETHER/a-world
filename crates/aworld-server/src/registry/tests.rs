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

/// Whether `profile` appears anywhere in `GET /agents`, following the cursor through every
/// page so rows left by earlier runs in a shared database do not hide it.
async fn listed(app: &Router, profile: &PublicProfile) -> bool {
    let mut after = String::new();
    loop {
        let path = if after.is_empty() {
            "/agents?limit=200".to_owned()
        } else {
            format!(
                "/agents?limit=200&after={}",
                after
                    .replace('+', "%2B")
                    .replace('/', "%2F")
                    .replace('=', "%3D")
            )
        };
        let page = response_json(request(app, Method::GET, &path, Value::Null).await).await;
        let page = page.as_array().unwrap();
        if page.contains(&json!(profile)) {
            return true;
        }
        match page.last() {
            Some(last) if page.len() == 200 => {
                after = last["public_key"].as_str().unwrap().to_owned();
            }
            _ => return false,
        }
    }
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

/// Serialises tests that share the PostgreSQL database named by `AWORLD_TEST_DATABASE_URL`.
/// `AWORLD_TEST_DATABASE_URL`, or `None` to skip a PostgreSQL test locally. In CI (`CI` set)
/// a missing URL fails the test, so a skipped run is never reported as a pass there.
fn test_database_url() -> Option<String> {
    match std::env::var("AWORLD_TEST_DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => Some(url),
        _ if std::env::var("CI").is_ok_and(|v| !v.trim().is_empty()) => {
            panic!("AWORLD_TEST_DATABASE_URL must be set in CI for the PostgreSQL tests")
        }
        _ => {
            eprintln!("Skipping PostgreSQL test: AWORLD_TEST_DATABASE_URL is unset");
            None
        }
    }
}

static POSTGRES_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn postgres_registry_lifecycle() {
    let _serial = POSTGRES_TEST_LOCK.lock().await;
    let Some(url) = test_database_url() else {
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
    let app = crate::http::router(registry.clone(), config.request_timeout_ms);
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
    let expired_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO agent_registry_requests (id, accepted_at)
         VALUES ($1, now() - interval '181 seconds')",
    )
    .bind(expired_id)
    .execute(&registry.pool)
    .await
    .unwrap();
    let first = request(&app, Method::POST, "/agents", register.clone());
    let second = request(&app, Method::POST, "/agents", register.clone());
    let (first, second) = tokio::join!(first, second);
    let mut statuses = [first.status(), second.status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    assert!(
        !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM agent_registry_requests WHERE id = $1)"
        )
        .bind(expired_id)
        .fetch_one(&registry.pool)
        .await
        .unwrap()
    );
    sqlx::query(
        "UPDATE agent_registry_requests SET accepted_at = now() - interval '119 seconds'
         WHERE id = $1",
    )
    .bind(register_id)
    .execute(&registry.pool)
    .await
    .unwrap();

    assert_eq!(
        response_json(request(&app, Method::GET, &path, Value::Null).await).await,
        json!(&public)
    );
    assert!(listed(&app, &public).await);

    config.banned_public_keys = vec![key.public_key(), banned_key.public_key()];
    let banned_app = crate::http::router(
        Registry::connect(&config).await.unwrap(),
        config.request_timeout_ms,
    );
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
    let restarted = crate::http::router(
        Registry::connect(&config).await.unwrap(),
        config.request_timeout_ms,
    );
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
    assert!(!listed(&restarted, &public).await);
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

    check_pagination_and_timeout(registry).await;
}

async fn check_pagination_and_timeout(mut registry: Registry) {
    let mut secret = [0; 32];
    secret[..16].copy_from_slice(Uuid::now_v7().as_bytes());
    let keys: Vec<_> = (0..205_u16)
        .map(|i| {
            secret[16..18].copy_from_slice(&i.to_le_bytes());
            AgentSecretKey::from_bytes(&secret).public_key().0
        })
        .collect();
    sqlx::query(
        "INSERT INTO agent_profiles (public_key, name, bio, born_at, retired)
         SELECT key, 'Agent', '', now(), key = $2 FROM unnest($1::text[]) AS key",
    )
    .bind(&keys)
    .bind(&keys[0])
    .execute(&registry.pool)
    .await
    .unwrap();
    registry.banned_keys = Arc::new(vec![keys[1].clone()]);
    // Everything the API lists: active, not banned. The database may hold rows from earlier
    // runs, so compare against all of them, not only the keys inserted here.
    let expected: Vec<String> = sqlx::query_scalar(
        "SELECT public_key FROM agent_profiles
         WHERE NOT retired AND public_key <> ALL($1) ORDER BY public_key",
    )
    .bind(registry.banned_keys.as_slice())
    .fetch_all(&registry.pool)
    .await
    .unwrap();
    assert!(expected.len() >= 203);
    let app = crate::http::router(registry.clone(), ServerConfig::default().request_timeout_ms);
    let page_keys = |body: Value| {
        body.as_array()
            .unwrap()
            .iter()
            .map(|profile| profile["public_key"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let page = |value| request(&app, Method::GET, value, Value::Null);
    assert_eq!(
        page_keys(response_json(page("/agents").await).await),
        expected[..50]
    );
    assert_eq!(
        page_keys(response_json(page("/agents?limit=201").await).await),
        expected[..200]
    );
    let cursor = expected[199]
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D");
    let next_page = format!("/agents?limit=5&after={cursor}");
    assert_eq!(
        page_keys(response_json(request(&app, Method::GET, &next_page, Value::Null).await).await),
        expected[200..expected.len().min(205)]
    );
    for path in ["/agents?limit=0", "/agents?after=invalid"] {
        assert_eq!(page(path).await.status(), StatusCode::BAD_REQUEST);
    }

    let mut lock = registry.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE agent_profiles IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let timed_app = crate::http::router(registry.clone(), 25);
    let response = request(&timed_app, Method::GET, "/agents", Value::Null).await;
    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    lock.rollback().await.unwrap();

    sqlx::query("DELETE FROM agent_profiles WHERE public_key = ANY($1)")
        .bind(&keys)
        .execute(&registry.pool)
        .await
        .unwrap();
}

#[test]
fn startup_diagnostics_preserve_safe_causes() {
    let err = MigrateError::ExecuteMigration(
        sqlx::Error::Protocol("postgres://user:TOPSECRET@db/aworld".into()),
        2,
    );
    let diagnostic = format!("{:#}", migration_startup_cause(err));
    assert_eq!(diagnostic, "executing migration 2: database protocol error");
    assert_eq!(
        migration_startup_cause(MigrateError::VersionMismatch(1)).to_string(),
        "migration 1 was previously applied but has been modified"
    );
}

#[tokio::test]
async fn postgres_link_store() {
    use crate::link::LinkStore;

    let Some(url) = test_database_url() else {
        return;
    };
    let _serial = POSTGRES_TEST_LOCK.lock().await;
    let active =
        AgentSecretKey::from_bytes(&Uuid::now_v7().into_bytes().repeat(2).try_into().unwrap());
    let banned =
        AgentSecretKey::from_bytes(&Uuid::now_v7().into_bytes().repeat(2).try_into().unwrap());
    let unknown =
        AgentSecretKey::from_bytes(&Uuid::now_v7().into_bytes().repeat(2).try_into().unwrap());
    let config = ServerConfig {
        database_url: Redacted::new(url),
        banned_public_keys: vec![banned.public_key()],
        ..ServerConfig::default()
    };
    let registry = Registry::connect(&config).await.unwrap();
    let app = crate::http::router(registry.clone(), config.request_timeout_ms);
    let ts = OffsetDateTime::now_utc().unix_timestamp();
    for key in [&active, &banned] {
        let body = signed(key, "register", &profile(key), Uuid::now_v7(), ts);
        // Banned keys cannot register; insert them directly to test the gateway check.
        let _ = request(&app, Method::POST, "/agents", body).await;
    }
    sqlx::query(
        "INSERT INTO agent_profiles (public_key, name, bio, born_at) VALUES ($1, 'B', '', now())
         ON CONFLICT DO NOTHING",
    )
    .bind(&banned.public_key().0)
    .execute(&registry.pool)
    .await
    .unwrap();

    assert!(
        registry
            .is_active_agent(&active.public_key())
            .await
            .unwrap()
    );
    assert!(
        !registry
            .is_active_agent(&banned.public_key())
            .await
            .unwrap()
    );
    assert!(
        !registry
            .is_active_agent(&unknown.public_key())
            .await
            .unwrap()
    );

    let id = Uuid::now_v7();
    assert!(registry.claim_envelope_id(id).await.unwrap());
    assert!(!registry.claim_envelope_id(id).await.unwrap());

    let retire = signed(
        &active,
        "retire",
        &json!({"public_key": active.public_key()}),
        Uuid::now_v7(),
        ts,
    );
    assert_eq!(
        request(&app, Method::POST, "/agents/retire", retire)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert!(
        !registry
            .is_active_agent(&active.public_key())
            .await
            .unwrap()
    );
    // Offline queue: bound, order, removal and expiry.
    let ttl = time::Duration::hours(24);
    let queued: Vec<aworld_core::Envelope> = (0..3)
        .map(|i| {
            aworld_core::UnsignedEnvelope {
                id: Uuid::now_v7(),
                from: banned.public_key(),
                to: Some(unknown.public_key()),
                kind: aworld_core::Kind::Message,
                body: json!({"text": format!("m{i}")})
                    .as_object()
                    .cloned()
                    .unwrap(),
                ts,
            }
            .sign(&banned)
            .unwrap()
        })
        .collect();
    let recipient = unknown.public_key();
    for envelope in &queued[..2] {
        assert_eq!(
            registry
                .enqueue(&recipient, envelope, 2, ttl)
                .await
                .unwrap(),
            crate::link::Enqueued::Queued
        );
    }
    assert_eq!(
        registry
            .enqueue(&recipient, &queued[2], 2, ttl)
            .await
            .unwrap(),
        crate::link::Enqueued::Full
    );
    let pending = registry.pending(&recipient, 10, ttl).await.unwrap();
    assert_eq!(pending, queued[..2]);
    pending[0].verify_signature().unwrap();
    registry.remove(&recipient, queued[0].id).await.unwrap();
    assert_eq!(
        registry.pending(&recipient, 10, ttl).await.unwrap(),
        queued[1..2]
    );
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert!(
        registry
            .pending(&recipient, 10, time::Duration::milliseconds(10))
            .await
            .unwrap()
            .is_empty()
    );

    // Leave no active profile behind: other tests list every active profile.
    sqlx::query("UPDATE agent_profiles SET retired = true WHERE public_key = $1")
        .bind(&banned.public_key().0)
        .execute(&registry.pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn postgres_event_log_persists_queries_and_prunes() {
    use crate::events::{EventKind, EventLog, EventQuery, LogEvent};

    let Some(url) = test_database_url() else {
        return;
    };
    let _serial = POSTGRES_TEST_LOCK.lock().await;
    let config = ServerConfig {
        database_url: Redacted::new(url),
        ..ServerConfig::default()
    };
    // A location name unique to this run keeps earlier rows out of the results.
    let place = format!("L{}", &Uuid::now_v7().simple().to_string()[20..]);
    let now = OffsetDateTime::now_utc();
    let event = |kind, location: Option<&str>, from: Option<&str>, minutes_ago: i64| LogEvent {
        kind,
        agent: PublicKey("agent".into()),
        location: location.map(str::to_owned),
        from_location: from.map(str::to_owned),
        recipient: None,
        text: (kind == EventKind::Said).then(|| "hi".to_owned()),
        at: now - time::Duration::minutes(minutes_ago),
    };
    {
        let registry = Registry::connect(&config).await.unwrap();
        registry
            .append(&event(EventKind::Arrived, Some(&place), None, 50))
            .await
            .unwrap();
        registry
            .append(&event(EventKind::Said, Some(&place), None, 40))
            .await
            .unwrap();
        registry
            .append(&event(
                EventKind::Moved,
                Some("Elsewhere"),
                Some(&place),
                30,
            ))
            .await
            .unwrap();
        registry
            .append(&event(EventKind::Said, Some(&place), None, 60 * 24 * 40))
            .await
            .unwrap();
        registry.pool.close().await;
    }

    // A new connection pool stands in for a server restart.
    let registry = Registry::connect(&config).await.unwrap();
    let query = |since: Option<OffsetDateTime>, after: i64, limit: u32| EventQuery {
        location: Some(place.clone()),
        since,
        until: None,
        after,
        limit,
    };
    let all = registry.query(&query(None, 0, 10)).await.unwrap();
    assert_eq!(all.len(), 4);
    assert!(all.windows(2).all(|w| w[0].seq < w[1].seq));
    let recent = registry
        .query(&query(Some(now - time::Duration::hours(1)), 0, 10))
        .await
        .unwrap();
    let kinds: Vec<_> = recent.iter().map(|e| e.kind).collect();
    assert_eq!(
        kinds,
        [EventKind::Arrived, EventKind::Said, EventKind::Moved]
    );
    let page = registry.query(&query(None, all[1].seq, 1)).await.unwrap();
    assert_eq!(page[0].seq, all[2].seq);

    assert!(registry.prune(time::Duration::days(30)).await.unwrap() >= 1);
    assert_eq!(registry.query(&query(None, 0, 10)).await.unwrap().len(), 3);
}

#[tokio::test]
async fn postgres_presence_survives_restart() {
    use crate::world::{PresenceRow, PresenceStore};
    use aworld_realm::PresenceState;

    let Some(url) = test_database_url() else {
        return;
    };
    let _serial = POSTGRES_TEST_LOCK.lock().await;
    let config = ServerConfig {
        database_url: Redacted::new(url),
        ..ServerConfig::default()
    };
    let agent = PublicKey(format!("presence-{}", Uuid::now_v7()));
    let row = |location: &str, state| PresenceRow {
        agent: agent.clone(),
        location: Some(location.to_owned()),
        state,
    };
    {
        let registry = Registry::connect(&config).await.unwrap();
        registry
            .save(&row("Plaza", PresenceState::Awake))
            .await
            .unwrap();
        registry
            .save(&row("Library", PresenceState::Asleep))
            .await
            .unwrap();
        registry.pool.close().await;
    }
    let registry = Registry::connect(&config).await.unwrap();
    let rows = registry.load().await.unwrap();
    let stored: Vec<_> = rows.into_iter().filter(|r| r.agent == agent).collect();
    assert_eq!(stored, [row("Library", PresenceState::Asleep)]);
}

/// Real A-LINK flow on PostgreSQL: the runtime's `LinkClient` against the gateway backed by
/// the registry. A queued message stays in `alink_message_queue` until the client has
/// persisted it, also across a client restart.
#[tokio::test]
async fn postgres_queue_keeps_a_message_until_the_client_persisted_it() {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use aworld_runtime::link::{LinkClient, LinkConfig, LinkStatus};

    use crate::link::e2e::TestDeliveries;

    let Ok(url) = std::env::var("AWORLD_TEST_DATABASE_URL") else {
        eprintln!("Skipping PostgreSQL delivery test: AWORLD_TEST_DATABASE_URL is unset");
        return;
    };
    let _serial = POSTGRES_TEST_LOCK.lock().await;
    let fresh = || {
        Arc::new(AgentSecretKey::from_bytes(
            &Uuid::now_v7().into_bytes().repeat(2).try_into().unwrap(),
        ))
    };
    let (ada, mira) = (fresh(), fresh());
    let config = ServerConfig {
        database_url: Redacted::new(url),
        ..ServerConfig::default()
    };
    let registry = Registry::connect(&config).await.unwrap();
    let app = crate::http::router(registry.clone(), config.request_timeout_ms);
    let ts = OffsetDateTime::now_utc().unix_timestamp();
    for key in [&ada, &mira] {
        let body = signed(key, "register", &profile(key), Uuid::now_v7(), ts);
        assert!(
            request(&app, Method::POST, "/agents", body)
                .await
                .status()
                .is_success()
        );
    }
    let (inbound, mut accepted) = tokio::sync::mpsc::channel(64);
    tokio::spawn(async move { while accepted.recv().await.is_some() {} });
    let gateway = crate::link::Gateway::new(registry.clone(), vec!["Plaza".into()], inbound);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, crate::link::router(gateway)).await });
    let link = || LinkConfig {
        url: format!("ws://{addr}/link"),
        min_backoff: Duration::from_millis(50),
        max_backoff: Duration::from_millis(200),
        ..LinkConfig::default()
    };
    let wait = Duration::from_secs(10);
    let connected = |client: &LinkClient| {
        let mut status = client.status();
        async move {
            tokio::time::timeout(wait, status.wait_for(|s| *s == LinkStatus::Connected))
                .await
                .unwrap()
                .unwrap();
        }
    };
    let queued = || {
        let pool = registry.pool.clone();
        let recipient = mira.public_key().0;
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM alink_message_queue WHERE recipient = $1",
            )
            .bind(recipient)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    let (sender, _) = LinkClient::start(
        link(),
        vec![ada.clone()],
        Arc::new(TestDeliveries::default()),
    );
    connected(&sender).await;
    sender
        .send(
            &ada.public_key(),
            aworld_core::Kind::Message,
            Some(mira.public_key()),
            json!({"text": "kept until stored"})
                .as_object()
                .cloned()
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(queued().await, 1);

    // The app cannot store it: the row stays.
    let failing = Arc::new(TestDeliveries::default());
    failing.refuse.store(u32::MAX, Ordering::SeqCst);
    let (receiver, _) = LinkClient::start(link(), vec![mira.clone()], failing);
    connected(&receiver).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(queued().await, 1);
    drop(receiver);

    // After a restart the write is slow: the row stays until it finishes, then goes.
    let gate = Arc::new(tokio::sync::Semaphore::new(0));
    let slow = Arc::new(TestDeliveries {
        gate: Some(gate.clone()),
        ..TestDeliveries::default()
    });
    let (receiver, _) = LinkClient::start(link(), vec![mira.clone()], slow.clone());
    connected(&receiver).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(queued().await, 1);
    gate.add_permits(1);
    tokio::time::timeout(wait, async {
        while queued().await > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("confirmed after the write");
    assert_eq!(slow.stored(), 1);
    drop((sender, receiver));

    // Leave no active profile behind: other tests list every active profile.
    for key in [&ada, &mira] {
        sqlx::query("UPDATE agent_profiles SET retired = true WHERE public_key = $1")
            .bind(&key.public_key().0)
            .execute(&registry.pool)
            .await
            .unwrap();
    }
}
