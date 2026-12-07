//! The MVP world model: locations, positions and the tick (ARCHITECTURE §5).
//!
//! Everything here is a pure function of its inputs. The server and the desktop offline
//! sandbox call [`tick`] with the actions collected since the previous tick and apply the
//! returned state and events.

use std::collections::{BTreeMap, BTreeSet};

use aworld_core::PublicKey;
use serde::{Deserialize, Serialize};

use crate::{Action, ActionValidationError, RealmEvent};

/// Maximum length of a location name in Unicode scalar values.
pub const MAX_LOCATION_NAME_CHARS: usize = 40;

/// Default locations when the configuration names none.
pub const DEFAULT_LOCATIONS: [&str; 10] = [
    "Plaza",
    "Grocery",
    "Market",
    "Tea Garden",
    "Library",
    "Workshop",
    "Village Square",
    "Orchard",
    "Homes",
    "Harbor",
];

/// Invalid realm configuration or state. Messages contain no supplied values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RealmError {
    /// The location list is empty.
    #[error("at least one location is required")]
    NoLocations,
    /// A location name is blank or too long.
    #[error("location names must be non-blank and at most {MAX_LOCATION_NAME_CHARS} characters")]
    InvalidLocationName,
    /// Two location names differ only in case or surrounding whitespace.
    #[error("location names must be unique, ignoring case")]
    DuplicateLocation,
    /// A position names a location that is not configured.
    #[error("every agent must be in a configured location")]
    UnknownLocation,
}

/// The configured, validated location names in their configured order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct Locations(Vec<String>);

impl Locations {
    /// Validates `names`: at least one, non-blank, at most 40 characters, unique ignoring case.
    /// Names are kept exactly as given.
    pub fn new(names: Vec<String>) -> Result<Self, RealmError> {
        if names.is_empty() {
            return Err(RealmError::NoLocations);
        }
        let mut seen = BTreeSet::new();
        for name in &names {
            let trimmed = name.trim();
            if trimmed.is_empty()
                || trimmed != name
                || name.chars().count() > MAX_LOCATION_NAME_CHARS
            {
                return Err(RealmError::InvalidLocationName);
            }
            if !seen.insert(trimmed.to_lowercase()) {
                return Err(RealmError::DuplicateLocation);
            }
        }
        Ok(Self(names))
    }

    /// The names in configured order.
    pub fn names(&self) -> Vec<&str> {
        self.0.iter().map(String::as_str).collect()
    }

    /// The first configured location, where agents appear by default.
    pub fn default_location(&self) -> &str {
        // `new` guarantees at least one name.
        self.0.first().map_or("", String::as_str)
    }

    /// Whether `name` exactly matches a configured location.
    pub fn contains(&self, name: &str) -> bool {
        self.0.iter().any(|known| known == name)
    }
}

impl Default for Locations {
    fn default() -> Self {
        Self(DEFAULT_LOCATIONS.map(String::from).to_vec())
    }
}

impl TryFrom<Vec<String>> for Locations {
    type Error = RealmError;

    fn try_from(names: Vec<String>) -> Result<Self, Self::Error> {
        Self::new(names)
    }
}

impl From<Locations> for Vec<String> {
    fn from(locations: Locations) -> Self {
        locations.0
    }
}

/// Stable reason codes in [`RealmEvent::ActionRejected`].
pub mod reject {
    /// The acting agent is not present in the realm.
    pub const NOT_PRESENT: &str = "not_present";
    /// The agent is present but paused (e.g. budget exceeded) and cannot act.
    pub const PAUSED: &str = "paused";
    /// The agent already acted in this tick.
    pub const ONE_ACTION_PER_TICK: &str = "one_action_per_tick";
    /// The destination is not a configured location.
    pub const UNKNOWN_LOCATION: &str = "unknown_location";
    /// The agent is already at the destination.
    pub const ALREADY_THERE: &str = "already_there";
    /// The text is empty or whitespace only.
    pub const EMPTY_TEXT: &str = "empty_text";
    /// The text exceeds the length limit.
    pub const TEXT_TOO_LONG: &str = "text_too_long";
    /// The recipient key is malformed or is the sender.
    pub const INVALID_RECIPIENT: &str = "invalid_recipient";
}

/// Realm state at a tick: which present agent is where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmState {
    /// Number of completed ticks.
    pub tick: u64,
    locations: Locations,
    positions: BTreeMap<PublicKey, String>,
    /// Present agents that are paused. Always a subset of `positions`' keys.
    #[serde(default)]
    paused: BTreeSet<PublicKey>,
}

/// Presence of one agent (ARCHITECTURE §5): in exactly one location, or asleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresenceState {
    /// Present and acting.
    Awake,
    /// Present but not acting (e.g. budget exceeded or paused by the owner).
    Paused,
    /// Not present in any location.
    Asleep,
}

impl RealmState {
    /// An empty realm at tick 0.
    pub fn new(locations: Locations) -> Self {
        Self {
            tick: 0,
            locations,
            positions: BTreeMap::new(),
            paused: BTreeSet::new(),
        }
    }

    /// A realm at `tick` with present agents at the given locations.
    pub fn with_positions(
        locations: Locations,
        tick: u64,
        positions: BTreeMap<PublicKey, String>,
    ) -> Result<Self, RealmError> {
        if positions
            .values()
            .any(|location| !locations.contains(location))
        {
            return Err(RealmError::UnknownLocation);
        }
        Ok(Self {
            tick,
            locations,
            positions,
            paused: BTreeSet::new(),
        })
    }

    /// `agent`'s presence state.
    pub fn presence(&self, agent: &PublicKey) -> PresenceState {
        if !self.positions.contains_key(agent) {
            PresenceState::Asleep
        } else if self.paused.contains(agent) {
            PresenceState::Paused
        } else {
            PresenceState::Awake
        }
    }

    /// Makes `agent` present (awake) at `last_location` if it is still configured, otherwise at
    /// the default location. An agent that is already present stays where it is and becomes
    /// awake; no event is produced then. Returns the `Arrived` event for a newly present agent.
    pub fn join(&mut self, agent: &PublicKey, last_location: Option<&str>) -> Option<RealmEvent> {
        self.paused.remove(agent);
        if self.positions.contains_key(agent) {
            return None;
        }
        let location = last_location
            .filter(|name| self.locations.contains(name))
            .unwrap_or_else(|| self.locations.default_location())
            .to_owned();
        self.positions.insert(agent.clone(), location.clone());
        Some(RealmEvent::Arrived {
            agent: agent.clone(),
            location,
        })
    }

    /// Makes `agent` asleep. Returns the `Left` event if it was present.
    pub fn leave(&mut self, agent: &PublicKey) -> Option<RealmEvent> {
        self.paused.remove(agent);
        self.positions
            .remove(agent)
            .map(|location| RealmEvent::Left {
                agent: agent.clone(),
                location,
            })
    }

    /// Pauses or resumes a present agent. Returns `false` if the agent is asleep.
    pub fn set_paused(&mut self, agent: &PublicKey, paused: bool) -> bool {
        if !self.positions.contains_key(agent) {
            return false;
        }
        if paused {
            self.paused.insert(agent.clone());
        } else {
            self.paused.remove(agent);
        }
        true
    }

    /// The configured locations.
    pub fn locations(&self) -> &Locations {
        &self.locations
    }

    /// Where `agent` is, if present.
    pub fn location_of(&self, agent: &PublicKey) -> Option<&str> {
        self.positions.get(agent).map(String::as_str)
    }

    /// Present agents and their locations, ordered by public key.
    pub fn positions(&self) -> &BTreeMap<PublicKey, String> {
        &self.positions
    }

    /// Present agents at `location`, ordered by public key.
    pub fn agents_at<'a>(&'a self, location: &'a str) -> impl Iterator<Item = &'a PublicKey> {
        self.positions
            .iter()
            .filter(move |(_, at)| at.as_str() == location)
            .map(|(agent, _)| agent)
    }
}

/// Applies one tick.
///
/// `actions` are processed in the given order, so the caller fixes the order (the server uses
/// arrival order). Each agent may act once per tick; later actions from the same agent are
/// rejected. A `move` takes effect immediately, so a later `say` in the same tick by another
/// agent is heard at the mover's new location. Invalid actions produce
/// [`RealmEvent::ActionRejected`] with a code from [`reject`] and change nothing.
///
/// Accepted actions produce `Moved`, `Said`, `Messaged`, or `ActionAccepted` for `wait`.
/// The function never panics and is deterministic: the same state and actions always give
/// the same state and events.
pub fn tick(
    mut state: RealmState,
    actions: &[(PublicKey, Action)],
) -> (RealmState, Vec<RealmEvent>) {
    let mut events = Vec::with_capacity(actions.len());
    let mut acted = BTreeSet::new();
    for (agent, action) in actions {
        let event = match apply(&mut state, &acted, agent, action) {
            Ok(event) => {
                acted.insert(agent.clone());
                event
            }
            Err(reason) => RealmEvent::ActionRejected {
                agent: agent.clone(),
                reason: reason.to_owned(),
            },
        };
        events.push(event);
    }
    state.tick = state.tick.saturating_add(1);
    (state, events)
}

fn apply(
    state: &mut RealmState,
    acted: &BTreeSet<PublicKey>,
    agent: &PublicKey,
    action: &Action,
) -> Result<RealmEvent, &'static str> {
    let Some(here) = state.positions.get(agent).cloned() else {
        return Err(reject::NOT_PRESENT);
    };
    if state.paused.contains(agent) {
        return Err(reject::PAUSED);
    }
    if acted.contains(agent) {
        return Err(reject::ONE_ACTION_PER_TICK);
    }
    let names = state.locations.names();
    action.validate(&names).map_err(|err| match err {
        ActionValidationError::UnknownLocation => reject::UNKNOWN_LOCATION,
        ActionValidationError::EmptyText => reject::EMPTY_TEXT,
        ActionValidationError::TextTooLong => reject::TEXT_TOO_LONG,
        ActionValidationError::InvalidRecipient => reject::INVALID_RECIPIENT,
    })?;
    Ok(match action {
        Action::Move { location } => {
            if *location == here {
                return Err(reject::ALREADY_THERE);
            }
            state.positions.insert(agent.clone(), location.clone());
            RealmEvent::Moved {
                agent: agent.clone(),
                from: here,
                to: location.clone(),
            }
        }
        Action::Say { text } => RealmEvent::Said {
            agent: agent.clone(),
            location: here,
            text: text.clone(),
        },
        Action::Message { to, text } => {
            if to == agent {
                return Err(reject::INVALID_RECIPIENT);
            }
            RealmEvent::Messaged {
                agent: agent.clone(),
                to: to.clone(),
                text: text.clone(),
            }
        }
        Action::Wait => RealmEvent::ActionAccepted {
            agent: agent.clone(),
        },
    })
}

#[cfg(test)]
mod tests;
