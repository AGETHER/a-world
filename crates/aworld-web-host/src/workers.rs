use std::{collections::HashMap, sync::Arc, time::Duration};

use aworld_core::soul::{AgentId, MindConfig};
use aworld_mind::{LlmProvider, OpenAiCompatibleProvider};
use aworld_runtime::{
    AgentLoop, AgentLoopConfig, LinkRealm, Runner, RunnerAgent, RuntimeConfig, SandboxRealm,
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
    shared::{Connection, SharedRealm},
    store::Store,
};

type WorkspaceCells = HashMap<Uuid, Arc<OnceCell<Workspace>>>;

#[derive(Clone, Default)]
pub(crate) struct Workers(Arc<Mutex<WorkspaceCells>>);

impl Workers {
    pub(crate) async fn sandbox_snapshot(
        &self,
        workspace: Uuid,
    ) -> Option<aworld_realm::RealmState> {
        self.0.lock().await.get(&workspace)?.get()?.realm.state()
    }
}

struct Workspace {
    store: RuntimeStore,
    config: RuntimeConfig,
    keychain: OsKeychain,
    realm: Arc<SandboxRealm>,
    shared: Option<SharedRealm>,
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
            shared: SharedRealm::configured()?,
        })
    })
    .await?;
    Ok(cell)
}

#[derive(Serialize)]
struct RuntimeStatus {
    state: &'static str,
    running: bool,
    mode: &'static str,
    error: Option<&'static str>,
}

fn response(state: AgentState, worker: &Worker, shared: bool) -> RuntimeStatus {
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
        mode: if shared { "shared" } else { "sandbox" },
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
        response(state, &*worker.lock().await, workspace.shared.is_some())
    } else {
        response(state, &Worker::default(), workspace.shared.is_some())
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
        let key = soul.identity.public_key.clone();
        let store = workspace.store.clone();
        let driver = if let Some(shared) = &workspace.shared {
            let (connection, sink) = shared.connect(&store, &workspace.keychain, &soul).await?;
            let agent = AgentLoop::new(
                id,
                store.clone(),
                provider.clone(),
                provider,
                sink,
                loop_config,
            )
            .map_err(api::internal)?;
            let mut runner = Runner::new(
                connection.realm.clone(),
                store,
                vec![RunnerAgent::new(id, key, agent)],
            );
            runner.goal_due_on = Some(1);
            Driver::Shared(Box::new(runner), connection)
        } else {
            let agent = AgentLoop::new(
                id,
                store.clone(),
                provider.clone(),
                provider,
                workspace.realm.clone(),
                loop_config,
            )
            .map_err(api::internal)?;
            let mut runner = Runner::new(
                workspace.realm.clone(),
                store,
                vec![RunnerAgent::new(id, key, agent)],
            );
            runner.goal_due_on = Some(1);
            Driver::Sandbox(Box::new(runner))
        };
        Some(driver)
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
        if workspace.shared.is_none() {
            workspace
                .realm
                .join(id, soul.identity.public_key.clone(), None);
        }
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
    if workspace.shared.is_none() {
        workspace
            .realm
            .set_paused(&soul.identity.public_key, target == AgentState::Paused);
    }
    Ok(Json(response(target, &guard, workspace.shared.is_some())))
}

enum Driver {
    Sandbox(Box<Runner<SandboxRealm>>),
    Shared(Box<Runner<LinkRealm>>, Connection),
}

async fn drive(
    workspace: Arc<OnceCell<Workspace>>,
    worker: Arc<Mutex<Worker>>,
    id: AgentId,
    mut driver: Driver,
) {
    let Some(workspace) = workspace.get() else {
        return;
    };
    let mut timer = tokio::time::interval(Duration::from_secs(10));
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut tick = 0u64;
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
        if let Driver::Shared(_, connection) = &driver
            && !connection.ready()
        {
            worker.failure = Some("Connecting to the shared realm.");
            continue;
        }
        tick = tick.saturating_add(1);
        let result = match &mut driver {
            Driver::Sandbox(runner) => runner.tick(tick).await,
            Driver::Shared(runner, _) => runner.tick(tick).await,
        };
        match result {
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
