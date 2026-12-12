//! Replay of recorded realm events onto agent positions (world state recovery check).
//!
//! The server records every accepted realm event in its public event log (ARCHITECTURE §7).
//! [`replay_positions`] re-applies such a sequence, starting from known positions, and returns
//! the positions it implies. It checks that the sequence is consistent with the realm rules:
//! an agent arrives only while asleep, and leaves, moves or speaks only where it is. Comparing
//! the result with the live [`crate::RealmState`] or with persisted presence shows whether the
//! log is a sufficient record of where agents are.
//!
//! Technical approach adapted from Clockgrove's "the journal is the one durable truth" replay
//! model (<https://github.com/clockgrove/clockgrove>, MIT, Copyright (c) 2026 Clockgrove). No
//! Clockgrove code is included; see `research/IMPLEMENTATION_REPORT.md`.

use std::collections::BTreeMap;

use aworld_core::PublicKey;

use crate::RealmEvent;

/// A recorded event that cannot follow the events before it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReplayError {
    /// An agent arrived while it was already present.
    #[error("event {index}: agent arrived while already present")]
    AlreadyPresent {
        /// Position of the event in the replayed sequence.
        index: usize,
    },
    /// An agent left, moved or spoke while it was not present.
    #[error("event {index}: agent is not present")]
    NotPresent {
        /// Position of the event in the replayed sequence.
        index: usize,
    },
    /// An agent left, moved or spoke at a location other than its current one.
    #[error("event {index}: agent is at {actual}, event says {recorded}")]
    WrongLocation {
        /// Position of the event in the replayed sequence.
        index: usize,
        /// Location the replay has for the agent.
        actual: String,
        /// Location the event names.
        recorded: String,
    },
}

/// Re-applies `events` in order to `start` and returns the resulting positions of present
/// agents. Direct messages and action outcomes do not change positions and are skipped.
pub fn replay_positions<'a>(
    start: BTreeMap<PublicKey, String>,
    events: impl IntoIterator<Item = &'a RealmEvent>,
) -> Result<BTreeMap<PublicKey, String>, ReplayError> {
    let mut positions = start;
    for (index, event) in events.into_iter().enumerate() {
        match event {
            RealmEvent::Arrived { agent, location } => {
                if positions.contains_key(agent) {
                    return Err(ReplayError::AlreadyPresent { index });
                }
                positions.insert(agent.clone(), location.clone());
            }
            RealmEvent::Left { agent, location } => {
                expect_at(&positions, index, agent, location)?;
                positions.remove(agent);
            }
            RealmEvent::Moved { agent, from, to } => {
                expect_at(&positions, index, agent, from)?;
                positions.insert(agent.clone(), to.clone());
            }
            RealmEvent::Said {
                agent, location, ..
            } => expect_at(&positions, index, agent, location)?,
            RealmEvent::Messaged { .. }
            | RealmEvent::ActionAccepted { .. }
            | RealmEvent::ActionRejected { .. } => {}
        }
    }
    Ok(positions)
}

fn expect_at(
    positions: &BTreeMap<PublicKey, String>,
    index: usize,
    agent: &PublicKey,
    recorded: &str,
) -> Result<(), ReplayError> {
    match positions.get(agent) {
        None => Err(ReplayError::NotPresent { index }),
        Some(actual) if actual != recorded => Err(ReplayError::WrongLocation {
            index,
            actual: actual.clone(),
            recorded: recorded.to_owned(),
        }),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests;
