use aworld_core::crypto::{AgentSecretKey, SECRET_KEY_LEN};
use aworld_core::envelope::{Kind, UnsignedEnvelope};

use super::*;
use crate::config::RuntimeConfig;
use crate::identity::MemoryKeychain;
use crate::message_history::{Direction, HistoryEntry};
use crate::store::tests::soul;

const T0: i64 = 1_765_000_000;

fn at(offset_secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(T0 + offset_secs).unwrap()
}

async fn agent(store: &Store, keychain: &MemoryKeychain, n: u128) -> (AgentId, PublicKey) {
    let soul = store
        .birth_agent(None, soul(n), keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    (soul.identity.agent_id, soul.identity.public_key)
}

/// A signed envelope of `kind` from a fixed remote sender, delivered to `to`.
fn delivery(kind: Kind, to: &PublicKey, text: &str) -> Delivered {
    let sender = AgentSecretKey::from_bytes(&[7; SECRET_KEY_LEN]);
    let envelope = UnsignedEnvelope {
        id: Uuid::now_v7(),
        from: sender.public_key(),
        to: (kind == Kind::Message).then(|| to.clone()),
        kind,
        body: serde_json::json!({ "text": text })
            .as_object()
            .cloned()
            .unwrap(),
        ts: 0,
    }
    .sign(&sender)
    .unwrap();
    Delivered {
        agent: to.clone(),
        envelope,
    }
}

fn message(to: &PublicKey, text: &str) -> Delivered {
    delivery(Kind::Message, to, text)
}

#[tokio::test]
async fn a_delivery_is_stored_once_in_inbox_and_history() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, key) = agent(&store, &MemoryKeychain::default(), 1).await;
    let inbox = store.message_inbox();
    let hello = message(&key, "Meet me at the Library.");

    assert_eq!(inbox.persist(&hello, at(0)).await.unwrap(), Persisted::New);
    assert_eq!(
        inbox.persist(&hello, at(5)).await.unwrap(),
        Persisted::Duplicate
    );

    let pending = inbox.pending(id, PENDING_LIMIT).await.unwrap();
    assert_eq!(pending, vec![hello.to_incoming().unwrap()]);
    assert_eq!(pending[0].envelope_id, Some(hello.envelope.id));
    let history = store.message_history().list(id, None, 10).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].id, hello.envelope.id);
    assert_eq!(history[0].direction, Direction::In);
    assert_eq!(history[0].at, at(0));
}

#[tokio::test]
async fn a_delivery_for_an_unknown_agent_is_refused_and_not_stored() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, _) = agent(&store, &MemoryKeychain::default(), 1).await;
    let stranger = AgentSecretKey::from_bytes(&[9; SECRET_KEY_LEN]).public_key();

    assert!(
        store
            .message_inbox()
            .persist(&message(&stranger, "Hello?"), at(0))
            .await
            .is_err()
    );
    assert_eq!(store.message_inbox().pending_count(id).await.unwrap(), 0);
}

#[tokio::test]
async fn envelopes_that_are_not_direct_messages_are_ignored() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, key) = agent(&store, &MemoryKeychain::default(), 1).await;

    assert_eq!(
        store
            .message_inbox()
            .persist(&delivery(Kind::Say, &key, "Hi all"), at(0))
            .await
            .unwrap(),
        Persisted::Ignored
    );
    assert_eq!(store.message_inbox().pending_count(id).await.unwrap(), 0);
    assert!(
        store
            .message_history()
            .list(id, None, 10)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn pending_is_oldest_first_and_bounded() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, key) = agent(&store, &MemoryKeychain::default(), 1).await;
    let inbox = store.message_inbox();
    for n in 0..5 {
        inbox
            .persist(&message(&key, &format!("line {n}")), at(n))
            .await
            .unwrap();
    }
    let texts: Vec<String> = inbox
        .pending(id, 3)
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(texts, ["line 0", "line 1", "line 2"]);
}

#[tokio::test]
async fn processed_messages_leave_the_inbox_and_their_text_stays_only_in_history() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, key) = agent(&store, &MemoryKeychain::default(), 1).await;
    let inbox = store.message_inbox();
    let first = message(&key, "first");
    let second = message(&key, "second");
    inbox.persist(&first, at(0)).await.unwrap();
    inbox.persist(&second, at(1)).await.unwrap();

    let mut tx = store.pool().begin().await.unwrap();
    let changed = MessageInbox::mark_processed_on(&mut tx, id, &[first.envelope.id], at(2))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(changed, 1);

    assert_eq!(
        inbox.pending(id, PENDING_LIMIT).await.unwrap(),
        vec![second.to_incoming().unwrap()]
    );
    let stored: (String, Option<i64>) =
        sqlx::query_as("SELECT text, processed_at_us FROM message_inbox WHERE envelope_id = ?")
            .bind(first.envelope.id.to_string())
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(stored.0, "", "text cleared once processed");
    assert!(stored.1.is_some());
    // A late redelivery of a processed message is still a duplicate.
    assert_eq!(
        inbox.persist(&first, at(3)).await.unwrap(),
        Persisted::Duplicate
    );
    assert_eq!(inbox.pending_count(id).await.unwrap(), 1);
    assert!(
        store
            .message_history()
            .list(id, None, 10)
            .await
            .unwrap()
            .iter()
            .any(|e| e.text == "first")
    );
}

#[tokio::test]
async fn unprocessed_messages_survive_a_restart_and_redeliveries_stay_duplicates() {
    let dir = std::env::temp_dir().join(format!("aworld-inbox-{}", Uuid::now_v7()));
    let keychain = MemoryKeychain::default();
    let store = Store::open(&dir).await.unwrap();
    let (id, key) = agent(&store, &keychain, 1).await;
    let hello = message(&key, "Did you find the old map?");
    store.message_inbox().persist(&hello, at(0)).await.unwrap();
    store.close().await;

    let store = Store::open(&dir).await.unwrap();
    let inbox = store.message_inbox();
    assert_eq!(
        inbox.pending(id, PENDING_LIMIT).await.unwrap(),
        vec![hello.to_incoming().unwrap()],
        "given to the agent again after the restart"
    );
    assert_eq!(
        inbox.persist(&hello, at(9)).await.unwrap(),
        Persisted::Duplicate,
        "the server's redelivery is recognised"
    );
    store.close().await;
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn sender_and_recipient_in_one_app_both_keep_their_history_rows() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let (sender, _) = agent(&store, &keychain, 1).await;
    let (recipient, key) = agent(&store, &keychain, 2).await;
    let hello = message(&key, "Hello from the next room.");
    let outbound = HistoryEntry {
        agent_id: sender,
        direction: Direction::Out,
        ..hello.to_history_entry(recipient, at(0)).unwrap()
    };
    assert!(store.message_history().record(&outbound).await.unwrap());

    assert_eq!(
        store.message_inbox().persist(&hello, at(0)).await.unwrap(),
        Persisted::New
    );
    assert_eq!(
        store
            .message_history()
            .list(sender, None, 10)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        store
            .message_history()
            .list(recipient, None, 10)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn deleting_a_message_before_it_is_perceived_removes_it_from_the_inbox() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, key) = agent(&store, &MemoryKeychain::default(), 1).await;
    let inbox = store.message_inbox();
    let first = message(&key, "first");
    let second = message(&key, "second");
    inbox.persist(&first, at(0)).await.unwrap();
    inbox.persist(&second, at(1)).await.unwrap();

    assert!(
        store
            .message_history()
            .delete(id, first.envelope.id)
            .await
            .unwrap()
    );
    assert_eq!(inbox.pending_count(id).await.unwrap(), 1);
    store.message_history().delete_all(id).await.unwrap();
    assert_eq!(inbox.pending_count(id).await.unwrap(), 0);
}

#[tokio::test]
async fn retention_prunes_old_inbox_rows() {
    let store = Store::open_in_memory().await.unwrap();
    let (id, key) = agent(&store, &MemoryKeychain::default(), 1).await;
    store
        .message_inbox()
        .persist(&message(&key, "old"), at(0))
        .await
        .unwrap();
    store
        .message_history()
        .prune(at(0) + time::Duration::days(31), 30)
        .await
        .unwrap();
    assert_eq!(store.message_inbox().pending_count(id).await.unwrap(), 0);
}
