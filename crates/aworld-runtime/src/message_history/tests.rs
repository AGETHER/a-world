use time::Duration;

use super::*;
use crate::config::RuntimeConfig;
use crate::identity::MemoryKeychain;
use crate::lifecycle::{AgentState, TransitionReason};
use crate::store::tests::soul;

const T0: i64 = 1_765_000_000;

fn at(offset_secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(T0 + offset_secs).unwrap()
}

async fn agent(store: &Store, keychain: &MemoryKeychain, n: u128) -> AgentId {
    store
        .birth_agent(None, soul(n), keychain, &RuntimeConfig::default())
        .await
        .unwrap()
        .identity
        .agent_id
}

fn say(agent: AgentId, text: &str, when: OffsetDateTime) -> HistoryEntry {
    HistoryEntry {
        id: Uuid::now_v7(),
        agent_id: agent,
        direction: Direction::In,
        kind: MessageKind::Say,
        sender: PublicKey("mira".into()),
        recipient: None,
        location: Some("Plaza".into()),
        text: text.into(),
        at: when,
    }
}

fn direct(agent: AgentId, text: &str, when: OffsetDateTime) -> HistoryEntry {
    HistoryEntry {
        direction: Direction::Out,
        kind: MessageKind::Message,
        sender: PublicKey("ada".into()),
        recipient: Some(PublicKey("mira".into())),
        location: None,
        ..say(agent, text, when)
    }
}

#[tokio::test]
async fn history_survives_reopening_the_database() {
    let dir = std::env::temp_dir().join(format!("aworld-history-{}", Uuid::now_v7()));
    let keychain = MemoryKeychain::default();
    let store = Store::open(&dir).await.unwrap();
    let id = agent(&store, &keychain, 1).await;
    let entry = direct(id, "See you at the Library.", at(0));
    store.message_history().record(&entry).await.unwrap();
    store.close().await;

    let store = Store::open(&dir).await.unwrap();
    assert_eq!(
        store.message_history().list(id, None, 10).await.unwrap(),
        [entry]
    );
    store.close().await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn list_is_newest_first_per_agent_and_pages_back() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let ada = agent(&store, &keychain, 1).await;
    let bob = agent(&store, &keychain, 2).await;
    let history = store.message_history();
    // Sub-second timestamps must still order correctly.
    for (i, text) in ["one", "two", "three"].iter().enumerate() {
        let when = at(0) + Duration::milliseconds(400 * i as i64);
        history.record(&say(ada, text, when)).await.unwrap();
    }
    history
        .record(&say(bob, "other agent", at(5)))
        .await
        .unwrap();

    let all = history.list(ada, None, 10).await.unwrap();
    let texts: Vec<_> = all.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["three", "two", "one"]);
    let older = history.list(ada, Some(all[0].at), 10).await.unwrap();
    assert_eq!(older.len(), 2);
    assert_eq!(history.list(ada, None, 1).await.unwrap().len(), 1);
}

#[tokio::test]
async fn redelivered_message_is_stored_once() {
    let store = Store::open_in_memory().await.unwrap();
    let ada = agent(&store, &MemoryKeychain::default(), 1).await;
    let entry = say(ada, "hello", at(0));
    assert!(store.message_history().record(&entry).await.unwrap());
    assert!(!store.message_history().record(&entry).await.unwrap());
    assert!(
        store
            .message_history()
            .has_inbound(ada, entry.id)
            .await
            .unwrap()
    );
    assert_eq!(
        store
            .message_history()
            .list(ada, None, 10)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn recipient_must_match_kind() {
    let store = Store::open_in_memory().await.unwrap();
    let ada = agent(&store, &MemoryKeychain::default(), 1).await;
    let mut bad = say(ada, "hi", at(0));
    bad.kind = MessageKind::Message;
    assert!(store.message_history().record(&bad).await.is_err());
}

#[tokio::test]
async fn retention_removes_only_old_messages() {
    let store = Store::open_in_memory().await.unwrap();
    let ada = agent(&store, &MemoryKeychain::default(), 1).await;
    let history = store.message_history();
    let now = at(0);
    history
        .record(&say(ada, "old", now - Duration::days(31)))
        .await
        .unwrap();
    history
        .record(&say(ada, "recent", now - Duration::days(29)))
        .await
        .unwrap();

    assert_eq!(history.prune(now, 30).await.unwrap(), 1);
    let left = history.list(ada, None, 10).await.unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].text, "recent");
    // A shorter retention setting removes more.
    assert_eq!(history.prune(now, 7).await.unwrap(), 1);
    assert!(history.list(ada, None, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn user_can_delete_one_message_or_all() {
    let store = Store::open_in_memory().await.unwrap();
    let ada = agent(&store, &MemoryKeychain::default(), 1).await;
    let history = store.message_history();
    let first = say(ada, "first", at(0));
    history.record(&first).await.unwrap();
    history.record(&say(ada, "second", at(1))).await.unwrap();
    history.record(&say(ada, "third", at(2))).await.unwrap();

    assert!(history.delete(ada, first.id).await.unwrap());
    assert!(!history.delete(ada, first.id).await.unwrap());
    let texts: Vec<_> = history
        .list(ada, None, 10)
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.text)
        .collect();
    assert_eq!(texts, ["third", "second"]);
    assert_eq!(history.delete_all(ada).await.unwrap(), 2);
    assert!(history.list(ada, None, 10).await.unwrap().is_empty());
}

#[tokio::test]
async fn deleting_the_agent_removes_its_history() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let ada = agent(&store, &keychain, 1).await;
    store
        .message_history()
        .record(&say(ada, "remember me", at(0)))
        .await
        .unwrap();
    store
        .transition_agent(
            ada,
            AgentState::Deleted,
            TransitionReason::UserDelete,
            &keychain,
        )
        .await
        .unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM message_history")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

#[tokio::test]
async fn history_is_not_part_of_the_soul_export() {
    let store = Store::open_in_memory().await.unwrap();
    let ada = agent(&store, &MemoryKeychain::default(), 1).await;
    store
        .message_history()
        .record(&direct(ada, "PRIVATE-HISTORY-MARKER", at(0)))
        .await
        .unwrap();
    let export = store.export_soul(ada).await.unwrap();
    assert!(!export.contains("PRIVATE-HISTORY-MARKER"));
}

#[tokio::test]
async fn rekey_migration_keeps_existing_rows_and_allows_both_directions() {
    use std::str::FromStr;

    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

    // A database at migration 0008 (history keyed by envelope ID alone) with existing rows.
    let options = SqliteConnectOptions::from_str("sqlite::memory:")
        .unwrap()
        .foreign_keys(false);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .unwrap();
    crate::store::MIGRATOR.run_to(8, &pool).await.unwrap();
    let envelope = Uuid::now_v7();
    for (id, agent, direction, kind, recipient, location) in [
        (envelope, "agent-a", "out", "message", Some("key-b"), None),
        (Uuid::now_v7(), "agent-a", "in", "say", None, Some("Plaza")),
    ] {
        sqlx::query(
            "INSERT INTO message_history (id, agent_id, direction, kind, sender, recipient, location, text, at_us)
             VALUES (?, ?, ?, ?, 'key-a', ?, ?, 'kept text', 42)",
        )
        .bind(id.to_string())
        .bind(agent)
        .bind(direction)
        .bind(kind)
        .bind(recipient)
        .bind(location)
        .execute(&pool)
        .await
        .unwrap();
    }
    let before: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT id, agent_id, direction, text, at_us FROM message_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    crate::store::MIGRATOR.run(&pool).await.unwrap();

    let after: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT id, agent_id, direction, text, at_us FROM message_history ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before, "every row is copied unchanged");
    // The recipient's inbound row for the same envelope now fits beside the outbound row.
    sqlx::query(
        "INSERT INTO message_history (id, agent_id, direction, kind, sender, recipient, location, text, at_us)
         VALUES (?, 'agent-b', 'in', 'message', 'key-a', 'key-b', NULL, 'kept text', 43)",
    )
    .bind(envelope.to_string())
    .execute(&pool)
    .await
    .unwrap();
    // The same (envelope, agent, direction) is still unique.
    assert!(
        sqlx::query(
            "INSERT INTO message_history (id, agent_id, direction, kind, sender, recipient, location, text, at_us)
             VALUES (?, 'agent-b', 'in', 'message', 'key-a', 'key-b', NULL, 'again', 44)",
        )
        .bind(envelope.to_string())
        .execute(&pool)
        .await
        .is_err()
    );
    let indexes: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'message_history'
         AND name LIKE 'idx_%' ORDER BY name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        indexes,
        ["idx_message_history_agent_at", "idx_message_history_at"]
    );
}
