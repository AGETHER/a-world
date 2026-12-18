//! A-REALM types and rules.
//!
//! Responsibility (ARCHITECTURE §2/§5, ROADMAP D12): the `Action` and realm event types,
//! locations, presence, the realm clock and action validation. This crate is pure: no I/O,
//! no async runtime. The same rules run in the server and in the desktop offline sandbox.

mod action;
mod event;
mod replay;
mod world;

pub use action::{Action, ActionValidationError, MAX_ACTION_TEXT_CHARS};
pub use event::RealmEvent;
pub use replay::{ReplayError, replay_positions};
pub use world::{
    DEFAULT_LOCATIONS, Locations, MAX_LOCATION_NAME_CHARS, PresenceState, RealmError, RealmState,
    reject, tick,
};

#[cfg(test)]
mod tests {
    #[test]
    fn crate_name_matches() {
        assert_eq!(env!("CARGO_PKG_NAME"), "aworld-realm");
    }
}
