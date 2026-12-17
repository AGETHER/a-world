use std::collections::HashMap;

use aworld_core::{
    memory::RelationshipRecord,
    soul::{AgentId, PublicProfile},
};
use aworld_runtime::{Direction, MessageKind};
use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    routing::get,
};
use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::{
    agents::{self, AgentStores},
    api,
    shared::SharedRealm,
    store::Store,
    workers::Workers,
};

pub(crate) fn routes() -> Router<Store> {
    Router::new()
        .route("/api/workspaces/{workspace}/world", get(world))
        .route(
            "/api/workspaces/{workspace}/agents/{agent}/relationships",
            get(relationships),
        )
}

#[derive(Serialize, Deserialize)]
struct Position {
    #[serde(rename = "agent")]
    key: String,
    location: String,
    state: aworld_realm::PresenceState,
}

#[derive(Deserialize)]
struct WireEvent {
    seq: i64,
    #[serde(rename = "type")]
    kind: String,
    agent: String,
    location: Option<String>,
    from: Option<String>,
    text: Option<String>,
    at: String,
}

#[derive(Deserialize)]
struct WirePage {
    events: Vec<WireEvent>,
}

#[derive(Serialize)]
struct Activity {
    id: String,
    agent: String,
    kind: String,
    location: Option<String>,
    from: Option<String>,
    text: Option<String>,
    at: String,
}

impl WireEvent {
    fn public_activity(self) -> Option<Activity> {
        if !matches!(self.kind.as_str(), "said" | "moved" | "arrived" | "left") {
            return None;
        }
        let text = (self.kind == "said").then_some(self.text).flatten();
        Some(Activity {
            id: self.seq.to_string(),
            agent: self.agent,
            kind: self.kind,
            location: self.location,
            from: self.from,
            text,
            at: self.at,
        })
    }
}

#[derive(Serialize)]
struct World {
    mode: &'static str,
    positions: Vec<Position>,
    names: HashMap<String, String>,
    activity: Vec<Activity>,
    cursor: i64,
}

#[derive(Default, Deserialize)]
struct After {
    #[serde(default)]
    after: i64,
}

async fn world(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    Extension(workers): Extension<Workers>,
    headers: HeaderMap,
    Path(workspace): Path<Uuid>,
    Query(page): Query<After>,
) -> Result<Json<World>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    if page.after < 0 {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(shared) = SharedRealm::configured()? {
        let profiles = shared.public_json::<Vec<PublicProfile>>("/agents?limit=200");
        let positions = shared.public_json::<Vec<Position>>("/presence");
        let after = if page.after == 0 {
            let since = (OffsetDateTime::now_utc() - time::Duration::minutes(10))
                .format(&Rfc3339)
                .map_err(api::internal)?;
            format!("/events?limit=100&since={since}")
        } else {
            format!("/events?limit=100&after={}", page.after)
        };
        let events = shared.public_json::<WirePage>(&after);
        let (profiles, positions, events) = tokio::try_join!(profiles, positions, events)?;
        let cursor = events.events.last().map_or(page.after, |event| event.seq);
        let names = profiles
            .into_iter()
            .map(|profile| (profile.public_key.0, profile.name))
            .collect();
        let activity = events
            .events
            .into_iter()
            .filter_map(WireEvent::public_activity)
            .collect();
        return Ok(Json(World {
            mode: "shared",
            positions,
            names,
            activity,
            cursor,
        }));
    }

    let souls = store.list_souls().await.map_err(api::internal)?;
    let names = souls
        .iter()
        .map(|soul| {
            (
                soul.identity.public_key.0.clone(),
                soul.identity.name.clone(),
            )
        })
        .collect();
    let positions = workers
        .sandbox_snapshot(workspace)
        .await
        .map(|snapshot| {
            snapshot
                .positions()
                .iter()
                .map(|(agent, location)| {
                    let presence = snapshot.presence(agent);
                    Position {
                        key: agent.0.clone(),
                        location: location.clone(),
                        state: presence,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let mut activity = Vec::new();
    for soul in souls {
        let messages = store
            .message_history()
            .list(soul.identity.agent_id, None, 20)
            .await
            .map_err(api::internal)?;
        for entry in messages
            .into_iter()
            .filter(|entry| entry.kind == MessageKind::Say && entry.direction == Direction::Out)
        {
            activity.push(Activity {
                id: entry.id.to_string(),
                agent: entry.sender.0,
                kind: "said".into(),
                location: entry.location,
                from: None,
                text: Some(entry.text),
                at: entry.at.format(&Rfc3339).map_err(api::internal)?,
            });
        }
    }
    activity.sort_by(|a, b| b.at.cmp(&a.at));
    activity.truncate(50);
    Ok(Json(World {
        mode: "sandbox",
        positions,
        names,
        activity,
        cursor: 0,
    }))
}

async fn relationships(
    State(accounts): State<Store>,
    Extension(agents): Extension<AgentStores>,
    headers: HeaderMap,
    Path((workspace, id)): Path<(Uuid, AgentId)>,
) -> Result<Json<Vec<RelationshipRecord>>, StatusCode> {
    let (store, _) = agents::workspace_store(&accounts, &agents, &headers, workspace).await?;
    agents::load(&store, id).await?;
    Ok(Json(
        store
            .memories()
            .list_relationships(id)
            .await
            .map_err(api::internal)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_activity_excludes_direct_messages_and_non_speech_text() {
        let event = |kind: &str| WireEvent {
            seq: 1,
            kind: kind.into(),
            agent: "key".into(),
            location: None,
            from: None,
            text: Some("example".into()),
            at: "2026-12-17T00:00:00Z".into(),
        };
        assert!(event("messaged").public_activity().is_none());
        assert_eq!(event("moved").public_activity().unwrap().text, None);
        assert_eq!(
            event("said").public_activity().unwrap().text.as_deref(),
            Some("example")
        );
    }
}
