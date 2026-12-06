use super::*;

fn key(name: &str) -> PublicKey {
    PublicKey(name.into())
}

fn realm() -> (SandboxRealm, AgentId, AgentId, AgentId) {
    let sandbox = SandboxRealm::new(Locations::default());
    let (a, b, c) = (AgentId::new(), AgentId::new(), AgentId::new());
    sandbox.join(a, key("ada"), None);
    sandbox.join(b, key("bob"), Some("Plaza"));
    sandbox.join(c, key("cyd"), Some("Library"));
    // Drop the arrival notices.
    for name in ["ada", "bob", "cyd"] {
        sandbox.take_input(&key(name));
    }
    (sandbox, a, b, c)
}

#[tokio::test]
async fn say_is_heard_only_at_the_same_location() {
    let (sandbox, a, _, _) = realm();
    let outcome = sandbox
        .dispatch(a, 1, Action::Say { text: "Hi!".into() })
        .await
        .unwrap();
    assert_eq!(outcome, ActionOutcome::Accepted { detail: None });
    assert_eq!(sandbox.take_input(&key("bob")).0.len(), 1);
    assert!(sandbox.take_input(&key("cyd")).0.is_empty());
    assert!(sandbox.take_input(&key("ada")).0.is_empty());
}

#[tokio::test]
async fn move_is_seen_from_both_locations_and_updates_views() {
    let (sandbox, a, _, _) = realm();
    sandbox
        .dispatch(
            a,
            1,
            Action::Move {
                location: "Library".into(),
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        sandbox.take_input(&key("bob")).0.as_slice(),
        [RealmEvent::Moved { .. }]
    ));
    assert!(matches!(
        sandbox.take_input(&key("cyd")).0.as_slice(),
        [RealmEvent::Moved { .. }]
    ));
    let view = sandbox.view(&key("ada")).unwrap();
    assert_eq!(view.location, "Library");
    assert_eq!(view.present, [key("cyd")]);
    assert_eq!(view.locations, ["Plaza", "Library", "Workshop"]);
}

#[tokio::test]
async fn messages_reach_the_recipient_anywhere() {
    let (sandbox, a, _, _) = realm();
    let to = aworld_core::crypto::AgentSecretKey::from_bytes(&[7; 32]).public_key();
    let d = AgentId::new();
    sandbox.join(d, to.clone(), Some("Workshop"));
    sandbox
        .dispatch(
            a,
            1,
            Action::Message {
                to: to.clone(),
                text: "psst".into(),
            },
        )
        .await
        .unwrap();
    let (_, messages) = sandbox.take_input(&to);
    assert_eq!(messages[0].text, "psst");
    assert_eq!(messages[0].from, key("ada"));
}

#[tokio::test]
async fn rejected_actions_change_nothing() {
    let (sandbox, a, _, _) = realm();
    let before = sandbox.state().unwrap();
    let outcome = sandbox
        .dispatch(
            a,
            1,
            Action::Move {
                location: "Plaza".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        outcome,
        ActionOutcome::Rejected {
            reason: "already_there".into()
        }
    );
    assert_eq!(sandbox.state().unwrap(), before);
    assert!(
        sandbox
            .dispatch(AgentId::new(), 1, Action::Wait)
            .await
            .is_err()
    );
}
