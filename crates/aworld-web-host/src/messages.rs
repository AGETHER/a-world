use aworld_core::soul::AgentId;
use aworld_runtime::{Direction, HistoryEntry, MessageKind};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    agents::{self, AgentStores},
    api,
    store::Store,
};

pub(crate) fn routes() -> Router<Store> {
    Router::new().route(
        "/api/workspaces/{workspace}/agents/{agent}/messages",
        get(history),
    )
}

#[derive(Serialize)]
struct MessageRow {
    #[serde(flatten)]
    entry: HistoryEntry,
    receipt: &'static str,
}

#[derive(Serialize)]
struct Messages {
    pending: u64,
    history: Vec<MessageRow>,
}

async fn history(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
) -> Result<Json<Messages>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    agents::load(&store, id).await?;
    let inbox = store.message_inbox();
    let pending = inbox.pending_count(id).await.map_err(api::internal)?;
    let entries = store
        .message_history()
        .list(id, None, 50)
        .await
        .map_err(api::internal)?;
    let mut history = Vec::with_capacity(entries.len());
    for entry in entries {
        let receipt = match (entry.direction, entry.kind) {
            (Direction::In, MessageKind::Message) => match inbox
                .is_consumed(id, entry.id)
                .await
                .map_err(api::internal)?
            {
                Some(false) => "stored",
                Some(true) => "consumed",
                None => "recorded",
            },
            (Direction::Out, _) => "sent",
            (Direction::In, _) => "recorded",
        };
        history.push(MessageRow { entry, receipt });
    }
    Ok(Json(Messages { pending, history }))
}
