use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use proptest::prelude::*;

use super::*;
use crate::{Action, DEFAULT_LOCATIONS, Locations, RealmState, tick};

fn key(seed: u8) -> PublicKey {
    AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN]).public_key()
}

fn arrived(seed: u8, location: &str) -> RealmEvent {
    RealmEvent::Arrived {
        agent: key(seed),
        location: location.into(),
    }
}

fn moved(seed: u8, from: &str, to: &str) -> RealmEvent {
    RealmEvent::Moved {
        agent: key(seed),
        from: from.into(),
        to: to.into(),
    }
}

#[test]
fn arrivals_moves_and_departures_fold_into_positions() {
    let events = [
        arrived(1, "Plaza"),
        arrived(2, "Plaza"),
        moved(1, "Plaza", "Library"),
        RealmEvent::Said {
            agent: key(1),
            location: "Library".into(),
            text: "Quiet here.".into(),
        },
        RealmEvent::Messaged {
            agent: key(2),
            to: key(1),
            text: String::new(),
        },
        RealmEvent::Left {
            agent: key(2),
            location: "Plaza".into(),
        },
    ];
    let positions = replay_positions(BTreeMap::new(), &events).unwrap();
    assert_eq!(positions, BTreeMap::from([(key(1), "Library".to_owned())]));
}

#[test]
fn replay_continues_from_a_snapshot() {
    let start = BTreeMap::from([(key(1), "Workshop".to_owned())]);
    let positions = replay_positions(start, &[moved(1, "Workshop", "Plaza")]).unwrap();
    assert_eq!(positions, BTreeMap::from([(key(1), "Plaza".to_owned())]));
}

#[test]
fn inconsistent_sequences_name_the_first_bad_event() {
    assert_eq!(
        replay_positions(BTreeMap::new(), &[arrived(1, "Plaza"), arrived(1, "Plaza")]),
        Err(ReplayError::AlreadyPresent { index: 1 })
    );
    assert_eq!(
        replay_positions(BTreeMap::new(), &[moved(1, "Plaza", "Library")]),
        Err(ReplayError::NotPresent { index: 0 })
    );
    assert_eq!(
        replay_positions(
            BTreeMap::new(),
            &[arrived(1, "Plaza"), moved(1, "Library", "Workshop")]
        ),
        Err(ReplayError::WrongLocation {
            index: 1,
            actual: "Plaza".into(),
            recorded: "Library".into(),
        })
    );
    assert_eq!(
        replay_positions(
            BTreeMap::new(),
            &[RealmEvent::Left {
                agent: key(1),
                location: "Plaza".into()
            }]
        ),
        Err(ReplayError::NotPresent { index: 0 })
    );
}

#[derive(Debug, Clone)]
enum Op {
    Join(u8, usize),
    Leave(u8),
    Pause(u8, bool),
    Tick(Vec<(u8, Action)>),
}

fn arb_action() -> impl Strategy<Value = Action> {
    let location = prop_oneof![
        proptest::sample::select(DEFAULT_LOCATIONS.to_vec()).prop_map(str::to_owned),
        Just("Moon".to_owned()),
    ];
    prop_oneof![
        location.prop_map(|location| Action::Move { location }),
        "[a-z ]{0,12}".prop_map(|text| Action::Say { text }),
        (1u8..6, "[a-z]{0,8}").prop_map(|(seed, text)| Action::Message {
            to: key(seed),
            text
        }),
        Just(Action::Wait),
    ]
}

fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (1u8..6, 0usize..5).prop_map(|(a, l)| Op::Join(a, l)),
        (1u8..6).prop_map(Op::Leave),
        (1u8..6, any::<bool>()).prop_map(|(a, p)| Op::Pause(a, p)),
        proptest::collection::vec((1u8..7, arb_action()), 0..6).prop_map(Op::Tick),
    ]
}

proptest! {
    /// Every event the realm rules emit, replayed from the starting positions, reproduces the
    /// live positions: the event stream is a complete record of presence and location.
    #[test]
    fn emitted_events_replay_to_the_live_positions(
        start in proptest::collection::btree_map(1u8..6, 0..DEFAULT_LOCATIONS.len(), 0..5),
        ops in proptest::collection::vec(arb_op(), 0..40),
    ) {
        let start: BTreeMap<PublicKey, String> = start
            .into_iter()
            .map(|(seed, i)| (key(seed), DEFAULT_LOCATIONS[i].to_owned()))
            .collect();
        let mut state = RealmState::with_positions(Locations::default(), 0, start.clone()).unwrap();
        let names = ["Plaza", "Library", "Workshop", "Moon", ""];
        let mut log = Vec::new();
        for op in ops {
            match op {
                Op::Join(a, l) => log.extend(state.join(&key(a), Some(names[l]))),
                Op::Leave(a) => log.extend(state.leave(&key(a))),
                Op::Pause(a, p) => { state.set_paused(&key(a), p); }
                Op::Tick(actions) => {
                    let actions: Vec<_> =
                        actions.into_iter().map(|(seed, action)| (key(seed), action)).collect();
                    let (next, events) = tick(state, &actions);
                    state = next;
                    log.extend(events);
                }
            }
        }
        prop_assert_eq!(&replay_positions(start, &log).unwrap(), state.positions());
    }
}
