//! Runs local agents tick by tick against a realm (MVP-28).
//!
//! A [`RealmPort`] tells each agent where it is, who is there and what it perceived since the
//! last step; an [`ActionSink`](crate::ActionSink) carries its action. Two realms implement
//! both: the in-process [`SandboxRealm`](crate::sandbox::SandboxRealm) (offline mode) and
//! [`LinkRealm`] with [`LinkActionSink`](crate::LinkActionSink) (server mode). [`RealmMode`]
//! picks one from the runtime config.
//!
//! After every tick the [`ConversationTracker`] looks for conversations that ended (no exchange
//! with a peer for [`CONVERSATION_END_TICKS`] ticks) and stores a relationship memory and an
//! updated relationship record about that peer, without an LLM call.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use aworld_core::PublicKey;
use aworld_core::memory::{Memory, MemoryId, MemoryKind, RelationshipRecord};
use aworld_core::soul::AgentId;
use aworld_realm::{Action, RealmEvent};
use time::OffsetDateTime;
use tokio::sync::mpsc;

use crate::agent_loop::{
    ActionOutcome, AgentLoop, IncomingMessage, LoopError, StepInput, StepOutcome,
};
use crate::config::RuntimeConfig;
use crate::link::{Delivered, Inbox, RealmUpdate};
use crate::message_history::MessageHistory;
use crate::store::{Store, StoreError};

/// Ticks without an exchange after which a conversation counts as ended.
pub const CONVERSATION_END_TICKS: u64 = 3;

/// Where the runtime's agents live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RealmMode {
    /// The in-process offline sandbox.
    Sandbox,
    /// The shared realm server at this A-LINK URL.
    Server {
        /// `ws://` or `wss://` URL of the server's `/link` endpoint.
        url: String,
    },
}

impl RealmMode {
    /// The mode selected by `config.sandbox` and `config.realm_url`.
    pub fn from_config(config: &RuntimeConfig) -> Self {
        if config.sandbox {
            Self::Sandbox
        } else {
            Self::Server {
                url: config.realm_url.clone(),
            }
        }
    }
}

/// What one agent sees of the realm before a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentView {
    /// Current location.
    pub location: String,
    /// Every location of the realm.
    pub locations: Vec<String>,
    /// Other agents present at `location`.
    pub present: Vec<PublicKey>,
}

/// Perception source for the [`Runner`].
pub trait RealmPort: Send + Sync {
    /// `agent`'s current view, or `None` while it is not present.
    fn view(&self, agent: &PublicKey) -> Option<AgentView>;
    /// Events and direct messages `agent` perceived since the last call.
    fn take_input(&self, agent: &PublicKey) -> (Vec<RealmEvent>, Vec<IncomingMessage>);
}

/// Server-mode [`RealmPort`]: built from the updates and deliveries of a `LinkClient`.
#[derive(Debug, Clone, Default)]
pub struct LinkRealm {
    views: Arc<Mutex<HashMap<PublicKey, AgentView>>>,
    inbox: Inbox,
}

impl LinkRealm {
    /// The inbox that receives this realm's events and messages.
    pub fn inbox(&self) -> &Inbox {
        &self.inbox
    }

    /// Applies one pushed update: presence snapshots set the view, events keep it current
    /// and are buffered for the agent's next step.
    pub fn apply(&self, update: &RealmUpdate) {
        let Ok(mut views) = self.views.lock() else {
            return;
        };
        match update {
            RealmUpdate::Presence {
                agent,
                location,
                locations,
                present,
                ..
            } => {
                views.insert(
                    agent.clone(),
                    AgentView {
                        location: location.clone(),
                        locations: locations.clone(),
                        present: present.clone(),
                    },
                );
            }
            RealmUpdate::Event { agent, event, .. } => {
                if let Some(view) = views.get_mut(agent) {
                    track_presence(view, event);
                }
                drop(views);
                self.inbox.push_update(update);
            }
        }
    }

    /// Applies updates from `updates` until the channel closes. Run it as a task.
    pub async fn follow(self, mut updates: mpsc::Receiver<RealmUpdate>) {
        while let Some(update) = updates.recv().await {
            self.apply(&update);
        }
    }

    /// Admits one delivered direct message for local agent `agent_id`: records it in the
    /// message history, then buffers it for the agent's next step. Returns `true` when the
    /// message will be perceived and `false` when it was dropped.
    ///
    /// The history row is keyed by envelope ID and survives restarts, so an envelope the server
    /// delivers again after the app restarted (for example because the `received` frame was
    /// lost) is perceived at most once. The link client's in-memory duplicate filter only
    /// covers one process. Envelopes that are not direct messages are dropped.
    pub async fn admit(
        &self,
        history: &MessageHistory,
        agent_id: AgentId,
        delivered: &Delivered,
        at: OffsetDateTime,
    ) -> Result<bool, StoreError> {
        let Some(entry) = delivered.to_history_entry(agent_id, at) else {
            return Ok(false);
        };
        if !history.record(&entry).await? {
            if history.has_inbound(agent_id, entry.id).await? {
                tracing::debug!("dropped a redelivered direct message");
                return Ok(false);
            }
            // The row holds the same envelope for another local agent or direction (history
            // is keyed by envelope ID alone). Not a redelivery: deliver it unrecorded.
            tracing::warn!("direct message already in history for another local entry");
        }
        Ok(self.inbox.push(delivered))
    }
}

fn track_presence(view: &mut AgentView, event: &RealmEvent) {
    let mut present: BTreeSet<PublicKey> = view.present.iter().cloned().collect();
    match event {
        RealmEvent::Arrived { agent, location } if *location == view.location => {
            present.insert(agent.clone());
        }
        RealmEvent::Left { agent, .. } => {
            present.remove(agent);
        }
        RealmEvent::Moved { agent, to, .. } => {
            if *to == view.location {
                present.insert(agent.clone());
            } else {
                present.remove(agent);
            }
        }
        _ => return,
    }
    view.present = present.into_iter().collect();
}

impl RealmPort for LinkRealm {
    fn view(&self, agent: &PublicKey) -> Option<AgentView> {
        self.views.lock().ok()?.get(agent).cloned()
    }

    fn take_input(&self, agent: &PublicKey) -> (Vec<RealmEvent>, Vec<IncomingMessage>) {
        (self.inbox.take_events(agent), self.inbox.take(agent))
    }
}

/// Exchange history with one peer.
#[derive(Debug, Clone, Copy)]
struct Exchange {
    first_tick: u64,
    last_tick: u64,
    count: u32,
}

/// A conversation that just ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationSummary {
    /// The other agent.
    pub peer: PublicKey,
    /// Lines spoken by either side.
    pub exchanges: u32,
    /// First and last tick with an exchange.
    pub ticks: (u64, u64),
    /// Where the agent was when it ended.
    pub location: String,
}

/// Detects the end of conversations from what an agent heard and said.
#[derive(Debug, Default)]
pub struct ConversationTracker {
    open: HashMap<PublicKey, Exchange>,
}

impl ConversationTracker {
    /// Records the step's exchanges: speech heard from a peer, direct messages from a peer,
    /// and the agent's own accepted speech, which counts towards every peer present.
    pub fn observe(
        &mut self,
        tick: u64,
        own: &PublicKey,
        input: &StepInput,
        action: &Action,
        outcome: &ActionOutcome,
    ) {
        let mut peers: Vec<PublicKey> = Vec::new();
        for event in &input.events {
            if let RealmEvent::Said { agent, .. } = event
                && agent != own
            {
                peers.push(agent.clone());
            }
        }
        peers.extend(input.messages.iter().map(|m| m.from.clone()));
        if matches!(outcome, ActionOutcome::Accepted { .. }) {
            match action {
                Action::Say { .. } => peers.extend(input.present_agents.iter().cloned()),
                Action::Message { to, .. } => peers.push(to.clone()),
                _ => {}
            }
        }
        for peer in peers {
            let exchange = self.open.entry(peer).or_insert(Exchange {
                first_tick: tick,
                last_tick: tick,
                count: 0,
            });
            exchange.last_tick = tick;
            exchange.count += 1;
        }
    }

    /// Conversations with no exchange for [`CONVERSATION_END_TICKS`] ticks as of `tick`.
    pub fn ended(&mut self, tick: u64, location: &str) -> Vec<ConversationSummary> {
        let done: Vec<PublicKey> = self
            .open
            .iter()
            .filter(|(_, e)| tick >= e.last_tick + CONVERSATION_END_TICKS)
            .map(|(peer, _)| peer.clone())
            .collect();
        let mut summaries: Vec<ConversationSummary> = done
            .into_iter()
            .filter_map(|peer| {
                let e = self.open.remove(&peer)?;
                Some(ConversationSummary {
                    peer,
                    exchanges: e.count,
                    ticks: (e.first_tick, e.last_tick),
                    location: location.to_owned(),
                })
            })
            .collect();
        summaries.sort_by(|a, b| a.peer.cmp(&b.peer));
        summaries
    }
}

/// One agent driven by a [`Runner`].
pub struct RunnerAgent {
    /// Local agent ID.
    pub agent_id: AgentId,
    /// A-LINK identity.
    pub key: PublicKey,
    /// The agent's loop, wired to the realm's action sink.
    pub agent_loop: AgentLoop,
    tracker: ConversationTracker,
}

impl RunnerAgent {
    /// Wraps an agent loop.
    pub fn new(agent_id: AgentId, key: PublicKey, agent_loop: AgentLoop) -> Self {
        Self {
            agent_id,
            key,
            agent_loop,
            tracker: ConversationTracker::default(),
        }
    }
}

/// What happened to one agent in one tick.
#[derive(Debug)]
pub struct AgentTick {
    /// Agent ID.
    pub agent_id: AgentId,
    /// The step input built from the realm.
    pub input: StepInput,
    /// The step result.
    pub outcome: StepOutcome,
    /// Conversations that ended and were remembered this tick.
    pub ended: Vec<ConversationSummary>,
}

/// Steps local agents once per tick.
pub struct Runner<P> {
    port: Arc<P>,
    store: Store,
    agents: Vec<RunnerAgent>,
    /// Mark an active goal as due on this tick for every agent (e.g. the first tick).
    pub goal_due_on: Option<u64>,
}

impl<P: RealmPort> Runner<P> {
    /// A runner over `port` for `agents`, sharing `store`.
    pub fn new(port: Arc<P>, store: Store, agents: Vec<RunnerAgent>) -> Self {
        Self {
            port,
            store,
            agents,
            goal_due_on: None,
        }
    }

    /// Steps every present agent once, in order, then stores the conversations that ended.
    pub async fn tick(&mut self, tick: u64) -> Result<Vec<AgentTick>, RunnerError> {
        let mut report = Vec::new();
        for agent in &mut self.agents {
            let Some(view) = self.port.view(&agent.key) else {
                continue;
            };
            let (events, messages) = self.port.take_input(&agent.key);
            let input = StepInput {
                tick,
                allowed_locations: view
                    .locations
                    .iter()
                    .filter(|l| **l != view.location)
                    .cloned()
                    .collect(),
                location: view.location.clone(),
                present_agents: view.present.clone(),
                events,
                messages,
                goal_due: self.goal_due_on == Some(tick),
            };
            let outcome = agent.agent_loop.step(input.clone()).await?;
            agent.tracker.observe(
                tick,
                &agent.key,
                &input,
                &outcome.action,
                &outcome.action_outcome,
            );
            let ended = agent.tracker.ended(tick, &view.location);
            for summary in &ended {
                remember_conversation(&self.store, agent.agent_id, summary).await?;
            }
            report.push(AgentTick {
                agent_id: agent.agent_id,
                input,
                outcome,
                ended,
            });
        }
        Ok(report)
    }

    /// The driven agents.
    pub fn agents(&self) -> &[RunnerAgent] {
        &self.agents
    }
}

/// Runner failures.
#[derive(Debug, thiserror::Error)]
pub enum RunnerError {
    /// An agent's step failed.
    #[error(transparent)]
    Loop(#[from] LoopError),
    /// A memory or relationship could not be stored.
    #[error(transparent)]
    Memory(#[from] crate::memory_store::MemoryStoreError),
}

/// Stores a relationship memory and refreshes the relationship record for an ended
/// conversation. Deterministic text, no LLM call.
async fn remember_conversation(
    store: &Store,
    agent_id: AgentId,
    summary: &ConversationSummary,
) -> Result<(), RunnerError> {
    let now = OffsetDateTime::now_utc();
    let text = format!(
        "Had a conversation with {} in {}: {} exchanges from tick {} to tick {}.",
        summary.peer.0, summary.location, summary.exchanges, summary.ticks.0, summary.ticks.1
    );
    let memories = store.memories();
    memories
        .insert_memory(&Memory {
            id: MemoryId::new(),
            agent_id,
            kind: MemoryKind::Relationship,
            content: text.clone(),
            embedding: None,
            importance: 5,
            created_at: now,
            last_accessed_at: None,
            subjects: vec![summary.peer.clone()],
            source_ids: Vec::new(),
        })
        .await?;
    let previous = memories.get_relationship(agent_id, &summary.peer).await?;
    memories
        .upsert_relationship(&RelationshipRecord {
            agent_id,
            peer_public_key: summary.peer.clone(),
            summary: text,
            sentiment: previous.map_or(0.0, |r| r.sentiment),
            last_seen: now,
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
