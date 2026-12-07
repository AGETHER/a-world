use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use proptest::prelude::*;

use super::*;
use crate::MAX_ACTION_TEXT_CHARS;

fn key(seed: u8) -> PublicKey {
    AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN]).public_key()
}

fn realm(at: &[(u8, &str)]) -> RealmState {
    let positions = at
        .iter()
        .map(|(seed, location)| (key(*seed), (*location).to_owned()))
        .collect();
    RealmState::with_positions(Locations::default(), 0, positions).unwrap()
}

fn say(text: &str) -> Action {
    Action::Say { text: text.into() }
}

fn rejected(agent: u8, reason: &str) -> RealmEvent {
    RealmEvent::ActionRejected {
        agent: key(agent),
        reason: reason.into(),
    }
}

#[test]
fn default_locations() {
    assert_eq!(Locations::default().names(), DEFAULT_LOCATIONS);
    assert_eq!(Locations::default().default_location(), "Plaza");
}

#[test]
fn legacy_locations_can_restore_positions() {
    let positions = [(1, "Plaza"), (2, "Library"), (3, "Workshop")];
    let state = realm(&positions);
    for (seed, location) in positions {
        assert_eq!(state.location_of(&key(seed)), Some(location));
    }
}

#[test]
fn location_config_is_validated() {
    let names = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    assert_eq!(Locations::new(vec![]), Err(RealmError::NoLocations));
    assert_eq!(
        Locations::new(names(&["  "])),
        Err(RealmError::InvalidLocationName)
    );
    assert_eq!(
        Locations::new(names(&[" Plaza"])),
        Err(RealmError::InvalidLocationName)
    );
    assert_eq!(
        Locations::new(names(&[&"x".repeat(41)])),
        Err(RealmError::InvalidLocationName)
    );
    assert_eq!(
        Locations::new(names(&["Plaza", "plaza"])),
        Err(RealmError::DuplicateLocation)
    );
    let custom = Locations::new(names(&["Harbor", "Garden"])).unwrap();
    assert_eq!(custom.names(), ["Harbor", "Garden"]);
    assert!(custom.contains("Harbor") && !custom.contains("harbor"));
}

#[test]
fn locations_deserialize_through_validation() {
    assert!(serde_json::from_str::<Locations>(r#"["Plaza","Dock"]"#).is_ok());
    assert!(serde_json::from_str::<Locations>("[]").is_err());
}

#[test]
fn positions_must_use_known_locations() {
    let positions = BTreeMap::from([(key(1), "Moon".to_owned())]);
    assert_eq!(
        RealmState::with_positions(Locations::default(), 0, positions),
        Err(RealmError::UnknownLocation)
    );
}

#[test]
fn tick_advances_the_clock_even_without_actions() {
    let (state, events) = tick(realm(&[]), &[]);
    assert_eq!(state.tick, 1);
    assert!(events.is_empty());
}

#[test]
fn move_changes_location_and_reports_both_ends() {
    let (state, events) = tick(
        realm(&[(1, "Plaza")]),
        &[(
            key(1),
            Action::Move {
                location: "Library".into(),
            },
        )],
    );
    assert_eq!(state.location_of(&key(1)), Some("Library"));
    assert_eq!(
        events,
        [RealmEvent::Moved {
            agent: key(1),
            from: "Plaza".into(),
            to: "Library".into()
        }]
    );
}

#[test]
fn move_rules() {
    let start = realm(&[(1, "Plaza")]);
    let (state, events) = tick(
        start.clone(),
        &[(
            key(1),
            Action::Move {
                location: "Moon".into(),
            },
        )],
    );
    assert_eq!(events, [rejected(1, reject::UNKNOWN_LOCATION)]);
    assert_eq!(state.positions(), start.positions());

    let (_, events) = tick(
        start,
        &[(
            key(1),
            Action::Move {
                location: "Plaza".into(),
            },
        )],
    );
    assert_eq!(events, [rejected(1, reject::ALREADY_THERE)]);
}

#[test]
fn say_is_located_where_the_speaker_is() {
    let (_, events) = tick(realm(&[(1, "Workshop")]), &[(key(1), say("Hello"))]);
    assert_eq!(
        events,
        [RealmEvent::Said {
            agent: key(1),
            location: "Workshop".into(),
            text: "Hello".into()
        }]
    );
}

#[test]
fn text_rules() {
    let start = realm(&[(1, "Plaza")]);
    let (_, events) = tick(start.clone(), &[(key(1), say(" \n"))]);
    assert_eq!(events, [rejected(1, reject::EMPTY_TEXT)]);
    let long = "é".repeat(MAX_ACTION_TEXT_CHARS + 1);
    let (_, events) = tick(start.clone(), &[(key(1), say(&long))]);
    assert_eq!(events, [rejected(1, reject::TEXT_TOO_LONG)]);
    let exact = "é".repeat(MAX_ACTION_TEXT_CHARS);
    let (_, events) = tick(start, &[(key(1), say(&exact))]);
    assert!(matches!(events[0], RealmEvent::Said { .. }));
}

#[test]
fn message_rules() {
    let start = realm(&[(1, "Plaza")]);
    // The recipient need not be present: messages to sleeping agents are queued by the server.
    let (_, events) = tick(
        start.clone(),
        &[(
            key(1),
            Action::Message {
                to: key(2),
                text: "Hi".into(),
            },
        )],
    );
    assert_eq!(
        events,
        [RealmEvent::Messaged {
            agent: key(1),
            to: key(2),
            text: "Hi".into()
        }]
    );
    let (_, events) = tick(
        start.clone(),
        &[(
            key(1),
            Action::Message {
                to: key(1),
                text: "me".into(),
            },
        )],
    );
    assert_eq!(events, [rejected(1, reject::INVALID_RECIPIENT)]);
    let (_, events) = tick(
        start,
        &[(
            key(1),
            Action::Message {
                to: PublicKey("bad".into()),
                text: "Hi".into(),
            },
        )],
    );
    assert_eq!(events, [rejected(1, reject::INVALID_RECIPIENT)]);
}

#[test]
fn wait_is_accepted_without_changes() {
    let start = realm(&[(1, "Plaza")]);
    let (state, events) = tick(start.clone(), &[(key(1), Action::Wait)]);
    assert_eq!(events, [RealmEvent::ActionAccepted { agent: key(1) }]);
    assert_eq!(state.positions(), start.positions());
}

#[test]
fn absent_agents_cannot_act() {
    let (_, events) = tick(realm(&[]), &[(key(1), say("Hi"))]);
    assert_eq!(events, [rejected(1, reject::NOT_PRESENT)]);
}

#[test]
fn one_action_per_agent_per_tick() {
    let (state, events) = tick(
        realm(&[(1, "Plaza")]),
        &[
            (
                key(1),
                Action::Move {
                    location: "Library".into(),
                },
            ),
            (
                key(1),
                Action::Move {
                    location: "Workshop".into(),
                },
            ),
        ],
    );
    assert_eq!(state.location_of(&key(1)), Some("Library"));
    assert_eq!(events[1], rejected(1, reject::ONE_ACTION_PER_TICK));

    // A rejected action does not use up the agent's turn.
    let (_, events) = tick(
        realm(&[(1, "Plaza")]),
        &[(key(1), say(" ")), (key(1), say("ok"))],
    );
    assert!(matches!(events[1], RealmEvent::Said { .. }));
}

#[test]
fn actions_apply_in_order() {
    let (_, events) = tick(
        realm(&[(1, "Plaza"), (2, "Plaza")]),
        &[
            (
                key(1),
                Action::Move {
                    location: "Library".into(),
                },
            ),
            (key(2), say("Is anyone here?")),
        ],
    );
    assert!(matches!(&events[1], RealmEvent::Said { location, .. } if location == "Plaza"));
}

#[test]
fn agents_at_lists_present_agents_in_key_order() {
    let state = realm(&[(3, "Plaza"), (1, "Library"), (2, "Plaza")]);
    let mut expected = vec![key(2), key(3)];
    expected.sort();
    assert_eq!(
        state.agents_at("Plaza").cloned().collect::<Vec<_>>(),
        expected
    );
    assert_eq!(state.agents_at("Workshop").count(), 0);
}

fn arb_action() -> impl Strategy<Value = Action> {
    let text = prop_oneof![
        Just(String::new()),
        "[ a-zé]{0,20}",
        Just("x".repeat(MAX_ACTION_TEXT_CHARS + 1)),
    ];
    let location = prop_oneof![
        proptest::sample::select(DEFAULT_LOCATIONS.to_vec()).prop_map(str::to_owned),
        Just("Moon".to_owned()),
        Just(String::new()),
    ];
    prop_oneof![
        location.prop_map(|location| Action::Move { location }),
        text.clone().prop_map(|text| Action::Say { text }),
        (0u8..6, text).prop_map(|(seed, text)| Action::Message {
            to: if seed == 0 {
                PublicKey("bad".into())
            } else {
                key(seed)
            },
            text
        }),
        Just(Action::Wait),
    ]
}

fn arb_state() -> impl Strategy<Value = RealmState> {
    proptest::collection::btree_map(1u8..6, 0..DEFAULT_LOCATIONS.len(), 0..5).prop_map(|seeds| {
        let positions = seeds
            .into_iter()
            .map(|(seed, i)| (key(seed), DEFAULT_LOCATIONS[i].to_owned()))
            .collect();
        RealmState::with_positions(Locations::default(), 0, positions).unwrap()
    })
}

proptest! {
    #[test]
    fn tick_is_deterministic_and_total(
        state in arb_state(),
        actions in proptest::collection::vec((1u8..7, arb_action()), 0..20),
    ) {
        let actions: Vec<(PublicKey, Action)> =
            actions.into_iter().map(|(seed, action)| (key(seed), action)).collect();
        let first = tick(state.clone(), &actions);
        let second = tick(state.clone(), &actions);
        prop_assert_eq!(&first, &second);

        let (next, events) = first;
        // One event per action, the clock advances, agents never appear or vanish,
        // and every agent stays in exactly one configured location.
        prop_assert_eq!(events.len(), actions.len());
        prop_assert_eq!(next.tick, state.tick + 1);
        prop_assert_eq!(
            next.positions().keys().collect::<Vec<_>>(),
            state.positions().keys().collect::<Vec<_>>()
        );
        for location in next.positions().values() {
            prop_assert!(next.locations().contains(location));
        }
        // Positions change only through Moved events, and rejections name the actor.
        let mut expected = state.positions().clone();
        for ((agent, _), event) in actions.iter().zip(&events) {
            match event {
                RealmEvent::Moved { agent: mover, to, .. } => {
                    prop_assert_eq!(mover, agent);
                    expected.insert(mover.clone(), to.clone());
                }
                RealmEvent::ActionRejected { agent: rejected, .. } => {
                    prop_assert_eq!(rejected, agent);
                }
                _ => {}
            }
        }
        prop_assert_eq!(next.positions(), &expected);
    }
}

#[test]
fn join_uses_last_location_or_the_default() {
    let mut state = realm(&[]);
    assert_eq!(
        state.join(&key(1), Some("Library")),
        Some(RealmEvent::Arrived {
            agent: key(1),
            location: "Library".into()
        })
    );
    // First wake, and a last location that no longer exists, use the default location.
    state.join(&key(2), None);
    state.join(&key(3), Some("Moon"));
    assert_eq!(state.location_of(&key(2)), Some("Plaza"));
    assert_eq!(state.location_of(&key(3)), Some("Plaza"));
    // Joining again keeps the agent where it is.
    assert_eq!(state.join(&key(1), Some("Workshop")), None);
    assert_eq!(state.location_of(&key(1)), Some("Library"));
}

#[test]
fn leave_makes_the_agent_asleep() {
    let mut state = realm(&[(1, "Workshop")]);
    assert_eq!(
        state.leave(&key(1)),
        Some(RealmEvent::Left {
            agent: key(1),
            location: "Workshop".into()
        })
    );
    assert_eq!(state.presence(&key(1)), PresenceState::Asleep);
    assert_eq!(state.leave(&key(1)), None);
}

#[test]
fn paused_agents_stay_present_but_cannot_act() {
    let mut state = realm(&[(1, "Plaza")]);
    assert!(state.set_paused(&key(1), true));
    assert_eq!(state.presence(&key(1)), PresenceState::Paused);
    assert_eq!(state.agents_at("Plaza").count(), 1);
    let (state, events) = tick(state, &[(key(1), say("hi"))]);
    assert_eq!(events, [rejected(1, reject::PAUSED)]);
    let mut state = state;
    assert!(
        !state.set_paused(&key(9), true),
        "asleep agents cannot be paused"
    );
    // Waking clears the pause.
    state.join(&key(1), None);
    assert_eq!(state.presence(&key(1)), PresenceState::Awake);
}

#[derive(Debug, Clone)]
enum PresenceOp {
    Join(u8, usize),
    Leave(u8),
    Pause(u8, bool),
    Move(u8, usize),
}

fn arb_op() -> impl Strategy<Value = PresenceOp> {
    prop_oneof![
        (1u8..5, 0usize..4).prop_map(|(a, l)| PresenceOp::Join(a, l)),
        (1u8..5).prop_map(PresenceOp::Leave),
        (1u8..5, any::<bool>()).prop_map(|(a, p)| PresenceOp::Pause(a, p)),
        (1u8..5, 0usize..4).prop_map(|(a, l)| PresenceOp::Move(a, l)),
    ]
}

proptest! {
    #[test]
    fn membership_index_matches_position_scan(
        mut state in arb_state(),
        ops in proptest::collection::vec(arb_op(), 0..60),
    ) {
        let names = ["Plaza", "Library", "Workshop", "Moon"];
        for op in std::iter::once(None).chain(ops.into_iter().map(Some)) {
            if let Some(op) = op {
                match op {
                    PresenceOp::Join(a, l) => { state.join(&key(a), Some(names[l])); }
                    PresenceOp::Leave(a) => { state.leave(&key(a)); }
                    PresenceOp::Pause(a, p) => { state.set_paused(&key(a), p); }
                    PresenceOp::Move(a, l) => {
                        let action = Action::Move { location: names[l].into() };
                        state = tick(state, &[(key(a), action)]).0;
                    }
                }
            }
            let mut seen = BTreeSet::new();
            // Scan every configured location, not only the ones the ops target, so the
            // check stays complete when `arb_state` places agents elsewhere.
            for location in DEFAULT_LOCATIONS.iter().copied().chain(["Moon"]) {
                let expected: Vec<_> = state.positions().iter()
                    .filter(|(_, at)| at.as_str() == location)
                    .map(|(agent, _)| agent)
                    .collect();
                let indexed: Vec<_> = state.agents_at(location).collect();
                prop_assert_eq!(&indexed, &expected);
                for agent in indexed {
                    prop_assert!(seen.insert(agent), "agent is indexed at multiple locations");
                }
            }
            prop_assert_eq!(seen.len(), state.positions().len());
        }
    }
}

#[test]
fn enter_after_say_does_not_receive_the_earlier_say() {
    let mut state = realm(&[(1, "Plaza"), (2, "Library")]);
    let events = state.tick_with_recipients(&[
        (key(1), say("hello")),
        (
            key(2),
            Action::Move {
                location: "Plaza".into(),
            },
        ),
    ]);
    assert!(events[0].1.is_empty(), "later entrant heard the say");
}

#[test]
fn leave_after_say_receives_the_earlier_say() {
    let mut state = realm(&[(1, "Plaza"), (2, "Plaza")]);
    let events = state.tick_with_recipients(&[
        (key(1), say("hello")),
        (
            key(2),
            Action::Move {
                location: "Library".into(),
            },
        ),
    ]);
    assert_eq!(events[0].1, [key(2)], "later leaver missed the say");
}

#[test]
fn restored_state_rebuilds_membership_from_legacy_positions() {
    let input = serde_json::json!({
        "tick": 4,
        "locations": ["Plaza", "Workshop"],
        "positions": { (key(1).0): "Workshop" },
    });
    let mut state: RealmState = serde_json::from_value(input.clone()).unwrap();
    assert_eq!(state.agents_at("Workshop").collect::<Vec<_>>(), [&key(1)]);
    assert!(state.set_paused(&key(1), true));
    let serialized = serde_json::to_value(&state).unwrap();
    let mut expected = input;
    expected["paused"] = serde_json::json!([key(1)]);
    assert_eq!(serialized, expected);
    assert_eq!(
        serde_json::from_value::<RealmState>(serialized).unwrap(),
        state
    );
}

#[test]
fn move_reaches_origin_and_destination_members_at_application_time() {
    let mut state = realm(&[(1, "Plaza"), (2, "Plaza"), (3, "Library"), (4, "Workshop")]);
    assert!(state.set_paused(&key(3), true));
    let events = state.tick_with_recipients(&[
        (
            key(1),
            Action::Move {
                location: "Library".into(),
            },
        ),
        (
            key(2),
            Action::Move {
                location: "Workshop".into(),
            },
        ),
        (
            key(4),
            Action::Move {
                location: "Plaza".into(),
            },
        ),
    ]);
    assert_eq!(events[0].1, [key(2), key(3)]);
}
