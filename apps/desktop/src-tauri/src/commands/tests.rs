use aworld_runtime::identity::MemoryKeychain;

use super::*;

async fn state() -> AppState {
    AppState {
        store: Store::open_in_memory().await.unwrap(),
        keychain: Arc::new(MemoryKeychain::default()),
        config: RwLock::new(RuntimeConfig::default()),
        data_dir: std::env::temp_dir().join(format!("aworld-desktop-cmd-{}", Uuid::now_v7())),
        providers: RwLock::new(vec![ProviderProfile {
            id: "minimax".into(),
            label: "MiniMax".into(),
            kind: "openai_compatible".into(),
            base_url: "https://api.minimax.io/v1".into(),
            embedding_provider: None,
        }]),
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
        fallback: None,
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
        providers: RwLock::new(vec![ProviderProfile {
            id: "minimax".into(),
            label: "MiniMax".into(),
            kind: "openai_compatible".into(),
            base_url: "https://api.minimax.io/v1".into(),
            embedding_provider: None,
        }]),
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

#[tokio::test]
async fn provider_keys_go_to_the_keychain_only() {
    let state = state().await;
    let saved = save_provider(
        &state,
        ProviderInput {
            id: None,
            label: "OpenRouter".into(),
            kind: "openai_compatible".into(),
            base_url: "https://openrouter.ai/api/v1".into(),
            embedding_provider: None,
        },
        Some("  sk-test-secret  ".into()),
    )
    .await
    .unwrap();
    assert!(saved.has_key);
    assert!(!saved.local);
    // The key is stored trimmed in the keychain and appears in no response or file.
    let stored = state
        .keychain
        .get(&providers::key_account("openrouter"))
        .unwrap()
        .unwrap();
    assert_eq!(stored, b"sk-test-secret");
    let listed = serde_json::to_string(&list_providers(&state).await.unwrap()).unwrap();
    assert!(!listed.contains("sk-test-secret"));
    let file = std::fs::read_to_string(state.data_dir.join(providers::PROVIDERS_FILE)).unwrap();
    assert!(!file.contains("sk-test-secret"));

    // Editing without a key keeps the stored one.
    let edited = save_provider(
        &state,
        ProviderInput {
            id: Some("openrouter".into()),
            label: "OpenRouter EU".into(),
            kind: "openai_compatible".into(),
            base_url: "https://openrouter.ai/api/v1".into(),
            embedding_provider: None,
        },
        None,
    )
    .await
    .unwrap();
    assert!(edited.has_key);
    assert_eq!(edited.profile.label, "OpenRouter EU");

    delete_provider(&state, "openrouter").await.unwrap();
    assert!(
        state
            .keychain
            .get(&providers::key_account("openrouter"))
            .unwrap()
            .is_none()
    );
    let _ = std::fs::remove_dir_all(&state.data_dir);
}

#[tokio::test]
async fn providers_in_use_cannot_be_deleted() {
    let state = state().await;
    create_agent(&state, draft("Ada")).await.unwrap();
    assert_eq!(
        delete_provider(&state, "minimax").await.unwrap_err().code,
        "conflict"
    );
}

#[tokio::test]
async fn unknown_provider_and_missing_embedding_model_are_refused() {
    let state = state().await;
    let mut unknown = draft("Ada");
    unknown.mind.provider = "nowhere".into();
    assert_eq!(
        create_agent(&state, unknown)
            .await
            .unwrap_err()
            .field
            .as_deref(),
        Some("mind.provider")
    );
    let mut no_embed = draft("Ada");
    no_embed.mind.embedding_model = " ".into();
    assert_eq!(
        create_agent(&state, no_embed)
            .await
            .unwrap_err()
            .field
            .as_deref(),
        Some("mind.embedding_model")
    );
}

#[tokio::test]
async fn fallback_needs_explicit_consent_and_records_it() {
    let state = state().await;
    state.providers.write().await.push(ProviderProfile {
        id: "ollama".into(),
        label: "Ollama".into(),
        kind: "openai_compatible".into(),
        base_url: "http://localhost:11434/v1".into(),
        embedding_provider: None,
    });
    let mut no_consent = draft("Ada");
    no_consent.fallback = Some(FallbackDraft {
        provider: "ollama".into(),
        chat_model: "llama3.2:1b".into(),
        consent: false,
    });
    assert_eq!(
        create_agent(&state, no_consent)
            .await
            .unwrap_err()
            .field
            .as_deref(),
        Some("fallback.consent")
    );
    let mut same = draft("Ada");
    same.fallback = Some(FallbackDraft {
        provider: "minimax".into(),
        chat_model: "x".into(),
        consent: true,
    });
    assert_eq!(
        create_agent(&state, same)
            .await
            .unwrap_err()
            .field
            .as_deref(),
        Some("fallback.provider")
    );

    let mut ok = draft("Ada");
    ok.fallback = Some(FallbackDraft {
        provider: "ollama".into(),
        chat_model: "llama3.2:1b".into(),
        consent: true,
    });
    let ada = create_agent(&state, ok).await.unwrap();
    let soul = state
        .store
        .get_soul(ada.id.parse().unwrap())
        .await
        .unwrap()
        .unwrap();
    let fallback = soul.meta.mind.fallback.unwrap();
    assert_eq!(fallback.provider, "ollama");
    // `create_agent` only succeeds if the runtime accepted the consent for this destination.
    assert_eq!(fallback.chat_model, "llama3.2:1b");
}
