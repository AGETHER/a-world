use std::{collections::HashMap, sync::Arc, time::Duration};

use aworld_core::soul::{AgentId, MindConfig};
use aworld_mind::{LlmProvider, OpenAiCompatibleProvider};
use aworld_runtime::{
    AgentLoop, AgentLoopConfig, Runner, RunnerAgent, RuntimeConfig, SandboxRealm,
    Store as RuntimeStore,
    identity::OsKeychain,
    lifecycle::{AgentState, TransitionReason},
};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{Mutex, OnceCell},
    task::JoinHandle,
};
use uuid::Uuid;

use crate::{
    agents::{self, AgentStores},
    api,
    store::Store,
};

type WorkspaceCells = HashMap<Uuid, Arc<OnceCell<Workspace>>>;

#[derive(Clone, Default)]
pub(crate) struct Workers(Arc<Mutex<WorkspaceCells>>);

struct Workspace {
    store: RuntimeStore,
    config: RuntimeConfig,
    keychain: OsKeychain,
    realm: Arc<SandboxRealm>,
    entries: Mutex<HashMap<AgentId, Arc<Mutex<Worker>>>>,
}

#[derive(Default)]
struct Worker {
    task: Option<JoinHandle<()>>,
    failure: Option<&'static str>,
}

impl Worker {
    fn running(&self) -> bool {
        self.task.as_ref().is_some_and(|task| !task.is_finished())
    }
}

async fn workspace(
    workers: &Workers,
    accounts: &Store,
    agents: &AgentStores,
    headers: &HeaderMap,
    id: Uuid,
) -> Result<Arc<OnceCell<Workspace>>, StatusCode> {
    agents::authorize(accounts, headers, id).await?;
    let cell = {
        let mut workspaces = workers.0.lock().await;
        workspaces.entry(id).or_default().clone()
    };
    cell.get_or_try_init(|| async {
        let (store, config) = agents.open(id).await?;
        let keychain = agents::keychain(id);
        store
            .recover_startup(&config, &keychain)
            .await
            .map_err(api::internal)?;
        for soul in store.list_souls().await.map_err(api::internal)? {
            let id = soul.identity.agent_id;
            if matches!(
                store.agent_state(id).await.map_err(api::internal)?,
                Some(AgentState::Awake | AgentState::Paused)
            ) {
                store
                    .transition_agent(
                        id,
                        AgentState::Asleep,
                        TransitionReason::AppClosed,
                        &keychain,
                    )
                    .await
                    .map_err(api::internal)?;
            }
        }
        Ok::<_, StatusCode>(Workspace {
            store,
            config,
            keychain,
            realm: Arc::new(SandboxRealm::new(aworld_realm::Locations::default())),
            entries: Mutex::default(),
        })
    })
    .await?;
    Ok(cell)
}

#[derive(Serialize)]
struct RuntimeStatus {
    state: &'static str,
    running: bool,
    error: Option<&'static str>,
}

fn response(state: AgentState, worker: &Worker) -> RuntimeStatus {
    let state = match state {
        AgentState::Draft => "draft",
        AgentState::Born => "born",
        AgentState::Awake => "awake",
        AgentState::Paused => "paused",
        AgentState::Asleep => "asleep",
        AgentState::Retired => "retired",
        AgentState::Deleted => "deleted",
    };
    RuntimeStatus {
        state,
        running: worker.running(),
        error: worker.failure,
    }
}

pub(crate) fn routes() -> Router<Store> {
    Router::new().route(
        "/api/workspaces/{workspace}/agents/{agent}/runtime",
        get(status).post(action),
    )
}

async fn status(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    Extension(workers): Extension<Workers>,
    headers: HeaderMap,
    Path((workspace_id, id)): Path<(Uuid, AgentId)>,
) -> Result<Json<RuntimeStatus>, StatusCode> {
    let cell = workspace(&workers, &accounts, &agents, &headers, workspace_id).await?;
    let workspace = cell.get().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let state = workspace
        .store
        .agent_state(id)
        .await
        .map_err(api::internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let worker = workspace.entries.lock().await.get(&id).cloned();
    Ok(Json(if let Some(worker) = worker {
        response(state, &*worker.lock().await)
    } else {
        response(state, &Worker::default())
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Command {
    Start,
    Pause,
    Resume,
    Stop,
}

pub(crate) fn provider() -> Result<(Arc<dyn LlmProvider>, MindConfig), StatusCode> {
    let read = |name| std::env::var(name).map_err(|_| StatusCode::PRECONDITION_FAILED);
    let url = read("AWORLD_WEB_MODEL_URL")?;
    let model = read("AWORLD_WEB_CHAT_MODEL")?;
    let embedding = read("AWORLD_WEB_EMBEDDING_MODEL")?;
    let provider = OpenAiCompatibleProvider::new(
        url,
        Some(model.clone()),
        Some(embedding.clone()),
        None,
        Duration::from_secs(20),
    )
    .map_err(|_| StatusCode::PRECONDITION_FAILED)?;
    Ok((
        Arc::new(provider),
        MindConfig {
            provider: "web-host".into(),
            chat_model: model,
            embedding_model: embedding,
            fallback: None,
        },
    ))
}

async fn action(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    Extension(workers): Extension<Workers>,
    headers: HeaderMap,
    Path((workspace_id, id)): Path<(Uuid, AgentId)>,
    Json(command): Json<Command>,
) -> Result<Json<RuntimeStatus>, StatusCode> {
    let cell = workspace(&workers, &accounts, &agents, &headers, workspace_id).await?;
    let workspace = cell.get().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let mut soul = agents::load(&workspace.store, id).await?;
    let worker = workspace
        .entries
        .lock()
        .await
        .entry(id)
        .or_default()
        .clone();
    let mut guard = worker.lock().await;
    let state = workspace
        .store
        .agent_state(id)
        .await
        .map_err(api::internal)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let (target, reason) = match (command, state) {
        (Command::Start, AgentState::Born) => (AgentState::Awake, TransitionReason::FirstWake),
        (Command::Start, AgentState::Asleep) => (AgentState::Awake, TransitionReason::UserWake),
        (Command::Pause, AgentState::Awake) => (AgentState::Paused, TransitionReason::UserPause),
        (Command::Resume, AgentState::Paused) if guard.running() => {
            (AgentState::Awake, TransitionReason::UserResume)
        }
        (Command::Stop, AgentState::Awake | AgentState::Paused) => {
            (AgentState::Asleep, TransitionReason::UserSleep)
        }
        _ => return Err(StatusCode::CONFLICT),
    };
    let starts = matches!(
        reason,
        TransitionReason::FirstWake | TransitionReason::UserWake
    );
    let runner = if starts {
        let (provider, mind) = provider()?;
        if soul.meta.mind.provider.is_empty() {
            soul.meta.mind = mind;
            workspace
                .store
                .update_soul(&mut soul)
                .await
                .map_err(api::internal)?;
        } else if soul.meta.mind != mind {
            return Err(StatusCode::PRECONDITION_FAILED);
        }
        let loop_config = AgentLoopConfig::from_budgets(&workspace.config.budgets);
        let agent_loop = AgentLoop::new(
            id,
            workspace.store.clone(),
            provider.clone(),
            provider,
            workspace.realm.clone(),
            loop_config,
        )
        .map_err(api::internal)?;
        Some(Runner::new(
            workspace.realm.clone(),
            workspace.store.clone(),
            vec![RunnerAgent::new(
                id,
                soul.identity.public_key.clone(),
                agent_loop,
            )],
        ))
    } else {
        None
    };
    workspace
        .store
        .transition_agent(id, target, reason, &workspace.keychain)
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    if let Some(runner) = runner {
        guard.failure = None;
        workspace.realm.join(id, soul.identity.public_key, None);
        guard.task = Some(tokio::spawn(drive(
            cell.clone(),
            worker.clone(),
            id,
            runner,
        )));
    } else if target == AgentState::Asleep {
        if let Some(task) = guard.task.take() {
            task.abort();
        }
        workspace.realm.leave(&soul.identity.public_key);
        guard.failure = None;
    }
    Ok(Json(response(target, &guard)))
}

async fn drive(
    workspace: Arc<OnceCell<Workspace>>,
    worker: Arc<Mutex<Worker>>,
    id: AgentId,
    mut runner: Runner<SandboxRealm>,
) {
    let Some(workspace) = workspace.get() else {
        return;
    };
    let mut timer = tokio::time::interval(Duration::from_secs(10));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tick = 0u64;
    runner.goal_due_on = Some(1);
    loop {
        timer.tick().await;
        let mut worker = worker.lock().await;
        match workspace.store.agent_state(id).await {
            Ok(Some(AgentState::Paused)) => continue,
            Ok(Some(AgentState::Awake)) => {}
            Ok(_) => return,
            Err(_) => {
                worker.failure = Some("The agent state could not be loaded.");
                return;
            }
        }
        tick = tick.saturating_add(1);
        match runner.tick(tick).await {
            Ok(steps) => {
                worker.failure = steps
                    .iter()
                    .any(|step| step.outcome.provider_error.is_some())
                    .then_some("The configured model provider could not complete the last step.");
            }
            Err(_) => {
                worker.failure = Some(
                    "The agent runtime could not complete a step. Stop it and check local storage.",
                );
                return;
            }
        }
    }
}
