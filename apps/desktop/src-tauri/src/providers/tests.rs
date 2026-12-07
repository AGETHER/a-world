use super::*;

fn input(label: &str, kind: &str, base_url: &str) -> ProviderInput {
    ProviderInput {
        id: None,
        label: label.into(),
        kind: kind.into(),
        base_url: base_url.into(),
        embedding_provider: None,
    }
}

#[test]
fn presets_are_valid_profiles() {
    let mut saved: Vec<ProviderProfile> = Vec::new();
    for preset in presets() {
        let mut i = input(&preset.label, &preset.kind, &preset.base_url);
        if preset.kind == "anthropic" {
            // Anthropic has no embeddings; it needs a partner.
            i.embedding_provider = Some("ollama".into());
        }
        let profile = validate(&i, &saved).unwrap_or_else(|e| panic!("{}: {e:?}", preset.label));
        assert_eq!(
            is_local(&profile.base_url),
            preset.local,
            "{}",
            preset.label
        );
        saved.push(profile);
    }
}

#[test]
fn ids_come_from_labels_and_are_unique() {
    let a = validate(
        &input(
            "My Ollama  box!",
            "openai_compatible",
            "http://localhost:11434/v1/",
        ),
        &[],
    )
    .unwrap();
    assert_eq!(a.id, "my-ollama-box");
    assert_eq!(
        a.base_url, "http://localhost:11434/v1",
        "trailing slash trimmed"
    );
    let err = validate(
        &input(
            "my ollama box",
            "openai_compatible",
            "http://localhost:1/v1",
        ),
        &[a],
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("label"));
}

#[test]
fn bad_inputs_name_the_field() {
    let err = validate(
        &input("", "openai_compatible", "http://localhost:1/v1"),
        &[],
    )
    .unwrap_err();
    assert_eq!(err.field.as_deref(), Some("label"));
    let err = validate(&input("X", "gemini", "http://localhost:1/v1"), &[]).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("kind"));
    let err = validate(&input("X", "openai_compatible", "ftp://example.org"), &[]).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("base_url"));
    let err = validate(
        &input("Claude", "anthropic", "https://api.anthropic.com"),
        &[],
    )
    .unwrap_err();
    assert_eq!(
        err.field.as_deref(),
        Some("embedding_provider"),
        "anthropic needs an embedding partner"
    );
}

#[test]
fn embedding_partner_must_exist_and_embed() {
    let ollama = validate(
        &input("Ollama", "openai_compatible", "http://localhost:11434/v1"),
        &[],
    )
    .unwrap();
    let mut claude = input("Claude", "anthropic", "https://api.anthropic.com");
    claude.embedding_provider = Some("ollama".into());
    let claude_profile = validate(&claude, std::slice::from_ref(&ollama)).unwrap();
    assert_eq!(claude_profile.embedding_provider.as_deref(), Some("ollama"));

    let mut other = input("Other", "openai_compatible", "https://api.openai.com/v1");
    other.embedding_provider = Some("claude".into());
    let err = validate(&other, &[ollama, claude_profile]).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("embedding_provider"));
}

#[test]
fn local_detection() {
    assert!(is_local("http://localhost:11434/v1"));
    assert!(is_local("http://127.0.0.1:8080/v1"));
    assert!(is_local("http://[::1]:8080/v1"));
    assert!(is_local("http://ollama.localhost/v1"));
    assert!(!is_local("https://api.minimax.io/v1"));
    assert!(!is_local("https://localhost.example.com/v1"));
}

#[tokio::test]
async fn unreachable_server_is_reported_plainly() {
    let profile = validate(
        &input("Nobody", "openai_compatible", "http://127.0.0.1:9/v1"),
        &[],
    )
    .unwrap();
    let err = test_connection(&profile, None, None).await.unwrap_err();
    assert_eq!(err.code, "unreachable");
}

/// Opt-in: lists models from MiniMax with a real key from `AWORLD_TEST_MINIMAX_KEY`.
#[tokio::test]
async fn live_minimax_lists_models_opt_in() {
    let Some(key) = std::env::var("AWORLD_TEST_MINIMAX_KEY")
        .ok()
        .filter(|k| !k.is_empty())
    else {
        eprintln!("Skipping live MiniMax test: AWORLD_TEST_MINIMAX_KEY is unset");
        return;
    };
    let profile = validate(
        &input("MiniMax", "openai_compatible", "https://api.minimax.io/v1"),
        &[],
    )
    .unwrap();
    let models = test_connection(&profile, Some(ApiKey::new(key)), None)
        .await
        .unwrap();
    assert!(
        models.iter().any(|m| m.starts_with("MiniMax-")),
        "{models:?}"
    );
    let err = test_connection(&profile, Some(ApiKey::new("not-a-key".into())), None)
        .await
        .unwrap_err();
    assert_eq!(err.code, "auth");
}
