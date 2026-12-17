use std::path::PathBuf;

use aworld_core::soul::{
    AgentId, BigFive, Drives, Goal, GoalOrigin, GoalStatus, Identity, Meta, MindConfig, Motivation,
    Personality, Priority, PublicKey, SOUL_SCHEMA, Soul,
};
use aworld_runtime::{
    RuntimeConfig, Store as RuntimeStore, StoreError,
    identity::{KEYCHAIN_SERVICE, OsKeychain},
};
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    api,
    store::{self, Store},
};

#[derive(Clone)]
pub(crate) struct AgentStores {
    root: PathBuf,
}

impl AgentStores {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn db_path(&self, workspace: Uuid) -> PathBuf {
        self.root
            .join(workspace.to_string())
            .join(aworld_runtime::store::DB_FILE)
    }

    pub(crate) async fn recover(&self, workspace: Uuid) -> anyhow::Result<usize> {
        use aworld_runtime::lifecycle::{AgentState, TransitionReason};

        let config = RuntimeConfig {
            data_dir: self.root.join(workspace.to_string()),
            resume_awake_on_startup: false,
            ..RuntimeConfig::default()
        };
        let keychain = keychain(workspace);
        let (store, report) = RuntimeStore::open_for_startup(&config, &keychain).await?;
        for agent in &report.agents {
            if matches!(agent.state, Some(AgentState::Awake | AgentState::Paused)) {
                store
                    .transition_agent(
                        agent.id,
                        AgentState::Asleep,
                        TransitionReason::AppClosed,
                        &keychain,
                    )
                    .await?;
            }
        }
        let blocked = report
            .agents
            .iter()
            .filter(|agent| agent.blocked.is_some())
            .count()
            + report.orphaned_birth_keys.len()
            + report.birth_key_check_errors.len();
        store.close().await;
        Ok(blocked)
    }

    pub(crate) async fn open(
        &self,
        workspace: Uuid,
    ) -> Result<(RuntimeStore, RuntimeConfig), StatusCode> {
        let config = RuntimeConfig {
            data_dir: self.root.join(workspace.to_string()),
            ..RuntimeConfig::default()
        };
        let store = RuntimeStore::open(&config.data_dir)
            .await
            .map_err(api::internal)?;
        Ok((store, config))
    }
}

pub(crate) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/workspaces/{workspace}/agents", get(list).post(birth))
        .route(
            "/api/workspaces/{workspace}/agents/{id}",
            get(detail).put(edit),
        )
        .route(
            "/api/workspaces/{workspace}/agents/{id}/export",
            get(export),
        )
        .route(
            "/api/workspaces/{workspace}/agents/import",
            axum::routing::post(import).layer(DefaultBodyLimit::max(2 * 1024 * 1024)),
        )
}

pub(crate) async fn workspace_store(
    accounts: &Store,
    agents: &AgentStores,
    headers: &HeaderMap,
    workspace: Uuid,
) -> Result<(RuntimeStore, RuntimeConfig), StatusCode> {
    authorize(accounts, headers, workspace).await?;
    agents.open(workspace).await
}

pub(crate) fn keychain(workspace: Uuid) -> OsKeychain {
    OsKeychain::with_service(format!("{KEYCHAIN_SERVICE}.web.{workspace}"))
}

pub(crate) async fn authorize(
    accounts: &Store,
    headers: &HeaderMap,
    workspace: Uuid,
) -> Result<(), StatusCode> {
    let token = api::token(headers)?;
    let now = store::now();
    accounts
        .session(token, now)
        .await
        .map_err(api::internal)?
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if !accounts
        .owns(token, &workspace.to_string(), now)
        .await
        .map_err(api::internal)?
    {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(())
}

#[derive(Deserialize)]
struct Profile {
    name: String,
    bio: String,
    version: Option<u64>,
    goal: Option<String>,
}

impl Profile {
    fn apply(self, soul: &mut Soul) -> Result<(), StatusCode> {
        soul.identity.name = self.name.trim().to_owned();
        soul.identity.bio = self.bio.trim().to_owned();
        soul.validate().map_err(|_| StatusCode::BAD_REQUEST)
    }

    fn initial(self) -> Result<Soul, StatusCode> {
        let goal = self
            .goal
            .as_deref()
            .ok_or(StatusCode::BAD_REQUEST)?
            .trim()
            .to_owned();
        let now = OffsetDateTime::now_utc();
        let mut soul = Soul {
            schema: SOUL_SCHEMA.to_owned(),
            identity: Identity {
                agent_id: AgentId::new(),
                public_key: PublicKey("pending-birth".to_owned()),
                name: String::new(),
                bio: String::new(),
                avatar: None,
                born_at: now,
                owner_label: None,
            },
            personality: Personality {
                big_five: BigFive {
                    openness: 50,
                    conscientiousness: 50,
                    extraversion: 50,
                    agreeableness: 50,
                    neuroticism: 50,
                },
                values: vec![],
                style: String::new(),
                quirks: vec![],
            },
            motivation: Motivation {
                goals: vec![Goal {
                    id: Uuid::now_v7(),
                    text: goal,
                    origin: GoalOrigin::User,
                    parent_id: None,
                    priority: Priority::Medium,
                    status: GoalStatus::Active,
                    progress_note: String::new(),
                }],
                drives: Drives {
                    social: 50,
                    curiosity: 50,
                    rest: 0,
                },
            },
            meta: Meta {
                soul_version: 1,
                created_at: now,
                updated_at: now,
                mind: MindConfig {
                    provider: String::new(),
                    chat_model: String::new(),
                    embedding_model: String::new(),
                    fallback: None,
                },
            },
        };
        self.apply(&mut soul)?;
        Ok(soul)
    }
}

#[derive(Serialize)]
struct Agent {
    id: String,
    name: String,
    bio: String,
    version: u64,
}

impl From<Soul> for Agent {
    fn from(soul: Soul) -> Self {
        Self {
            id: soul.identity.agent_id.to_string(),
            name: soul.identity.name,
            bio: soul.identity.bio,
            version: soul.meta.soul_version,
        }
    }
}

async fn list(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path(workspace): Path<Uuid>,
) -> Result<impl IntoResponse, StatusCode> {
    let (store, _) = workspace_store(&accounts, &agents, &headers, workspace).await?;
    let agents: Vec<Agent> = store
        .list_souls()
        .await
        .map_err(api::internal)?
        .into_iter()
        .map(Agent::from)
        .collect();
    Ok(Json(agents))
}

async fn birth(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path(workspace): Path<Uuid>,
    Json(profile): Json<Profile>,
) -> Result<impl IntoResponse, StatusCode> {
    use aworld_runtime::lifecycle::LifecycleError;
    let (store, config) = workspace_store(&accounts, &agents, &headers, workspace).await?;
    let keychain = keychain(workspace);
    let soul = store
        .birth_agent(None, profile.initial()?, &keychain, &config)
        .await
        .map_err(|error| match error {
            LifecycleError::AgentLimit { .. } => StatusCode::CONFLICT,
            _ => StatusCode::SERVICE_UNAVAILABLE,
        })?;
    Ok((StatusCode::CREATED, Json(Agent::from(soul))))
}

pub(crate) async fn load(store: &RuntimeStore, id: AgentId) -> Result<Soul, StatusCode> {
    store
        .get_soul(id)
        .await
        .map_err(api::internal)?
        .ok_or(StatusCode::NOT_FOUND)
}

async fn detail(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
) -> Result<impl IntoResponse, StatusCode> {
    let (store, _) = workspace_store(&accounts, &agents, &headers, workspace).await?;
    Ok(Json(Agent::from(load(&store, id).await?)))
}

async fn edit(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
    Json(profile): Json<Profile>,
) -> Result<impl IntoResponse, StatusCode> {
    let (store, _) = workspace_store(&accounts, &agents, &headers, workspace).await?;
    let mut soul = load(&store, id).await?;
    if profile.version != Some(soul.meta.soul_version) {
        return Err(StatusCode::CONFLICT);
    }
    profile.apply(&mut soul)?;
    store
        .update_soul(&mut soul)
        .await
        .map_err(|err| match err {
            StoreError::Conflict { .. } | StoreError::Duplicate { .. } => StatusCode::CONFLICT,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        })?;
    Ok(Json(Agent::from(soul)))
}

async fn export(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
) -> Result<impl IntoResponse, StatusCode> {
    let (store, _) = workspace_store(&accounts, &agents, &headers, workspace).await?;
    load(&store, id).await?;
    let json = store.export_soul(id).await.map_err(api::internal)?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=agent.soul.json",
            ),
        ],
        json,
    ))
}

async fn import(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path(workspace): Path<Uuid>,
    body: String,
) -> Result<impl IntoResponse, StatusCode> {
    let (store, config) = workspace_store(&accounts, &agents, &headers, workspace).await?;
    let soul = store
        .import_soul(&body, &config)
        .await
        .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    Ok((StatusCode::CREATED, Json(Agent::from(soul))))
}

#[cfg(test)]
mod tests {
    use aworld_runtime::identity::MemoryKeychain;

    use super::*;

    #[tokio::test]
    async fn profile_and_soul_export_survive_reopening_the_workspace() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let stores = AgentStores::new(directory.path().to_owned());
        let workspace = Uuid::now_v7();
        let (store, config) = stores
            .open(workspace)
            .await
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        let draft = Profile {
            name: "Mira".into(),
            bio: "Gardener".into(),
            version: None,
            goal: Some("Tend the garden".into()),
        }
        .initial()
        .map_err(|err| anyhow::anyhow!("{err}"))?;
        let mut soul = store
            .birth_agent(None, draft, &MemoryKeychain::default(), &config)
            .await?;
        let id = soul.identity.agent_id;
        Profile {
            name: "Mira".into(),
            bio: "Botanist".into(),
            version: Some(1),
            goal: None,
        }
        .apply(&mut soul)
        .map_err(|err| anyhow::anyhow!("{err}"))?;
        store.update_soul(&mut soul).await?;
        store.close().await;
        let (reopened, _) = stores
            .open(workspace)
            .await
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        let stored = reopened.get_soul(id).await?.expect("persisted soul");
        assert_eq!(stored.identity.bio, "Botanist");
        assert_eq!(stored.meta.soul_version, 2);
        let export = reopened.export_soul(id).await?;
        let (other, config) = stores
            .open(Uuid::now_v7())
            .await
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        assert!(other.get_soul(id).await?.is_none());
        let imported = other.import_soul(&export, &config).await?;
        assert_eq!(imported, stored);
        reopened.close().await;
        other.close().await;
        Ok(())
    }
}
