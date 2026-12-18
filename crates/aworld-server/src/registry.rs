//! Signed writes and public discovery for the agent registry.

use std::str::FromStr;
use std::sync::Arc;

use anyhow::Context;
use aworld_core::PublicKey;
use aworld_core::crypto::{AgentSignature, validate_public_key, verify};
use aworld_core::soul::{PublicProfile, limits};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::migrate::MigrateError;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool};
use time::{OffsetDateTime, UtcOffset};
use uuid::{Uuid, Variant, Version};

use crate::config::{PG_ACQUIRE_TIMEOUT, ServerConfig};

#[derive(Clone)]
pub(crate) struct Registry {
    pool: PgPool,
    banned_keys: Arc<Vec<String>>,
}

impl Registry {
    pub async fn connect(config: &ServerConfig) -> anyhow::Result<Self> {
        let options = PgConnectOptions::from_str(config.database_url.expose())
            .map_err(|err| database_startup_cause(&err))
            .context("invalid PostgreSQL connection options")?
            .disable_statement_logging();
        let pool = PgPoolOptions::new()
            .acquire_timeout(PG_ACQUIRE_TIMEOUT)
            .connect_with(options)
            .await
            .map_err(|err| database_startup_cause(&err))
            .context("cannot connect to PostgreSQL")?;
        sqlx::migrate!()
            .run(&pool)
            .await
            .map_err(migration_startup_cause)
            .context("cannot migrate PostgreSQL registry")?;
        Ok(Self {
            pool,
            banned_keys: Arc::new(
                config
                    .banned_public_keys
                    .iter()
                    .map(|key| key.0.clone())
                    .collect(),
            ),
        })
    }
}

// Driver messages can contain connection options or values echoed by PostgreSQL.
// Keep only diagnostic fields that cannot contain credentials.
fn database_startup_cause(err: &sqlx::Error) -> anyhow::Error {
    match err {
        sqlx::Error::Database(err) => match err.code() {
            Some(code) => anyhow::anyhow!("PostgreSQL SQLSTATE {code}"),
            None => anyhow::anyhow!("PostgreSQL returned an error without a SQLSTATE"),
        },
        sqlx::Error::Configuration(_) => anyhow::anyhow!("invalid connection configuration"),
        sqlx::Error::Io(err) => anyhow::anyhow!("database I/O error ({:?})", err.kind()),
        sqlx::Error::Tls(_) => anyhow::anyhow!("database TLS error"),
        sqlx::Error::Protocol(_) => anyhow::anyhow!("database protocol error"),
        sqlx::Error::PoolTimedOut => anyhow::anyhow!("database connection pool timed out"),
        _ => anyhow::anyhow!("database driver error"),
    }
}

fn migration_startup_cause(err: MigrateError) -> anyhow::Error {
    match err {
        MigrateError::Execute(err) => database_startup_cause(&err),
        MigrateError::ExecuteMigration(err, version) => {
            database_startup_cause(&err).context(format!("executing migration {version}"))
        }
        MigrateError::VersionMissing(_)
        | MigrateError::VersionMismatch(_)
        | MigrateError::VersionNotPresent(_)
        | MigrateError::VersionTooOld(..)
        | MigrateError::VersionTooNew(..)
        | MigrateError::Dirty(_) => anyhow::anyhow!("{err}"),
        _ => anyhow::anyhow!("migration setup failed"),
    }
}

pub(crate) fn router(registry: Registry) -> Router {
    Router::new()
        .route("/agents", get(list).post(register).put(update))
        .route("/agents/{public_key}", get(lookup))
        .route("/agents/retire", post(retire))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .with_state(registry)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed<T> {
    id: Uuid,
    ts: i64,
    body: T,
    sig: AgentSignature,
}

#[derive(Serialize)]
struct SigningPayload<'a, T> {
    v: &'static str,
    op: &'static str,
    id: Uuid,
    ts: i64,
    body: &'a T,
}

const VERSION: &str = "registry.v1";
const MAX_CLOCK_SKEW_SECONDS: u64 = 60;
// A request dated 60 seconds ahead can remain valid for 120 seconds after acceptance.
// Keep its ID for another 60 seconds beyond that full validity span.
const REPLAY_RETENTION_SECONDS: u64 = 3 * MAX_CLOCK_SKEW_SECONDS;
const REPLAY_PRUNE_BATCH_SIZE: i64 = 1_000;
const DEFAULT_PAGE_LIMIT: i64 = 50;
const MAX_PAGE_LIMIT: i64 = 200;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileUpdate {
    public_key: PublicKey,
    name: String,
    bio: String,
    avatar: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Retirement {
    public_key: PublicKey,
}

#[derive(Debug, thiserror::Error)]
enum RegistryError {
    #[error("invalid registry request")]
    Invalid,
    #[error("invalid signature")]
    Unauthorized,
    #[error("public key is banned")]
    Banned,
    #[error("agent profile not found")]
    Missing,
    #[error("request ID already used")]
    Replay,
    #[error("agent key already registered")]
    Duplicate,
    #[error("registry operation failed")]
    Database(#[from] sqlx::Error),
}

impl IntoResponse for RegistryError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::Invalid => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Banned => StatusCode::FORBIDDEN,
            Self::Missing => StatusCode::NOT_FOUND,
            Self::Replay | Self::Duplicate => StatusCode::CONFLICT,
            Self::Database(err) => {
                // Error details from PostgreSQL can include submitted values.
                let db_error = err.as_database_error();
                tracing::error!(sqlstate = ?db_error.and_then(|err| err.code()), "registry database operation failed");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        (status, self.to_string()).into_response()
    }
}

fn timestamp_is_current(ts: i64) -> bool {
    ts.abs_diff(OffsetDateTime::now_utc().unix_timestamp()) <= MAX_CLOCK_SKEW_SECONDS
}

fn authorize<T: Serialize>(
    registry: &Registry,
    request: &Signed<T>,
    op: &'static str,
    key: &PublicKey,
) -> Result<(), RegistryError> {
    if request.id.get_version() != Some(Version::SortRand)
        || request.id.get_variant() != Variant::RFC4122
        || !timestamp_is_current(request.ts)
    {
        return Err(RegistryError::Invalid);
    }
    let payload = serde_json::to_vec(&SigningPayload {
        v: VERSION,
        op,
        id: request.id,
        ts: request.ts,
        body: &request.body,
    })
    .map_err(|_| RegistryError::Invalid)?;
    verify(key, &payload, &request.sig).map_err(|_| RegistryError::Unauthorized)?;
    if registry.banned_keys.contains(&key.0) {
        return Err(RegistryError::Banned);
    }
    Ok(())
}

fn validate_display(name: &str, bio: &str, avatar: Option<&str>) -> Result<(), RegistryError> {
    let valid = |text: &str, max| !text.contains('\0') && text.chars().count() <= max;
    if name.trim().is_empty()
        || !valid(name, limits::NAME)
        || !valid(bio, limits::BIO)
        || avatar.is_some_and(|value| !valid(value, limits::AVATAR))
    {
        return Err(RegistryError::Invalid);
    }
    Ok(())
}

async fn begin_write(
    registry: &Registry,
    request: &Signed<impl Serialize>,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, RegistryError> {
    let mut tx = registry.pool.begin().await?;
    let result =
        sqlx::query("INSERT INTO agent_registry_requests (id) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(request.id)
            .execute(&mut *tx)
            .await?;
    // A request can age while waiting for a connection or a concurrent insert.
    if !timestamp_is_current(request.ts) {
        return Err(RegistryError::Invalid);
    }
    if result.rows_affected() == 0 {
        return Err(RegistryError::Replay);
    }
    // Limit the work per write, including the first writes after a schema upgrade.
    sqlx::query(
        "DELETE FROM agent_registry_requests WHERE id IN (
            SELECT id FROM agent_registry_requests
            WHERE accepted_at < now() - make_interval(secs => $1)
            ORDER BY accepted_at LIMIT $2 FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(REPLAY_RETENTION_SECONDS as f64)
    .bind(REPLAY_PRUNE_BATCH_SIZE)
    .execute(&mut *tx)
    .await?;
    Ok(tx)
}

async fn register(
    State(registry): State<Registry>,
    Json(request): Json<Signed<PublicProfile>>,
) -> Result<StatusCode, RegistryError> {
    let profile = &request.body;
    authorize(&registry, &request, "register", &profile.public_key)?;
    validate_display(&profile.name, &profile.bio, profile.avatar.as_deref())?;
    // PostgreSQL returns timestamptz in UTC. Keep that value representable as RFC 3339.
    let born_at = profile
        .born_at
        .checked_to_offset(UtcOffset::UTC)
        .filter(|date| (0..=9999).contains(&date.year()))
        .ok_or(RegistryError::Invalid)?;

    let mut tx = begin_write(&registry, &request).await?;
    let result = sqlx::query(
        "INSERT INTO agent_profiles (public_key, name, bio, avatar, born_at)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (public_key) DO NOTHING",
    )
    .bind(&profile.public_key.0)
    .bind(&profile.name)
    .bind(&profile.bio)
    .bind(&profile.avatar)
    .bind(born_at)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(RegistryError::Duplicate);
    }
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

async fn update(
    State(registry): State<Registry>,
    Json(request): Json<Signed<ProfileUpdate>>,
) -> Result<StatusCode, RegistryError> {
    let profile = &request.body;
    authorize(&registry, &request, "update", &profile.public_key)?;
    validate_display(&profile.name, &profile.bio, profile.avatar.as_deref())?;

    let mut tx = begin_write(&registry, &request).await?;
    let result = sqlx::query(
        "UPDATE agent_profiles SET name = $2, bio = $3, avatar = $4
         WHERE public_key = $1 AND NOT retired",
    )
    .bind(&profile.public_key.0)
    .bind(&profile.name)
    .bind(&profile.bio)
    .bind(&profile.avatar)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(RegistryError::Missing);
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn retire(
    State(registry): State<Registry>,
    Json(request): Json<Signed<Retirement>>,
) -> Result<StatusCode, RegistryError> {
    let key = &request.body.public_key;
    authorize(&registry, &request, "retire", key)?;

    let mut tx = begin_write(&registry, &request).await?;
    let result = sqlx::query(
        "UPDATE agent_profiles SET retired = true WHERE public_key = $1 AND NOT retired",
    )
    .bind(&key.0)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() == 0 {
        return Err(RegistryError::Missing);
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

type ProfileRow = (String, String, String, Option<String>, OffsetDateTime);

fn public_profile((key, name, bio, avatar, born_at): ProfileRow) -> PublicProfile {
    PublicProfile {
        public_key: PublicKey(key),
        name,
        bio,
        avatar,
        born_at,
    }
}

#[derive(Deserialize)]
struct AgentPage {
    limit: Option<i64>,
    after: Option<String>,
}

async fn list(
    State(registry): State<Registry>,
    Query(page): Query<AgentPage>,
) -> Result<Json<Vec<PublicProfile>>, RegistryError> {
    let limit = page.limit.unwrap_or(DEFAULT_PAGE_LIMIT);
    if limit <= 0 {
        return Err(RegistryError::Invalid);
    }
    let after = match page.after {
        Some(cursor) => {
            let key = PublicKey(cursor);
            validate_public_key(&key).map_err(|_| RegistryError::Invalid)?;
            key.0
        }
        None => String::new(),
    };
    let profiles = sqlx::query_as::<_, ProfileRow>(
        "SELECT public_key, name, bio, avatar, born_at FROM agent_profiles
         WHERE public_key > $2 AND NOT retired AND public_key <> ALL($1)
         ORDER BY public_key LIMIT $3",
    )
    .bind(registry.banned_keys.as_slice())
    .bind(after)
    .bind(limit.min(MAX_PAGE_LIMIT))
    .fetch_all(&registry.pool)
    .await?;
    Ok(Json(profiles.into_iter().map(public_profile).collect()))
}

async fn lookup(
    State(registry): State<Registry>,
    Path(public_key): Path<String>,
) -> Result<Json<PublicProfile>, RegistryError> {
    let key = PublicKey(public_key);
    validate_public_key(&key).map_err(|_| RegistryError::Invalid)?;
    if registry.banned_keys.contains(&key.0) {
        return Err(RegistryError::Missing);
    }
    let profile = sqlx::query_as::<_, ProfileRow>(
        "SELECT public_key, name, bio, avatar, born_at FROM agent_profiles
         WHERE public_key = $1 AND NOT retired",
    )
    .bind(key.0)
    .fetch_optional(&registry.pool)
    .await?
    .ok_or(RegistryError::Missing)?;
    Ok(Json(public_profile(profile)))
}

impl crate::link::LinkStore for Registry {
    async fn is_active_agent(&self, key: &PublicKey) -> Result<bool, ()> {
        if self.banned_keys.contains(&key.0) {
            return Ok(false);
        }
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM agent_profiles WHERE public_key = $1 AND NOT retired)",
        )
        .bind(&key.0)
        .fetch_one(&self.pool)
        .await
        .map_err(|err| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "a-link agent lookup failed");
        })
    }

    async fn claim_envelope_id(&self, id: Uuid) -> Result<bool, ()> {
        let log = |err: sqlx::Error| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "a-link replay check failed");
        };
        let mut tx = self.pool.begin().await.map_err(log)?;
        let inserted =
            sqlx::query("INSERT INTO alink_envelope_ids (id) VALUES ($1) ON CONFLICT DO NOTHING")
                .bind(id)
                .execute(&mut *tx)
                .await
                .map_err(log)?
                .rows_affected()
                == 1;
        sqlx::query(
            "DELETE FROM alink_envelope_ids WHERE id IN (
                SELECT id FROM alink_envelope_ids
                WHERE accepted_at < now() - make_interval(secs => $1)
                ORDER BY accepted_at LIMIT $2 FOR UPDATE SKIP LOCKED
             )",
        )
        .bind(REPLAY_RETENTION_SECONDS as f64)
        .bind(REPLAY_PRUNE_BATCH_SIZE)
        .execute(&mut *tx)
        .await
        .map_err(log)?;
        tx.commit().await.map_err(log)?;
        Ok(inserted)
    }

    async fn enqueue(
        &self,
        recipient: &PublicKey,
        envelope: &aworld_core::Envelope,
        max: u32,
        ttl: time::Duration,
    ) -> Result<crate::link::Enqueued, ()> {
        let log = |err: sqlx::Error| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "a-link enqueue failed");
        };
        let json = serde_json::to_string(envelope).map_err(|_| ())?;
        let mut tx = self.pool.begin().await.map_err(log)?;
        // Serialise writers per recipient so the bound holds under concurrency.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
            .bind(&recipient.0)
            .execute(&mut *tx)
            .await
            .map_err(log)?;
        expire_queue(&mut tx, recipient, ttl).await.map_err(log)?;
        let queued: i64 =
            sqlx::query_scalar("SELECT count(*) FROM alink_message_queue WHERE recipient = $1")
                .bind(&recipient.0)
                .fetch_one(&mut *tx)
                .await
                .map_err(log)?;
        if queued >= i64::from(max) {
            return Ok(crate::link::Enqueued::Full);
        }
        sqlx::query(
            "INSERT INTO alink_message_queue (recipient, id, envelope) VALUES ($1, $2, $3)",
        )
        .bind(&recipient.0)
        .bind(envelope.id)
        .bind(json)
        .execute(&mut *tx)
        .await
        .map_err(log)?;
        tx.commit().await.map_err(log)?;
        Ok(crate::link::Enqueued::Queued)
    }

    async fn pending(
        &self,
        recipient: &PublicKey,
        limit: u32,
        ttl: time::Duration,
    ) -> Result<Vec<aworld_core::Envelope>, ()> {
        let log = |err: sqlx::Error| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "a-link queue read failed");
        };
        let mut tx = self.pool.begin().await.map_err(log)?;
        expire_queue(&mut tx, recipient, ttl).await.map_err(log)?;
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT envelope FROM alink_message_queue WHERE recipient = $1 ORDER BY seq LIMIT $2",
        )
        .bind(&recipient.0)
        .bind(i64::from(limit))
        .fetch_all(&mut *tx)
        .await
        .map_err(log)?;
        tx.commit().await.map_err(log)?;
        Ok(rows
            .iter()
            .filter_map(|json| serde_json::from_str(json).ok())
            .filter_map(|value| aworld_core::Envelope::from_value(value).ok())
            .collect())
    }

    async fn remove(&self, recipient: &PublicKey, id: Uuid) -> Result<(), ()> {
        sqlx::query("DELETE FROM alink_message_queue WHERE recipient = $1 AND id = $2")
            .bind(&recipient.0)
            .bind(id)
            .execute(&self.pool)
            .await
            .map(|_| ())
            .map_err(|err| {
                tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "a-link queue removal failed");
            })
    }
}

impl crate::events::EventLog for Registry {
    async fn append(&self, event: &crate::events::LogEvent) -> Result<i64, ()> {
        sqlx::query_scalar(
            "INSERT INTO realm_event_log (kind, agent, location, from_location, recipient, text, at)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING seq",
        )
        .bind(event.kind.as_str())
        .bind(&event.agent.0)
        .bind(event.location.as_deref())
        .bind(event.from_location.as_deref())
        .bind(event.recipient.as_ref().map(|r| r.0.as_str()))
        .bind(event.text.as_deref())
        .bind(event.at)
        .fetch_one(&self.pool)
        .await
        .map_err(|err| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "event log append failed");
        })
    }

    async fn query(
        &self,
        query: &crate::events::EventQuery,
    ) -> Result<Vec<crate::events::LoggedEvent>, ()> {
        type EventRow = (
            i64,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            OffsetDateTime,
        );
        let rows: Vec<EventRow> = sqlx::query_as(
            "SELECT seq, kind, agent, location, from_location, recipient, text, at
             FROM realm_event_log
             WHERE seq > $1
               AND ($2::text IS NULL OR location = $2 OR from_location = $2)
               AND ($3::timestamptz IS NULL OR at >= $3)
               AND ($4::timestamptz IS NULL OR at < $4)
             ORDER BY seq LIMIT $5",
        )
        .bind(query.after)
        .bind(query.location.as_deref())
        .bind(query.since)
        .bind(query.until)
        .bind(i64::from(query.limit))
        .fetch_all(&self.pool)
        .await
        .map_err(|err| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "event log query failed");
        })?;
        Ok(rows
            .into_iter()
            .filter_map(|(seq, kind, agent, location, from, to, text, at)| {
                Some(crate::events::LoggedEvent {
                    seq,
                    kind: crate::events::EventKind::parse(&kind)?,
                    agent: PublicKey(agent),
                    location,
                    from,
                    to: to.map(PublicKey),
                    text,
                    at: at.to_offset(UtcOffset::UTC),
                })
            })
            .collect())
    }

    async fn prune(&self, age: time::Duration) -> Result<u64, ()> {
        sqlx::query("DELETE FROM realm_event_log WHERE at < now() - make_interval(secs => $1)")
            .bind(age.as_seconds_f64())
            .execute(&self.pool)
            .await
            .map(|result| result.rows_affected())
            .map_err(|err| {
                tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "event log prune failed");
            })
    }
}

impl crate::world::PresenceStore for Registry {
    async fn load(&self) -> Result<Vec<crate::world::PresenceRow>, ()> {
        let rows: Vec<(String, Option<String>, String)> =
            sqlx::query_as("SELECT public_key, location, state FROM agent_presence")
                .fetch_all(&self.pool)
                .await
                .map_err(|err| {
                    tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "presence load failed");
                })?;
        Ok(rows
            .into_iter()
            .filter_map(|(key, location, state)| {
                let state = match state.as_str() {
                    "awake" => aworld_realm::PresenceState::Awake,
                    "paused" => aworld_realm::PresenceState::Paused,
                    "asleep" => aworld_realm::PresenceState::Asleep,
                    _ => return None,
                };
                Some(crate::world::PresenceRow {
                    agent: PublicKey(key),
                    location,
                    state,
                })
            })
            .collect())
    }

    async fn save(&self, row: &crate::world::PresenceRow) -> Result<(), ()> {
        let state = match row.state {
            aworld_realm::PresenceState::Awake => "awake",
            aworld_realm::PresenceState::Paused => "paused",
            aworld_realm::PresenceState::Asleep => "asleep",
        };
        sqlx::query(
            "INSERT INTO agent_presence (public_key, location, state) VALUES ($1, $2, $3)
             ON CONFLICT (public_key) DO UPDATE
             SET location = excluded.location, state = excluded.state, updated_at = now()",
        )
        .bind(&row.agent.0)
        .bind(row.location.as_deref())
        .bind(state)
        .execute(&self.pool)
        .await
        .map(|_| ())
        .map_err(|err| {
            tracing::error!(sqlstate = ?err.as_database_error().and_then(|e| e.code()), "presence save failed");
        })
    }
}

async fn expire_queue(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    recipient: &PublicKey,
    ttl: time::Duration,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM alink_message_queue
         WHERE recipient = $1 AND enqueued_at < now() - make_interval(secs => $2)",
    )
    .bind(&recipient.0)
    .bind(ttl.as_seconds_f64())
    .execute(&mut **tx)
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests;
