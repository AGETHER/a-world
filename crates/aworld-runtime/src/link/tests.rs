use aworld_core::crypto::SECRET_KEY_LEN;

use super::*;

fn key(seed: u8) -> Arc<AgentSecretKey> {
    Arc::new(AgentSecretKey::from_bytes(&[seed; SECRET_KEY_LEN]))
}

/// A delivery store for clients that never receive a delivery.
struct Discard;

impl DeliveryStore for Discard {
    fn persist<'a>(&'a self, _: &'a Delivered) -> PersistFuture<'a> {
        Box::pin(async { Ok(crate::inbox::Persisted::Ignored) })
    }
}

fn discard() -> Arc<dyn DeliveryStore> {
    Arc::new(Discard)
}

fn envelope(kind: Kind, to: Option<PublicKey>, body: Value) -> Envelope {
    UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: key(1).public_key(),
        to,
        kind,
        body: body.as_object().cloned().unwrap_or_default(),
        ts: 0,
    }
    .sign(&key(1))
    .unwrap()
}

#[test]
fn delivered_message_becomes_incoming_message() {
    let delivered = Delivered {
        agent: key(2).public_key(),
        envelope: envelope(
            Kind::Message,
            Some(key(2).public_key()),
            json!({"text": "Hi"}),
        ),
    };
    assert_eq!(
        delivered.to_incoming(),
        Some(IncomingMessage {
            from: key(1).public_key(),
            text: "Hi".into(),
            envelope_id: Some(delivered.envelope.id),
        })
    );
    let say = Delivered {
        agent: key(2).public_key(),
        envelope: envelope(Kind::Say, None, json!({"text": "Hi"})),
    };
    assert_eq!(say.to_incoming(), None);
}

#[test]
fn inbox_buffers_per_agent_and_drops_oldest() {
    let inbox = Inbox::with_limit(2);
    let to = key(2).public_key();
    for text in ["a", "b", "c"] {
        assert!(inbox.push(&Delivered {
            agent: to.clone(),
            envelope: envelope(Kind::Message, Some(to.clone()), json!({ "text": text })),
        }));
    }
    let texts: Vec<String> = inbox.take(&to).into_iter().map(|m| m.text).collect();
    assert_eq!(texts, ["b", "c"]);
    assert!(inbox.take(&to).is_empty());
    assert!(inbox.take(&key(3).public_key()).is_empty());
}

#[test]
fn recent_ids_suppress_duplicates_and_stay_bounded() {
    let mut recent = RecentIds::new();
    let first = Uuid::now_v7();
    assert!(recent.insert(first));
    assert!(!recent.insert(first));
    for _ in 0..RECENT_IDS {
        recent.insert(Uuid::now_v7());
    }
    assert!(recent.set.len() <= RECENT_IDS);
    assert!(recent.insert(first), "oldest IDs are forgotten");
}

fn unreachable(url: &str) -> LinkConfig {
    LinkConfig {
        url: url.into(),
        min_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(40),
        reply_timeout: Duration::from_secs(2),
        ..LinkConfig::default()
    }
}

#[tokio::test]
async fn sends_fail_fast_while_disconnected() {
    // Port 9 (discard) on localhost is closed in test environments.
    let agent = key(1);
    let (client, _delivered) = LinkClient::start(
        unreachable("ws://127.0.0.1:9/link"),
        vec![agent.clone()],
        discard(),
    );
    let result = client
        .send(&agent.public_key(), Kind::Wait, None, Map::new())
        .await;
    assert!(
        matches!(
            result,
            Err(LinkError::NotConnected | LinkError::NotAuthenticated)
        ),
        "{result:?}"
    );
    assert_eq!(*client.status().borrow(), LinkStatus::Connecting);
}

#[tokio::test]
async fn unknown_sender_is_refused_locally() {
    let (client, _delivered) = LinkClient::start(
        unreachable("ws://127.0.0.1:9/link"),
        vec![key(1)],
        discard(),
    );
    let result = client
        .send(&key(2).public_key(), Kind::Wait, None, Map::new())
        .await;
    assert_eq!(result, Err(LinkError::NotAuthenticated));
}

#[tokio::test]
async fn tls_urls_are_supported_without_panicking() {
    let (client, _delivered) = LinkClient::start(
        unreachable("wss://127.0.0.1:9/link"),
        vec![key(1)],
        discard(),
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(*client.status().borrow(), LinkStatus::Connecting);
    assert!(
        !client.task.is_finished(),
        "connection task must keep retrying"
    );
}

#[test]
fn outgoing_actions_are_checked_before_sending() {
    let to = key(2).public_key();
    let body = |v: Value| v.as_object().cloned().unwrap_or_default();
    assert!(check_outgoing(Kind::Say, None, &body(json!({"text": "hi"}))).is_ok());
    assert!(check_outgoing(Kind::Message, Some(&to), &body(json!({"text": "hi"}))).is_ok());
    assert!(check_outgoing(Kind::Move, None, &body(json!({"location": "Plaza"}))).is_ok());
    assert!(check_outgoing(Kind::Wait, None, &Map::new()).is_ok());

    let oversized = body(json!({"text": "x".repeat(1_001)}));
    assert!(matches!(
        check_outgoing(Kind::Say, None, &oversized),
        Err(LinkError::InvalidAction(_))
    ));
    for (kind, value) in [
        (Kind::Say, json!({"text": "  "})),
        (Kind::Say, json!({"words": "hi"})),
        (Kind::Say, json!({"text": "hi", "type": "move"})),
        (Kind::Wait, json!({"x": 1})),
        (Kind::Move, json!({"location": ""})),
    ] {
        assert!(
            check_outgoing(kind, None, &body(value)).is_err(),
            "{kind:?}"
        );
    }
    assert!(check_outgoing(Kind::Message, None, &body(json!({"text": "hi"}))).is_err());
}

#[tokio::test]
async fn oversized_text_is_rejected_before_sending() {
    let agent = key(1);
    let (client, _delivered) = LinkClient::start(
        unreachable("ws://127.0.0.1:9/link"),
        vec![agent.clone()],
        discard(),
    );
    let body = json!({"text": "x".repeat(1_001)})
        .as_object()
        .cloned()
        .unwrap_or_default();
    let result = client
        .send(&agent.public_key(), Kind::Say, None, body)
        .await;
    assert!(
        matches!(result, Err(LinkError::InvalidAction(_))),
        "{result:?}"
    );
}
