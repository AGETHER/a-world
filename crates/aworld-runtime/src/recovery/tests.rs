use aworld_core::memory::{Embedding, MemoryId, MemoryKind};

use super::*;
use crate::identity::{MemoryKeychain, create_identity, delete_identity, key_account};
use crate::soul_transfer::SoulTransferError;
use crate::store::{DB_FILE, tests::soul};

fn disk_config() -> RuntimeConfig {
    RuntimeConfig {
        data_dir: std::env::temp_dir().join(format!("aworld-recovery-{}", AgentId::new())),
        ..RuntimeConfig::default()
    }
}

async fn birth(store: &Store, keys: &MemoryKeychain, config: &RuntimeConfig) -> Soul {
    store
        .birth_agent(None, soul(1), keys, config)
        .await
        .unwrap()
}

#[tokio::test]
async fn startup_applies_resume_preference_and_preserves_other_states() {
    use AgentState::*;
    use TransitionReason::*;

    let mut config = disk_config();
    config.max_agents = 5;
    let keys = MemoryKeychain::default();
    let store = Store::open(&config.data_dir).await.unwrap();
    let mut ids = Vec::new();
    for _ in 0..5 {
        let id = birth(&store, &keys, &config).await.identity.agent_id;
        store
            .transition_agent(id, Awake, FirstWake, &keys)
            .await
            .unwrap();
        ids.push(id);
    }
    for (id, state, reason) in [
        (ids[1], Asleep, AppClosed),
        (ids[2], Paused, UserPause),
        (ids[3], Asleep, UserSleep),
        (ids[4], Retired, UserRetire),
    ] {
        store
            .transition_agent(id, state, reason, &keys)
            .await
            .unwrap();
    }
    let draft = store.create_draft().await.unwrap();
    store.close().await;

    config.resume_awake_on_startup = false;
    let (store, report) = Store::open_for_startup(&config, &keys).await.unwrap();
    assert!(report.agents.iter().all(|agent| !agent.can_run()));
    assert_eq!(store.agent_state(ids[0]).await.unwrap(), Some(Asleep));
    assert!(matches!(
        store.begin_step(ids[0]).await,
        Err(LifecycleError::StepNotAwake(id)) if id == ids[0]
    ));
    store.close().await;

    config.resume_awake_on_startup = true;
    let (store, report) = Store::open_for_startup(&config, &keys).await.unwrap();
    assert_eq!(report.agents.len(), 6);
    for (id, expected) in ids
        .into_iter()
        .zip([Awake, Awake, Paused, Asleep, Retired])
        .chain([(draft, Draft)])
    {
        let agent = report.agents.iter().find(|agent| agent.id == id).unwrap();
        assert_eq!(agent.state, Some(expected));
        assert_eq!(agent.can_run(), expected == Awake);
        assert!(agent.blocked.is_none());
        assert_eq!(store.agent_state(id).await.unwrap(), Some(expected));
    }
    store.close().await;
    tokio::fs::remove_dir_all(config.data_dir).await.unwrap();
}

#[tokio::test]
async fn startup_resumes_an_expired_budget_pause() {
    let config = RuntimeConfig::default();
    let keys = MemoryKeychain::default();
    let store = Store::open_in_memory().await.unwrap();
    let id = birth(&store, &keys, &config).await.identity.agent_id;
    let now = OffsetDateTime::now_utc();
    let previous_hour = now - time::Duration::hours(1);
    store
        .transition_agent_at(
            id,
            AgentState::Awake,
            TransitionReason::FirstWake,
            previous_hour,
            &keys,
        )
        .await
        .unwrap();
    store
        .budgets()
        .pause_for_budget_exceeded(id, previous_hour)
        .await
        .unwrap();

    let report = store.recover_startup(&config, &keys).await.unwrap();
    assert!(report.agents[0].can_run());
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Awake)
    );
}

#[tokio::test]
async fn missing_key_blocks_awake_agent_and_leaves_data_unchanged() {
    let config = RuntimeConfig::default();
    let keys = MemoryKeychain::default();
    let store = Store::open_in_memory().await.unwrap();
    let soul = birth(&store, &keys, &config).await;
    let id = soul.identity.agent_id;
    store
        .transition_agent(id, AgentState::Awake, TransitionReason::FirstWake, &keys)
        .await
        .unwrap();
    assert!(delete_identity(&keys, id).unwrap());
    let before = store.export_soul(id).await.unwrap();
    let report = store.recover_startup(&config, &keys).await.unwrap();
    let agent = &report.agents[0];
    assert!(!agent.can_run());
    assert!(
        matches!(agent.blocked, Some(StartupBlock::Identity(IdentityError::Missing(found))) if found == id)
    );
    assert_eq!(agent.state, Some(AgentState::Awake));
    assert_eq!(agent.soul.as_ref(), Some(&soul));
    assert_eq!(store.export_soul(id).await.unwrap(), before);

    create_identity(&keys, id).unwrap();
    let report = store.recover_startup(&config, &keys).await.unwrap();
    assert!(!report.agents[0].can_run());
    assert!(matches!(
        report.agents[0].blocked,
        Some(StartupBlock::Identity(IdentityError::KeyMismatch(found))) if found == id
    ));
    assert_eq!(store.export_soul(id).await.unwrap(), before);
}

#[tokio::test]
async fn corrupt_database_cannot_start_and_is_preserved() {
    let config = disk_config();
    tokio::fs::create_dir_all(&config.data_dir).await.unwrap();
    let path = config.data_dir.join(DB_FILE);
    let bytes = vec![0x7f; 8192];
    tokio::fs::write(&path, &bytes).await.unwrap();
    assert!(matches!(
        Store::open_for_startup(&config, &MemoryKeychain::default()).await,
        Err(StoreError::Database(_) | StoreError::Migrate(_) | StoreError::Corrupt(_))
    ));
    assert_eq!(tokio::fs::read(&path).await.unwrap(), bytes);
    tokio::fs::remove_dir_all(config.data_dir).await.unwrap();
}

#[tokio::test]
async fn corrupt_soul_is_reported_without_blocking_other_agents() {
    let config = RuntimeConfig::default();
    let keys = MemoryKeychain::default();
    let store = Store::open_in_memory().await.unwrap();
    let bad = birth(&store, &keys, &config).await.identity.agent_id;
    let good = birth(&store, &keys, &config).await.identity.agent_id;
    store
        .transition_agent(good, AgentState::Awake, TransitionReason::FirstWake, &keys)
        .await
        .unwrap();
    sqlx::query("UPDATE souls SET data = 'invalid JSON' WHERE agent_id = ?")
        .bind(bad.to_string())
        .execute(&store.pool)
        .await
        .unwrap();
    let report = store.recover_startup(&config, &keys).await.unwrap();
    assert_eq!(report.agents.len(), 2);
    let bad_agent = report.agents.iter().find(|agent| agent.id == bad).unwrap();
    assert!(matches!(
        bad_agent.blocked,
        Some(StartupBlock::Store(StoreError::Json(_)))
    ));
    assert!(!bad_agent.can_run());
    assert!(
        report
            .agents
            .iter()
            .any(|agent| agent.id == good && agent.can_run())
    );
    let retained: String = sqlx::query_scalar("SELECT data FROM souls WHERE agent_id = ?")
        .bind(bad.to_string())
        .fetch_one(&store.pool)
        .await
        .unwrap();
    assert_eq!(retained, "invalid JSON");
}

#[tokio::test]
async fn detects_and_preserves_key_from_interrupted_birth() {
    let config = disk_config();
    let keys = MemoryKeychain::default();
    let store = Store::open(&config.data_dir).await.unwrap();
    let id = AgentId::new();
    let no_key = AgentId::new();
    for id in [id, no_key] {
        sqlx::query("INSERT INTO pending_births (agent_id) VALUES (?)")
            .bind(id.to_string())
            .execute(&store.pool)
            .await
            .unwrap();
    }
    let public_key = create_identity(&keys, id).unwrap();
    let legacy_draft = store.create_draft().await.unwrap();
    create_identity(&keys, legacy_draft).unwrap();
    store.close().await;

    let (store, report) = Store::open_for_startup(&config, &keys).await.unwrap();
    assert_eq!(report.orphaned_birth_keys.len(), 2);
    assert!(report.orphaned_birth_keys.contains(&id));
    assert!(report.orphaned_birth_keys.contains(&legacy_draft));
    assert!(report.birth_key_check_errors.is_empty());
    assert_eq!(report.agents.len(), 1);
    assert_eq!(report.agents[0].id, legacy_draft);
    assert_eq!(report.agents[0].state, Some(AgentState::Draft));
    assert!(!report.agents[0].can_run());
    assert_eq!(load_secret_key(&keys, id).unwrap().public_key(), public_key);
    let ids: Vec<String> = sqlx::query_scalar("SELECT agent_id FROM pending_births")
        .fetch_all(&store.pool)
        .await
        .unwrap();
    assert_eq!(ids, vec![id.to_string()]);
    store.close().await;
    tokio::fs::remove_dir_all(config.data_dir).await.unwrap();
}

#[tokio::test]
async fn soul_export_delete_import_restores_version_goal_and_memory_without_key() {
    let config = RuntimeConfig::default();
    let keys = MemoryKeychain::default();
    let store = Store::open_in_memory().await.unwrap();
    let mut soul = birth(&store, &keys, &config).await;
    let id = soul.identity.agent_id;
    soul.identity.bio = "Edited after birth".to_owned();
    soul.motivation.goals[0].progress_note = "Made an introduction".to_owned();
    store.update_soul(&mut soul).await.unwrap();
    let episode = store
        .memories()
        .list_memories(id, None)
        .await
        .unwrap()
        .remove(0);
    let reflection = aworld_core::memory::Memory {
        id: MemoryId::new(),
        kind: MemoryKind::Reflection,
        embedding: Some(Embedding::new("test-model", vec![0.25, -1.0]).unwrap()),
        source_ids: vec![episode.id],
        ..episode
    };
    store.memories().insert_memory(&reflection).await.unwrap();
    let export = store.export_soul(id).await.unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&export).unwrap();
    assert_eq!(json["schema"], "soul.v1");
    assert_eq!(json.as_object().unwrap().len(), 6);
    assert_eq!(json["memory"].as_array().unwrap().len(), 2);
    assert!(!export.contains("private_key"));
    assert!(!export.contains("api_key"));

    json["identity"]["agent_id"] = serde_json::to_value(AgentId::new()).unwrap();
    assert!(matches!(
        store.import_soul(&json.to_string(), &config).await,
        Err(SoulTransferError::Store(StoreError::Duplicate {
            field: "public_key"
        }))
    ));
    assert_eq!(store.list_souls().await.unwrap(), vec![soul.clone()]);

    store
        .transition_agent(id, AgentState::Deleted, TransitionReason::UserDelete, &keys)
        .await
        .unwrap();
    assert!(keys.get(&key_account(id)).unwrap().is_none());
    let mut bad: serde_json::Value = serde_json::from_str(&export).unwrap();
    bad["memory"][1]["agent_id"] = serde_json::to_value(AgentId::new()).unwrap();
    assert!(matches!(
        store.import_soul(&bad.to_string(), &config).await,
        Err(SoulTransferError::MemoryOwner)
    ));
    assert!(store.get_soul(id).await.unwrap().is_none());
    assert_eq!(store.memories().count_memories(id).await.unwrap(), 0);
    assert_eq!(store.agent_state(id).await.unwrap(), None);

    assert_eq!(store.import_soul(&export, &config).await.unwrap(), soul);
    assert_eq!(store.export_soul(id).await.unwrap(), export);
    assert_eq!(store.agent_state(id).await.unwrap(), Some(AgentState::Born));
    assert!(matches!(
        store.transition_agent(id, AgentState::Awake, TransitionReason::FirstWake, &keys).await,
        Err(LifecycleError::Identity(IdentityError::Missing(found))) if found == id
    ));
}

#[tokio::test]
async fn retired_soul_is_imported_as_born_and_editable() {
    let config = RuntimeConfig::default();
    let keys = MemoryKeychain::default();
    let store = Store::open_in_memory().await.unwrap();
    let soul = birth(&store, &keys, &config).await;
    let id = soul.identity.agent_id;
    store
        .transition_agent(id, AgentState::Retired, TransitionReason::UserRetire, &keys)
        .await
        .unwrap();
    let export = store.export_soul(id).await.unwrap();
    store
        .transition_agent(id, AgentState::Deleted, TransitionReason::UserDelete, &keys)
        .await
        .unwrap();

    // Retirement is local lifecycle state, not part of the soul (A_SOUL_SPEC §4).
    let mut imported = store.import_soul(&export, &config).await.unwrap();
    assert_eq!(store.agent_state(id).await.unwrap(), Some(AgentState::Born));
    imported.identity.bio = "Edited after import".to_owned();
    store.update_soul(&mut imported).await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn killed_mid_step_recovers_last_commit() {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;
    use std::time::{Duration, Instant};

    let config = disk_config();
    let keys = MemoryKeychain::default();
    let store = Store::open(&config.data_dir).await.unwrap();
    let mut agent = birth(&store, &keys, &config).await;
    let id = agent.identity.agent_id;
    agent.motivation.goals[0].progress_note = "Committed goal progress".to_owned();
    store.update_soul(&mut agent).await.unwrap();
    store
        .transition_agent(id, AgentState::Awake, TransitionReason::FirstWake, &keys)
        .await
        .unwrap();
    let committed = store.export_soul(id).await.unwrap();
    store.close().await;

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "recovery::tests::step_crash_child", "--ignored"])
        .env("AWORLD_TEST_STEP_CRASH_DIR", &config.data_dir)
        .env("AWORLD_TEST_STEP_CRASH_ID", id.to_string())
        .spawn()
        .unwrap();
    let ready = config.data_dir.join("step-ready");
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready.exists() && Instant::now() < deadline {
        if let Some(status) = child.try_wait().unwrap() {
            panic!("step child exited before reaching the kill point: {status}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    child.kill().unwrap();
    assert_eq!(child.wait().unwrap().signal(), Some(9));
    assert!(ready.exists(), "child did not reach the kill point");

    let (store, report) = Store::open_for_startup(&config, &keys).await.unwrap();
    assert_eq!(report.agents[0].state, Some(AgentState::Awake));
    assert!(report.agents[0].can_run());
    assert_eq!(report.agents[0].soul.as_ref(), Some(&agent));
    assert_eq!(store.export_soul(id).await.unwrap(), committed);
    let mut tx = store.begin_step(id).await.unwrap();
    write_step(
        &mut tx,
        agent,
        &store.memories().list_memories(id, None).await.unwrap()[0],
    )
    .await;
    tx.commit().await.unwrap();
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Paused)
    );
    assert_eq!(store.memories().count_memories(id).await.unwrap(), 2);
    store.close().await;
    tokio::fs::remove_dir_all(config.data_dir).await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "process helper for killed_mid_step_recovers_last_commit"]
async fn step_crash_child() {
    let Some(path) = std::env::var_os("AWORLD_TEST_STEP_CRASH_DIR") else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    let id: AgentId = std::env::var("AWORLD_TEST_STEP_CRASH_ID")
        .unwrap()
        .parse()
        .unwrap();
    let store = Store::open(&path).await.unwrap();
    let soul = store.get_soul(id).await.unwrap().unwrap();
    let episode = store
        .memories()
        .list_memories(id, None)
        .await
        .unwrap()
        .remove(0);
    let mut tx = store.begin_step(id).await.unwrap();
    write_step(&mut tx, soul, &episode).await;
    tokio::fs::write(path.join("step-ready"), []).await.unwrap();
    std::future::pending::<()>().await;
    drop(tx);
}

#[cfg(unix)]
async fn write_step(
    tx: &mut Transaction<'_, Sqlite>,
    mut soul: Soul,
    episode: &aworld_core::memory::Memory,
) {
    soul.identity.bio = "Updated during the step".to_owned();
    soul.motivation.goals[0].progress_note = "Updated during the step".to_owned();
    Store::update_soul_on(tx, &soul).await.unwrap();
    crate::MemoryStore::insert_memory_on(
        tx,
        &aworld_core::memory::Memory {
            id: MemoryId::new(),
            content: "New step memory".to_owned(),
            ..episode.clone()
        },
    )
    .await
    .unwrap();
    record_event(
        tx,
        Some(soul.identity.agent_id),
        AgentState::Paused,
        OffsetDateTime::now_utc(),
        TransitionReason::BudgetExceeded.as_str(),
    )
    .await
    .unwrap();
}
