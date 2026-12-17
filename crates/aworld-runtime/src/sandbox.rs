//! Offline sandbox: an in-process realm host using the `aworld-realm` rules (MVP-28).
//!
//! The same [`ActionSink`] and [`RealmPort`] interfaces as server mode, so the agent loop and
//! the [`Runner`](crate::runner::Runner) do not know which realm they run in. Each dispatched
//! action is applied at once with [`aworld_realm::tick`] (the runner's tick number is the
//! clock), and the resulting event is delivered to the agents that perceive it: `say` to agents
//! at the same location, `move` to both locations, `message` to the recipient. Nothing leaves
//! the device.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use aworld_core::PublicKey;
use aworld_core::soul::AgentId;
use aworld_realm::{Action, Locations, RealmEvent, RealmState};

use crate::agent_loop::{
    ActionFuture, ActionOutcome, ActionSink, ActionSinkError, IncomingMessage,
};
use crate::runner::{AgentView, RealmPort};

#[derive(Debug)]
struct Sandbox {
    state: RealmState,
    keys: HashMap<AgentId, PublicKey>,
    events: HashMap<PublicKey, Vec<RealmEvent>>,
    messages: HashMap<PublicKey, Vec<IncomingMessage>>,
}

/// The in-process realm. Cheap to clone; clones share state.
#[derive(Debug, Clone)]
pub struct SandboxRealm {
    inner: Arc<Mutex<Sandbox>>,
}

impl SandboxRealm {
    /// An empty sandbox with `locations`.
    pub fn new(locations: Locations) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Sandbox {
                state: RealmState::new(locations),
                keys: HashMap::new(),
                events: HashMap::new(),
                messages: HashMap::new(),
            })),
        }
    }

    /// Adds a local agent and makes it present at `location` (default location if `None`).
    /// Agents already there perceive the arrival.
    pub fn join(&self, agent_id: AgentId, key: PublicKey, location: Option<&str>) {
        let Ok(mut sandbox) = self.inner.lock() else {
            return;
        };
        sandbox.keys.insert(agent_id, key.clone());
        if let Some(event) = sandbox.state.join(&key, location) {
            route(&mut sandbox, &event);
        }
    }

    /// Makes an agent asleep; agents at its location perceive the departure.
    pub fn leave(&self, key: &PublicKey) {
        let Ok(mut sandbox) = self.inner.lock() else {
            return;
        };
        if let Some(event) = sandbox.state.leave(key) {
            route(&mut sandbox, &event);
        }
    }

    /// Sets local presence for a paused or resumed agent.
    pub fn set_paused(&self, key: &PublicKey, paused: bool) {
        if let Ok(mut sandbox) = self.inner.lock() {
            sandbox.state.set_paused(key, paused);
        }
    }

    /// A snapshot of the realm state.
    pub fn state(&self) -> Option<RealmState> {
        self.inner.lock().ok().map(|sandbox| sandbox.state.clone())
    }
}

/// Delivers `event` to every agent that perceives it, except its actor.
fn route(sandbox: &mut Sandbox, event: &RealmEvent) {
    let state = &sandbox.state;
    let (actor, listeners): (&PublicKey, Vec<PublicKey>) = match event {
        RealmEvent::Said {
            agent, location, ..
        }
        | RealmEvent::Arrived { agent, location }
        | RealmEvent::Left { agent, location } => {
            (agent, state.agents_at(location).cloned().collect())
        }
        RealmEvent::Moved { agent, from, to } => (
            agent,
            state
                .agents_at(from)
                .chain(state.agents_at(to))
                .cloned()
                .collect(),
        ),
        RealmEvent::Messaged { agent, to, text } => {
            // The in-process sandbox hands messages over directly; no A-LINK inbox involved.
            let message = IncomingMessage {
                from: agent.clone(),
                text: text.clone(),
                envelope_id: None,
            };
            sandbox
                .messages
                .entry(to.clone())
                .or_default()
                .push(message);
            return;
        }
        RealmEvent::ActionAccepted { .. } | RealmEvent::ActionRejected { .. } => return,
    };
    let actor = actor.clone();
    for listener in listeners.into_iter().filter(|l| *l != actor) {
        sandbox
            .events
            .entry(listener)
            .or_default()
            .push(event.clone());
    }
}

impl ActionSink for SandboxRealm {
    fn dispatch(&self, agent_id: AgentId, _tick: u64, action: Action) -> ActionFuture<'_> {
        Box::pin(async move {
            let mut sandbox = self
                .inner
                .lock()
                .map_err(|_| ActionSinkError::new("sandbox state unavailable"))?;
            let key = sandbox
                .keys
                .get(&agent_id)
                .cloned()
                .ok_or_else(|| ActionSinkError::new("agent has not joined the sandbox"))?;
            // Apply as a one-action tick, keeping the sandbox clock at the runner's tick.
            let clock = sandbox.state.tick;
            let (mut next, events) = aworld_realm::tick(sandbox.state.clone(), &[(key, action)]);
            next.tick = clock;
            sandbox.state = next;
            let Some(event) = events.into_iter().next() else {
                return Err(ActionSinkError::new("realm produced no result"));
            };
            if let RealmEvent::ActionRejected { reason, .. } = event {
                return Ok(ActionOutcome::Rejected { reason });
            }
            route(&mut sandbox, &event);
            Ok(ActionOutcome::Accepted { detail: None })
        })
    }
}

impl RealmPort for SandboxRealm {
    fn view(&self, agent: &PublicKey) -> Option<AgentView> {
        let sandbox = self.inner.lock().ok()?;
        let location = sandbox.state.location_of(agent)?.to_owned();
        Some(AgentView {
            present: sandbox
                .state
                .agents_at(&location)
                .filter(|other| *other != agent)
                .cloned()
                .collect(),
            locations: sandbox
                .state
                .locations()
                .names()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            location,
        })
    }

    fn take_input(&self, agent: &PublicKey) -> (Vec<RealmEvent>, Vec<IncomingMessage>) {
        let Ok(mut sandbox) = self.inner.lock() else {
            return (Vec::new(), Vec::new());
        };
        (
            sandbox.events.remove(agent).unwrap_or_default(),
            sandbox.messages.remove(agent).unwrap_or_default(),
        )
    }
}

#[cfg(test)]
mod tests;
