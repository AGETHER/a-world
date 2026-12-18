use super::*;
use crate::identity::{KeychainError, MemoryKeychain, key_account, load_secret_key};
use crate::store::tests::soul;

#[test]
fn all_state_pairs_match_the_spec() {
    use AgentState::*;
    let table: [(AgentState, &[AgentState]); 7] = [
        (Draft, &[Born, Retired, Deleted]),
        (Born, &[Awake, Retired, Deleted]),
        (Awake, &[Paused, Asleep, Retired, Deleted]),
        (Paused, &[Awake, Asleep, Retired, Deleted]),
        (Asleep, &[Awake, Retired, Deleted]),
        (Retired, &[Deleted]),
        (Deleted, &[]),
    ];
    for (from, allowed) in table {
        for (to, _) in table {
            let result = check_transition(from, to);
            if allowed.contains(&to) {
                assert!(result.is_ok(), "{from:?} → {to:?}");
            } else {
                assert!(matches!(
                    result,
                    Err(LifecycleError::IllegalTransition { from: f, to: t })
                        if (f, t) == (from, to)
                ));
            }
        }
    }
}

struct FailingWrite(MemoryKeychain);

impl SecretStore for FailingWrite {
    fn set(&self, account: &str, secret: &[u8]) -> Result<(), KeychainError> {
        self.0.set(account, secret)?;
        Err(KeychainError::Other("failed after writing".to_owned()))
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KeychainError> {
        self.0.get(account)
    }

    fn delete(&self, account: &str) -> Result<bool, KeychainError> {
        self.0.delete(account)
    }
}

#[tokio::test]
async fn birth_rolls_back_rows_and_key_on_database_failure() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    sqlx::query(
        "CREATE TRIGGER fail_born BEFORE INSERT ON agent_lifecycle_events
         WHEN NEW.state = 'born' BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
    )
    .execute(&store.pool)
    .await
    .unwrap();
    let result = store
        .birth_agent(None, soul(1), &keychain, &RuntimeConfig::default())
        .await;
    assert!(matches!(
        result,
        Err(LifecycleError::Store(StoreError::Database(_)))
    ));
    assert!(store.list_souls().await.unwrap().is_empty());
    let events: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM agent_lifecycle_events")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(events, 0);
    let memories: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memories")
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(memories, 0);
    assert_eq!(format!("{keychain:?}"), "MemoryKeychain(0 secrets)");
}

#[tokio::test]
async fn failed_keychain_write_preserves_the_draft_and_cleans_up() {
    let store = Store::open_in_memory().await.unwrap();
    let id = store.create_draft().await.unwrap();
    let keychain = FailingWrite(MemoryKeychain::default());
    let result = store
        .birth_agent(Some(id), soul(1), &keychain, &RuntimeConfig::default())
        .await;
    assert!(matches!(result, Err(LifecycleError::Identity(_))));
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Draft)
    );
    assert!(store.get_soul(id).await.unwrap().is_none());
    assert!(keychain.get(&key_account(id)).unwrap().is_none());
}

#[tokio::test]
async fn retired_soul_is_read_only_and_confirmed_delete_removes_identifiable_data() {
    use AgentState::*;
    use TransitionReason::*;
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let mut agent = store
        .birth_agent(None, soul(1), &keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    let id = agent.identity.agent_id;
    assert_eq!(agent.meta.soul_version, 1);
    assert_eq!(agent.schema, SOUL_SCHEMA);
    assert_eq!(
        load_secret_key(&keychain, id).unwrap().public_key(),
        agent.identity.public_key
    );
    assert!(matches!(
        store
            .transition_agent(id, Asleep, UserSleep, &keychain)
            .await,
        Err(LifecycleError::IllegalTransition {
            from: Born,
            to: Asleep
        })
    ));
    assert!(matches!(
        store
            .transition_agent(id, Deleted, UserPause, &keychain)
            .await,
        Err(LifecycleError::InvalidReason { .. })
    ));
    assert_eq!(
        store
            .transition_agent(id, Retired, UserRetire, &keychain)
            .await
            .unwrap(),
        Retired
    );
    let original = agent.clone();
    agent.identity.name = "Edited".to_owned();
    assert!(matches!(store.update_soul(&mut agent).await, Err(StoreError::ReadOnly(a)) if a == id));
    assert_eq!(store.get_soul(id).await.unwrap(), Some(original));
    assert!(matches!(store.delete_soul(id).await, Err(StoreError::LifecycleManaged(a)) if a == id));
    assert_eq!(
        store
            .transition_agent(id, Deleted, UserDelete, &keychain)
            .await
            .unwrap(),
        Deleted
    );
    assert!(store.list_souls().await.unwrap().is_empty());
    assert_eq!(store.agent_state(id).await.unwrap(), None);
    assert!(keychain.get(&key_account(id)).unwrap().is_none());
    let events: Vec<(Option<String>, String, String)> =
        sqlx::query_as("SELECT agent_id, state, reason FROM agent_lifecycle_events")
            .fetch_all(&store.pool)
            .await
            .unwrap();
    assert_eq!(
        events,
        vec![(None, "deleted".to_owned(), "user_delete".to_owned())]
    );
}

#[tokio::test]
async fn device_limit_counts_retired_but_deletion_frees_a_slot() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let config = RuntimeConfig::default();
    assert_eq!(config.max_agents, 3);
    let first = store
        .birth_agent(None, soul(1), &keychain, &config)
        .await
        .unwrap()
        .identity
        .agent_id;
    store
        .transition_agent(
            first,
            AgentState::Retired,
            TransitionReason::UserRetire,
            &keychain,
        )
        .await
        .unwrap();
    for n in 2..=3 {
        store
            .birth_agent(None, soul(n), &keychain, &config)
            .await
            .unwrap();
    }
    let draft = store.create_draft().await.unwrap();
    assert!(matches!(
        store
            .birth_agent(Some(draft), soul(4), &keychain, &config)
            .await,
        Err(LifecycleError::AgentLimit { limit: 3 })
    ));
    assert!(keychain.get(&key_account(draft)).unwrap().is_none());
    assert_eq!(
        store.agent_state(draft).await.unwrap(),
        Some(AgentState::Draft)
    );
    store
        .transition_agent(
            first,
            AgentState::Deleted,
            TransitionReason::UserDelete,
            &keychain,
        )
        .await
        .unwrap();
    store
        .birth_agent(Some(draft), soul(4), &keychain, &config)
        .await
        .unwrap();
    assert_eq!(
        store.agent_state(draft).await.unwrap(),
        Some(AgentState::Born)
    );
}

#[tokio::test]
async fn state_and_transition_metadata_survive_reopen() {
    use AgentState::*;
    use TransitionReason::*;
    use time::format_description::well_known::Rfc3339;
    let dir = std::env::temp_dir().join(format!("aworld-lifecycle-test-{}", AgentId::new()));
    let keychain = MemoryKeychain::default();
    let store = Store::open(&dir).await.unwrap();
    let id = store
        .birth_agent(None, soul(1), &keychain, &RuntimeConfig::default())
        .await
        .unwrap()
        .identity
        .agent_id;
    let before = OffsetDateTime::now_utc();
    for (state, reason) in [(Awake, FirstWake), (Paused, UserPause), (Asleep, AppClosed)] {
        store
            .transition_agent(id, state, reason, &keychain)
            .await
            .unwrap();
    }
    store.close().await;
    let store = Store::open(&dir).await.unwrap();
    assert_eq!(store.agent_state(id).await.unwrap(), Some(Asleep));
    let events: Vec<(String, String)> = sqlx::query_as(
        "SELECT reason, occurred_at FROM agent_lifecycle_events WHERE agent_id = ? ORDER BY sequence",
    )
    .bind(id.to_string())
    .fetch_all(&store.pool)
    .await
    .unwrap();
    assert_eq!(
        events
            .iter()
            .map(|(reason, _)| reason.as_str())
            .collect::<Vec<_>>(),
        ["wizard_finished", "first_wake", "user_pause", "app_closed"]
    );
    for (_, timestamp) in &events[1..] {
        let at = OffsetDateTime::parse(timestamp, &Rfc3339).unwrap();
        assert!(at >= before && at <= OffsetDateTime::now_utc());
    }
    store.close().await;
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

struct FailingDelete(MemoryKeychain);

impl SecretStore for FailingDelete {
    fn set(&self, account: &str, secret: &[u8]) -> Result<(), KeychainError> {
        self.0.set(account, secret)
    }

    fn get(&self, account: &str) -> Result<Option<Vec<u8>>, KeychainError> {
        self.0.get(account)
    }

    fn delete(&self, account: &str) -> Result<bool, KeychainError> {
        self.0.delete(account)?;
        Err(KeychainError::Other("failed after deleting".to_owned()))
    }
}

#[tokio::test]
async fn failed_keychain_delete_keeps_soul_state_and_key() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = FailingDelete(MemoryKeychain::default());
    let agent = store
        .birth_agent(None, soul(1), &keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    let id = agent.identity.agent_id;
    let result = store
        .transition_agent(
            id,
            AgentState::Deleted,
            TransitionReason::UserDelete,
            &keychain,
        )
        .await;
    assert!(matches!(result, Err(LifecycleError::Identity(_))));
    assert_eq!(store.agent_state(id).await.unwrap(), Some(AgentState::Born));
    assert_eq!(
        load_secret_key(&keychain, id).unwrap().public_key(),
        agent.identity.public_key
    );
    assert_eq!(store.get_soul(id).await.unwrap(), Some(agent));
}

#[tokio::test]
async fn concurrent_births_cannot_share_the_last_slot() {
    let dir = std::env::temp_dir().join(format!("aworld-lifecycle-limit-test-{}", AgentId::new()));
    let store = Store::open(&dir).await.unwrap();
    let keychain = MemoryKeychain::default();
    let config = RuntimeConfig {
        max_agents: 1,
        ..RuntimeConfig::default()
    };
    let (a, b) = tokio::join!(
        store.birth_agent(None, soul(1), &keychain, &config),
        store.birth_agent(None, soul(2), &keychain, &config),
    );
    assert!(matches!(
        (a, b),
        (Ok(_), Err(LifecycleError::AgentLimit { limit: 1 }))
            | (Err(LifecycleError::AgentLimit { limit: 1 }), Ok(_))
    ));
    assert_eq!(store.list_souls().await.unwrap().len(), 1);
    assert_eq!(format!("{keychain:?}"), "MemoryKeychain(1 secrets)");
    store.close().await;
    tokio::fs::remove_dir_all(dir).await.unwrap();
}

#[tokio::test]
async fn confirmed_delete_cascades_to_birth_episode_sources_and_relationships() {
    use aworld_core::memory::RelationshipRecord;

    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let agent = store
        .birth_agent(None, soul(1), &keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    let id = agent.identity.agent_id;
    let memories = store.memories();
    let episodes = memories
        .list_memories(id, Some(MemoryKind::Episode))
        .await
        .unwrap();
    assert_eq!(episodes.len(), 1);
    assert_eq!(episodes[0].created_at, agent.identity.born_at);
    // The registry keeps microseconds; birth must not create a finer `born_at`.
    assert_eq!(agent.identity.born_at.nanosecond() % 1_000, 0);
    let reflection = Memory {
        id: MemoryId::new(),
        kind: MemoryKind::Reflection,
        source_ids: vec![episodes[0].id],
        ..episodes[0].clone()
    };
    memories.insert_memory(&reflection).await.unwrap();
    memories
        .upsert_relationship(&RelationshipRecord {
            agent_id: id,
            peer_public_key: agent.identity.public_key,
            summary: "First encounter".to_owned(),
            sentiment: 0.0,
            last_seen: agent.identity.born_at,
        })
        .await
        .unwrap();
    use aworld_mind::TokenUsage;
    use aworld_realm::Action;

    use crate::trace::{DEFAULT_MAX_PROMPT_HISTORY, StepResult, StepTrace, sha256_hex};

    store
        .traces()
        .insert_trace(
            &StepTrace {
                agent_id: id,
                step_id: 1,
                tick: 1,
                perception: "{}".to_owned(),
                recalled_ids: vec![episodes[0].id],
                prompt_hash: sha256_hex("prompt"),
                prompt: Some("prompt".to_owned()),
                raw_output: Some("{}".to_owned()),
                action: Action::Wait,
                result: StepResult::Accepted { detail: None },
                tokens: TokenUsage::default(),
                latency_ms: 1,
                provider: "ollama".to_owned(),
                created_at: agent.identity.born_at,
            },
            DEFAULT_MAX_PROMPT_HISTORY,
        )
        .await
        .unwrap();

    let counts = "SELECT (SELECT COUNT(*) FROM memories), (SELECT COUNT(*) FROM memory_sources), (SELECT COUNT(*) FROM relationships), (SELECT COUNT(*) FROM step_traces)";
    let before: (i64, i64, i64, i64) = sqlx::query_as(counts).fetch_one(&store.pool).await.unwrap();
    assert_eq!(before, (2, 1, 1, 1));
    store
        .transition_agent(
            id,
            AgentState::Deleted,
            TransitionReason::UserDelete,
            &keychain,
        )
        .await
        .unwrap();
    let after: (i64, i64, i64, i64) = sqlx::query_as(counts).fetch_one(&store.pool).await.unwrap();
    assert_eq!(after, (0, 0, 0, 0));
}

#[tokio::test]
async fn provider_pause_is_a_checked_transition() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let soul = store
        .birth_agent(None, soul(1), &keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    let id = soul.identity.agent_id;
    let at = OffsetDateTime::now_utc();

    // Born, not Awake: refused and nothing recorded.
    let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    assert!(matches!(
        record_provider_pause_on(&mut tx, id, at, "provider_failure: timeout").await,
        Err(LifecycleError::IllegalTransition {
            from: AgentState::Born,
            to: AgentState::Paused
        })
    ));
    tx.rollback().await.unwrap();

    store
        .transition_agent(
            id,
            AgentState::Awake,
            TransitionReason::FirstWake,
            &keychain,
        )
        .await
        .unwrap();
    let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    assert!(
        record_provider_pause_on(&mut tx, id, at, "  ")
            .await
            .is_err()
    );
    record_provider_pause_on(&mut tx, id, at, "provider_failure: timeout")
        .await
        .unwrap();
    // Already paused: a second provider pause is refused.
    assert!(matches!(
        record_provider_pause_on(&mut tx, id, at, "provider_failure: timeout").await,
        Err(LifecycleError::IllegalTransition {
            from: AgentState::Paused,
            ..
        })
    ));
    tx.commit().await.unwrap();
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Paused)
    );
}

#[tokio::test]
async fn agent_state_event_returns_latest_linked_event() {
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    assert_eq!(store.agent_state_event(AgentId::new()).await.unwrap(), None);
    let born = store
        .birth_agent(None, soul(9), &keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    let id = born.identity.agent_id;
    let (_, _, born_at) = store.agent_state_event(id).await.unwrap().unwrap();
    store
        .transition_agent(
            id,
            AgentState::Awake,
            TransitionReason::FirstWake,
            &keychain,
        )
        .await
        .unwrap();
    let (state, reason, at) = store.agent_state_event(id).await.unwrap().unwrap();
    assert_eq!(state, AgentState::Awake);
    assert_eq!(reason, "first_wake");
    assert!(at >= born_at);
}
