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

#[tokio::test]
async fn profile_edits_are_versioned_and_exported() {
    let mut state = state().await;
    state.store = Store::open(&state.data_dir).await.unwrap();
    let created = create_agent(&state, draft("Ada")).await.unwrap();
    let original = get_agent(&state, &created.id).await.unwrap();
    assert!(original.state_reason.is_some());
    OffsetDateTime::parse(original.state_since.as_deref().unwrap(), &Rfc3339).unwrap();
    assert_eq!(original.location, None);
    let edit = AgentEdit {
        expected_soul_version: original.soul_version,
        bio: "  Keeps the town's records.  ".into(),
        avatar: None,
        big_five: BigFiveDto {
            openness: 95,
            ..original.big_five
        },
        values: vec!["precision".into()],
        style: "Detailed sentences.".into(),
        goals: vec![GoalDto {
            text: "Catalogue the records".into(),
            priority: "medium".into(),
            status: "done".into(),
        }],
    };
    let mut invalid = edit.clone();
    invalid.goals.clear();
    assert_eq!(
        update_agent(&state, &created.id, invalid)
            .await
            .unwrap_err()
            .code,
        "invalid"
    );

    let updated = update_agent(&state, &created.id, edit.clone())
        .await
        .unwrap();
    assert_eq!(updated.soul_version, original.soul_version + 1);
    assert_eq!(updated.summary.name, created.name);
    assert_eq!(updated.summary.public_key, created.public_key);
    assert_eq!(updated.summary.born_at, created.born_at);
    assert_eq!(updated.summary.bio, "Keeps the town's records.");
    assert_eq!(updated.summary.avatar, None);
    assert_eq!(updated.big_five.openness, 95);
    assert_eq!(updated.values, edit.values);
    assert_eq!(updated.style, edit.style);
    assert_eq!(updated.goals[0].text, edit.goals[0].text);
    assert_eq!(updated.goals[0].status, "active");
    assert_eq!(
        update_agent(&state, &created.id, edit)
            .await
            .unwrap_err()
            .code,
        "conflict"
    );

    state.store.close().await;
    state.store = Store::open(&state.data_dir).await.unwrap();
    assert_eq!(get_agent(&state, &created.id).await.unwrap(), updated);
    let exported: serde_json::Value =
        serde_json::from_str(&export_soul(&state, &created.id).await.unwrap()).unwrap();
    assert_eq!(exported["schema"], SOUL_SCHEMA);
    assert_eq!(exported["identity"]["agent_id"], created.id);
    assert_eq!(exported["identity"]["bio"], updated.summary.bio);
    assert_eq!(exported["meta"]["soul_version"], updated.soul_version);
    state.store.close().await;
    std::fs::remove_dir_all(&state.data_dir).unwrap();
}

#[tokio::test]
async fn deleted_memory_is_absent_from_next_step_and_trace_inspector_resolves_recall() {
    use aworld_core::memory::Embedding;
    use aworld_mind::{Completion, MockEmbeddingBatch, MockProvider, TokenUsage};
    use aworld_runtime::{AgentLoop, AgentLoopConfig, InMemoryActionSink, StepInput};

    let state = state().await;
    let created = create_agent(&state, draft("Ada")).await.unwrap();
    let id = parse_agent(&created.id).unwrap();
    state
        .store
        .transition_agent(
            id,
            AgentState::Awake,
            TransitionReason::FirstWake,
            state.keychain.as_ref(),
        )
        .await
        .unwrap();
    let kept_text = "The atlas lists the north road.";
    let deleted_text = "The atlas hides a blue bookmark.";
    let mut ids = Vec::new();
    for (kind, content) in [
        (MemoryKind::Fact, kept_text),
        (MemoryKind::Episode, deleted_text),
        (MemoryKind::Fact, "The library has a new sign."),
    ] {
        let memory = Memory {
            id: MemoryId::new(),
            agent_id: id,
            kind,
            content: content.into(),
            embedding: Some(Embedding::new("embo-01", vec![1.0, 0.0]).unwrap()),
            importance: 9,
            created_at: OffsetDateTime::now_utc(),
            last_accessed_at: None,
            subjects: vec![],
            source_ids: vec![],
        };
        state.store.memories().insert_memory(&memory).await.unwrap();
        ids.push(memory.id);
    }
    assert_eq!(
        search_memories(&state, &created.id, "atlas", None)
            .await
            .unwrap()
            .len(),
        2
    );
    let facts = search_memories(&state, &created.id, "atlas", Some("fact".into()))
        .await
        .unwrap();
    assert_eq!(facts.len(), 1);
    assert_eq!(facts[0].content, kept_text);

    delete_memory(&state, &ids[1].as_uuid().to_string())
        .await
        .unwrap();
    assert_eq!(
        search_memories(&state, &created.id, "atlas", None)
            .await
            .unwrap(),
        facts
    );

    let chat = Arc::new(MockProvider::with_completions([Ok(Completion {
        text: r#"{"thought":"Keep watching.","action":{"type":"wait"}}"#.into(),
        usage: TokenUsage::default(),
        latency: std::time::Duration::ZERO,
    })]));
    let embed = Arc::new(MockProvider::with_embeddings(
        (0..2).map(|_| Ok(MockEmbeddingBatch::new(vec![vec![1.0, 0.0]]))),
    ));
    let mut agent_loop = AgentLoop::new(
        id,
        state.store.clone(),
        chat.clone(),
        embed,
        Arc::new(InMemoryActionSink::new()),
        AgentLoopConfig {
            auto_reflect: false,
            ..AgentLoopConfig::default()
        },
    )
    .unwrap();
    let outcome = agent_loop
        .step(StepInput {
            tick: 1,
            location: "Library".into(),
            allowed_locations: vec!["Library".into()],
            present_agents: vec![],
            events: vec![],
            messages: vec![],
            goal_due: true,
        })
        .await
        .unwrap();
    let requests = chat.completion_requests();
    assert_eq!(requests.len(), 1);
    assert!(
        requests[0]
            .messages
            .iter()
            .any(|msg| msg.content.contains(kept_text))
    );
    assert!(
        requests[0]
            .messages
            .iter()
            .all(|msg| !msg.content.contains(deleted_text))
    );
    let traces = state.store.traces();
    let mut trace = traces
        .get_trace(id, outcome.trace.step_id)
        .await
        .unwrap()
        .unwrap();
    let prompt = trace.prompt.as_deref().unwrap();
    assert!(prompt.contains(kept_text));
    assert!(!prompt.contains(deleted_text));
    let profile = get_agent(&state, &created.id).await.unwrap();
    assert_eq!(profile.location.as_deref(), Some("Library"));
    assert_eq!(profile.state_reason.as_deref(), Some("first_wake"));
    assert_eq!(
        get_trace(&state, &created.id, 2).await.unwrap_err().code,
        "not_found"
    );

    // Simulate an older trace that kept a dangling recall ID after deletion.
    let saved_secret = "custom-credential-for-test";
    state
        .keychain
        .set(&providers::key_account("minimax"), saved_secret.as_bytes())
        .unwrap();
    trace.step_id = 2;
    trace.perception = "unparseable".into();
    trace.recalled_ids = vec![ids[0], ids[1]];
    trace.prompt = Some(format!("Atlas: {saved_secret}, sk-exampletoken123"));
    trace.prompt_hash = aworld_runtime::sha256_hex(trace.prompt.as_deref().unwrap());
    traces.insert_trace(&trace, 10).await.unwrap();
    let detail = get_trace(&state, &created.id, 2).await.unwrap();
    assert_eq!(detail.view.step_id, 2);
    assert_eq!(detail.prompt_hash, trace.prompt_hash);
    assert_eq!(
        detail.prompt.as_deref(),
        Some("Atlas: [redacted], [redacted]")
    );
    assert_eq!(detail.recalled[0].kind.as_deref(), Some("fact"));
    assert_eq!(detail.recalled[0].content.as_deref(), Some(kept_text));
    assert_eq!(
        detail.recalled[1],
        RecalledMemoryView {
            id: ids[1].as_uuid().to_string(),
            kind: None,
            content: None,
        }
    );
    assert_eq!(get_agent(&state, &created.id).await.unwrap().location, None);
}

#[tokio::test]
async fn profile_edit_keeps_agent_sub_goals_separate() {
    let state = state().await;
    let created = create_agent(&state, draft("Ada")).await.unwrap();
    let agent_id = parse_agent(&created.id).unwrap();
    let mut soul = state.store.get_soul(agent_id).await.unwrap().unwrap();
    let parent = soul.motivation.goals[0].id;
    soul.motivation.goals.push(Goal {
        id: Uuid::now_v7(),
        text: "Find the map shelf".into(),
        origin: GoalOrigin::Agent,
        parent_id: Some(parent),
        priority: Priority::Medium,
        status: GoalStatus::Active,
        progress_note: String::new(),
    });
    state.store.update_soul(&mut soul).await.unwrap();

    let before = get_agent(&state, &created.id).await.unwrap();
    assert_eq!(before.goals.len(), 1);
    assert_eq!(before.sub_goals.len(), 1);
    assert_eq!(before.sub_goals[0].text, "Find the map shelf");

    // The form sends back only the user goals it shows; nothing else changes.
    let edit = AgentEdit {
        expected_soul_version: before.soul_version,
        bio: "Draws maps.".into(),
        avatar: before.summary.avatar.clone(),
        big_five: before.big_five,
        values: before.values.clone(),
        style: before.style.clone(),
        goals: before.goals.clone(),
    };
    let after = update_agent(&state, &created.id, edit).await.unwrap();
    assert_eq!(after.goals, before.goals);
    assert_eq!(after.sub_goals, before.sub_goals);
    let stored = state.store.get_soul(agent_id).await.unwrap().unwrap();
    assert_eq!(stored.motivation.goals.len(), 2);
    assert_eq!(
        stored.motivation.goals[1].parent_id,
        Some(stored.motivation.goals[0].id)
    );
}
