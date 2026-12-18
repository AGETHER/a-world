use aworld_core::{
    memory::{Embedding, Memory, MemoryId, MemoryKind},
    motivation::Actor,
    soul::{AgentId, Goal, GoalOrigin, GoalStatus, Priority, Soul},
};
use aworld_runtime::{MemoryRetriever, MemoryStoreError, StoreError};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    agents::{self, AgentStores},
    api,
    providers::ModelKeys,
    store::Store,
};

pub(crate) fn routes() -> Router<Store> {
    Router::new()
        .route(
            "/api/workspaces/{workspace}/agents/{agent}/goals",
            get(goals),
        )
        .route(
            "/api/workspaces/{workspace}/agents/{agent}/goals/{goal}",
            put(save_goal),
        )
        .route(
            "/api/workspaces/{workspace}/agents/{agent}/memories",
            get(memories),
        )
        .route(
            "/api/workspaces/{workspace}/agents/{agent}/memories/{memory}",
            put(save_fact),
        )
        .route(
            "/api/workspaces/{workspace}/agents/{agent}/recall",
            post(recall),
        )
}

#[derive(Serialize)]
struct Goals {
    version: u64,
    goals: Vec<Goal>,
}

impl From<Soul> for Goals {
    fn from(soul: Soul) -> Self {
        Self {
            version: soul.meta.soul_version,
            goals: soul.motivation.goals,
        }
    }
}

async fn goals(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
) -> Result<Json<Goals>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    Ok(Json(agents::load(&store, id).await?.into()))
}

#[derive(Deserialize)]
struct GoalEdit {
    version: u64,
    text: String,
    priority: Priority,
    status: GoalStatus,
}

async fn save_goal(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id, goal_id)): Path<(Uuid, AgentId, Uuid)>,
    Json(input): Json<GoalEdit>,
) -> Result<Json<Goals>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    let mut soul = agents::load(&store, id).await?;
    let goal = soul
        .motivation
        .goals
        .iter()
        .find(|goal| goal.id == goal_id)
        .ok_or(StatusCode::NOT_FOUND)?;
    let text = input.text.trim();
    if goal.origin != GoalOrigin::User {
        return Err(StatusCode::FORBIDDEN);
    }
    if goal.text == text && goal.status == input.status && goal.priority == input.priority {
        return Ok(Json(soul.into()));
    }
    if soul.meta.soul_version != input.version {
        return Err(StatusCode::CONFLICT);
    }
    soul.motivation
        .set_status(goal_id, input.status, Actor::User)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    let goal = soul
        .motivation
        .goals
        .iter_mut()
        .find(|goal| goal.id == goal_id)
        .ok_or(StatusCode::NOT_FOUND)?;
    goal.text = text.to_owned();
    goal.priority = input.priority;
    match store.update_soul(&mut soul).await {
        Ok(()) => Ok(Json(soul.into())),
        Err(StoreError::Invalid(_)) => Err(StatusCode::BAD_REQUEST),
        Err(StoreError::Conflict { .. } | StoreError::ReadOnly(_)) => Err(StatusCode::CONFLICT),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

#[derive(Serialize)]
struct MemoryView {
    id: MemoryId,
    kind: MemoryKind,
    content: String,
    importance: u8,
    created_at: String,
}

impl TryFrom<Memory> for MemoryView {
    type Error = StatusCode;

    fn try_from(record: Memory) -> Result<Self, Self::Error> {
        Ok(Self {
            id: record.id,
            kind: record.kind,
            content: record.content,
            importance: record.importance,
            created_at: record.created_at.format(&Rfc3339).map_err(api::internal)?,
        })
    }
}

#[derive(Default, Deserialize)]
struct Page {
    #[serde(default)]
    q: String,
    #[serde(default)]
    offset: u32,
}

async fn memories(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
    Query(page): Query<Page>,
) -> Result<Json<Vec<MemoryView>>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    agents::load(&store, id).await?;
    if page.q.chars().count() > 200 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let records = store
        .memories()
        .search_memory_page(id, &page.q, page.offset)
        .await
        .map_err(api::internal)?;
    records
        .into_iter()
        .map(MemoryView::try_from)
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}

#[derive(Deserialize)]
struct Fact {
    content: String,
}

async fn save_fact(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id, memory_id)): Path<(Uuid, AgentId, MemoryId)>,
    Json(input): Json<Fact>,
) -> Result<Json<MemoryView>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    agents::load(&store, id).await?;
    let record = Memory {
        id: memory_id,
        agent_id: id,
        kind: MemoryKind::Fact,
        content: input.content.trim().to_owned(),
        embedding: None,
        importance: 5,
        created_at: OffsetDateTime::now_utc(),
        last_accessed_at: None,
        subjects: vec![],
        source_ids: vec![],
    };
    let memories = store.memories();
    let result = match memories.insert_memory(&record).await {
        Ok(()) => record,
        Err(MemoryStoreError::DuplicateMemory(_)) => {
            let matched = memories
                .get_memory(memory_id)
                .await
                .map_err(api::internal)?;
            matched
                .filter(|memory| {
                    memory.agent_id == id
                        && memory.kind == MemoryKind::Fact
                        && memory.content == record.content
                })
                .ok_or(StatusCode::CONFLICT)?
        }
        Err(MemoryStoreError::Invalid(_)) => return Err(StatusCode::BAD_REQUEST),
        Err(_) => return Err(StatusCode::INTERNAL_SERVER_ERROR),
    };
    MemoryView::try_from(result).map(Json)
}

#[derive(Deserialize)]
struct Recall {
    query: String,
}

async fn recall(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
    Extension(keys): Extension<ModelKeys>,
    Json(input): Json<Recall>,
) -> Result<Json<Vec<MemoryView>>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    let soul = agents::load(&store, id).await?;
    let query = input.query.trim();
    if query.is_empty() || query.chars().count() > 200 {
        return Err(StatusCode::BAD_REQUEST);
    }
    let models = keys.build().map_err(|_| StatusCode::PRECONDITION_FAILED)?;
    if soul.meta.mind != models.mind {
        return Err(StatusCode::PRECONDITION_FAILED);
    }
    let vectors = models
        .embed
        .embed(&[query.to_owned()])
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    let [values]: [_; 1] = vectors.try_into().map_err(|_| StatusCode::BAD_GATEWAY)?;
    let embedding =
        Embedding::new(models.mind.embedding_model, values).map_err(|_| StatusCode::BAD_GATEWAY)?;
    let results = MemoryRetriever::new(store.memories())
        .retrieve(id, &embedding, &[])
        .await
        .map_err(api::internal)?;
    results
        .memories
        .into_iter()
        .map(|item| MemoryView::try_from(item.memory))
        .collect::<Result<Vec<_>, _>>()
        .map(Json)
}
