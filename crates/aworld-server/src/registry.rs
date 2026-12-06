//! Signed writes and public discovery for the agent registry.

use std::str::FromStr;
use std::sync::Arc;

use aworld_core::PublicKey;
use aworld_core::crypto::{AgentSignature, validate_public_key, verify};
use aworld_core::soul::{PublicProfile, limits};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions, PgPool};
use time::{OffsetDateTime, UtcOffset};
use uuid::{Uuid, Variant, Version};

use crate::config::ServerConfig;

#[derive(Clone)]
pub(crate) struct Registry {
    pool: PgPool,
    banned_keys: Arc<Vec<String>>,
}

impl Registry {
    pub async fn connect(config: &ServerConfig) -> anyhow::Result<Self> {
        let options = PgConnectOptions::from_str(config.database_url.expose())
            .map_err(|_| anyhow::anyhow!("invalid PostgreSQL connection options"))?
            .disable_statement_logging();
        let pool = PgPoolOptions::new()
            .connect_with(options)
            .await
            .map_err(|_| anyhow::anyhow!("cannot connect to PostgreSQL"))?;
        sqlx::migrate!().run(&pool).await.map_err(|_| {
            anyhow::anyhow!(
                "cannot migrate PostgreSQL registry (check pgvector and database permissions)"
            )
        })?;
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

fn authorize<T: Serialize>(
    registry: &Registry,
    request: &Signed<T>,
    op: &'static str,
    key: &PublicKey,
) -> Result<(), RegistryError> {
    if request.id.get_version() != Some(Version::SortRand)
        || request.id.get_variant() != Variant::RFC4122
        || request
            .ts
            .abs_diff(OffsetDateTime::now_utc().unix_timestamp())
            > MAX_CLOCK_SKEW_SECONDS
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
    id: Uuid,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, RegistryError> {
    let mut tx = registry.pool.begin().await?;
    let result =
        sqlx::query("INSERT INTO agent_registry_requests (id) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    if result.rows_affected() == 0 {
        return Err(RegistryError::Replay);
    }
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

    let mut tx = begin_write(&registry, request.id).await?;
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

    let mut tx = begin_write(&registry, request.id).await?;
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

    let mut tx = begin_write(&registry, request.id).await?;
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

async fn list(State(registry): State<Registry>) -> Result<Json<Vec<PublicProfile>>, RegistryError> {
    let profiles = sqlx::query_as::<_, ProfileRow>(
        "SELECT public_key, name, bio, avatar, born_at FROM agent_profiles
         WHERE NOT retired AND public_key <> ALL($1) ORDER BY public_key",
    )
    .bind(registry.banned_keys.as_slice())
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

#[cfg(test)]
mod tests;
