use aworld_runtime::identity::MemoryKeychain;

use super::*;

async fn state() -> AppState {
    AppState {
        store: Store::open_in_memory().await.unwrap(),
        keychain: Arc::new(MemoryKeychain::default()),
        config: RwLock::new(RuntimeConfig::default()),
        data_dir: std::env::temp_dir().join(format!("aworld-desktop-cmd-{}", Uuid::now_v7())),
    }
}

fn draft(name: &str) -> AgentDraft {
    AgentDraft {
        name: name.into(),
        bio: "Keeps the town's maps.".into(),
        avatar: Some("🗺️".into()),
        big_five: BigFiveDto {
            openness: 80,
            conscientiousness: 60,
            extraversion: 40,
            agreeableness: 70,
            neuroticism: 30,
        },
        values: vec!["curiosity".into(), " ".into()],
        style: "Short, warm sentences.".into(),
        goals: vec![GoalDto {
            text: "Map the Library".into(),
            priority: "high".into(),
            status: String::new(),
        }],
        mind: MindDto {
            provider: "minimax".into(),
            chat_model: "MiniMax-M3.1-Flash".into(),
            embedding_model: "embo-01".into(),
        },
    }
}

#[tokio::test]
async fn create_then_list_and_get() {
    let state = state().await;
    let created = create_agent(&state, draft("Ada")).await.unwrap();
    assert_eq!(created.name, "Ada");
    assert_eq!(created.state, "born");
    assert!(!created.public_key.is_empty(), "birth creates the keypair");

    let listed = list_agents(&state).await.unwrap();
    assert_eq!(listed, std::slice::from_ref(&created));
    let detail = get_agent(&state, &created.id).await.unwrap();
    assert_eq!(detail.values, ["curiosity"], "blank values are dropped");
    assert_eq!(detail.goals[0].priority, "high");
    assert_eq!(detail.goals[0].status, "active");
    assert_eq!(detail.mind.chat_model, "MiniMax-M3.1-Flash");
    assert_eq!(detail.soul_version, 1);
}

#[tokio::test]
async fn invalid_drafts_name_the_field() {
    let state = state().await;
    let mut blank = draft("  ");
    blank.name = "  ".into();
    let err = create_agent(&state, blank).await.unwrap_err();
    assert_eq!(err.code, "invalid");
    assert_eq!(err.field.as_deref(), Some("identity.name"));

    let mut too_many = draft("Bob");
    too_many.goals = (0..4)
        .map(|i| GoalDto {
            text: format!("goal {i}"),
            priority: "low".into(),
            status: String::new(),
        })
        .collect();
    assert_eq!(
        create_agent(&state, too_many).await.unwrap_err().code,
        "invalid"
    );

    let mut bad_priority = draft("Cy");
    bad_priority.goals[0].priority = "urgent".into();
    let err = create_agent(&state, bad_priority).await.unwrap_err();
    assert_eq!(err.field.as_deref(), Some("goals[0].priority"));
    assert!(
        list_agents(&state).await.unwrap().is_empty(),
        "nothing was created"
    );
}

#[tokio::test]
async fn names_are_unique_per_device() {
    let state = state().await;
    create_agent(&state, draft("Ada")).await.unwrap();
    let err = create_agent(&state, draft("ada")).await.unwrap_err();
    assert_eq!(err.field.as_deref(), Some("name"));
}

#[tokio::test]
async fn delete_removes_the_agent() {
    let state = state().await;
    let ada = create_agent(&state, draft("Ada")).await.unwrap();
    delete_agent(&state, &ada.id).await.unwrap();
    assert!(list_agents(&state).await.unwrap().is_empty());
    assert_eq!(
        get_agent(&state, &ada.id).await.unwrap_err().code,
        "not_found"
    );
    assert_eq!(get_agent(&state, "nope").await.unwrap_err().code, "invalid");
}

#[tokio::test]
async fn memories_traces_and_usage_for_a_new_agent() {
    let state = state().await;
    let ada = create_agent(&state, draft("Ada")).await.unwrap();
    let memories = list_memories(&state, &ada.id, None).await.unwrap();
    assert_eq!(memories.len(), 1, "birth memory");
    assert_eq!(memories[0].kind, "episode");
    assert!(
        list_memories(&state, &ada.id, Some("reflection".into()))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        list_memories(&state, &ada.id, Some("dream".into()))
            .await
            .is_err()
    );
    delete_memory(&state, &memories[0].id).await.unwrap();
    assert!(
        list_memories(&state, &ada.id, None)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        delete_memory(&state, &memories[0].id)
            .await
            .unwrap_err()
            .code,
        "not_found"
    );

    assert!(list_traces(&state, &ada.id, 20).await.unwrap().is_empty());
    let usage = usage_summary(&state, &ada.id).await.unwrap();
    assert_eq!(usage.calls_this_hour, 0);
    assert_eq!(usage.calls_remaining_this_hour, 120);
}

#[tokio::test]
async fn settings_are_validated_saved_and_applied() {
    let state = state().await;
    let mut settings = get_settings(&state).await;
    settings.sandbox = true;
    assert!(
        update_settings(&state, settings.clone())
            .await
            .unwrap()
            .sandbox
    );
    assert!(state.config.read().await.sandbox);
    settings.realm_url = "ftp://nope".into();
    assert_eq!(
        update_settings(&state, settings)
            .await
            .unwrap_err()
            .field
            .as_deref(),
        Some("realm_url")
    );
    let _ = std::fs::remove_dir_all(&state.data_dir);
}

#[tokio::test]
async fn closing_the_app_leaves_agents_asleep_with_data_persisted() {
    let dir = std::env::temp_dir().join(format!("aworld-desktop-close-{}", Uuid::now_v7()));
    let keychain: Arc<dyn SecretStore> = Arc::new(MemoryKeychain::default());
    let state = AppState {
        store: Store::open(&dir).await.unwrap(),
        keychain: keychain.clone(),
        config: RwLock::new(RuntimeConfig::default()),
        data_dir: dir.clone(),
    };
    let ada = create_agent(&state, draft("Ada")).await.unwrap();
    let id: AgentId = ada.id.parse().unwrap();
    state
        .store
        .transition_agent(
            id,
            AgentState::Awake,
            TransitionReason::FirstWake,
            keychain.as_ref(),
        )
        .await
        .unwrap();
    sleep_all(&state).await;

    // Reopen as the next app start would.
    let store = Store::open(&dir).await.unwrap();
    assert_eq!(
        store.agent_state(id).await.unwrap(),
        Some(AgentState::Asleep)
    );
    assert_eq!(
        store.get_soul(id).await.unwrap().unwrap().identity.name,
        "Ada"
    );
    store.close().await;
    let _ = std::fs::remove_dir_all(dir);
}
