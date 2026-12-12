//! Opt-in sandbox conversation with a real model (MVP-28, R4).
//!
//! Ignored by default and skipped unless `AWORLD_TEST_OLLAMA_URL` is set, so normal CI needs no
//! model and no API key. Same variables as the MVP-23 live run (`AWORLD_TEST_OLLAMA_CHAT_MODEL`,
//! optional `AWORLD_TEST_OLLAMA_API_KEY`). Embeddings stay constant; only the chat is real.
//!
//! ```text
//! AWORLD_TEST_OLLAMA_URL=http://127.0.0.1:11434/v1 \
//!   cargo test -p aworld-runtime live_ -- --ignored --nocapture
//! ```
//!
//! Prints the transcript (attach it to the PR) and asserts the MVP-28 criteria: at least five
//! accepted `say` turns, episodes about the other agent and a relationship memory once the
//! conversation ends.

use aworld_mind::{ApiKey, DEFAULT_LOCAL_TIMEOUT, OpenAiCompatibleProvider};

use super::*;

/// The real chat provider from the environment, or `None` to skip.
fn live_chat() -> Option<(String, Arc<dyn LlmProvider>)> {
    let env = |name: &str| {
        std::env::var(name)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    };
    let url = env("AWORLD_TEST_OLLAMA_URL")?;
    let model = env("AWORLD_TEST_OLLAMA_CHAT_MODEL").unwrap_or_else(|| "llama3.2:1b".to_owned());
    let provider = OpenAiCompatibleProvider::new(
        url,
        Some(model.clone()),
        None,
        env("AWORLD_TEST_OLLAMA_API_KEY").map(ApiKey::new),
        DEFAULT_LOCAL_TIMEOUT,
    )
    .expect("live provider config");
    Some((model, Arc::new(provider)))
}

const MAX_TICKS: u64 = 40;

fn live_loop<S: crate::ActionSink + 'static>(
    store: &Store,
    id: AgentId,
    chat: Arc<dyn LlmProvider>,
    sink: Arc<S>,
) -> AgentLoop {
    AgentLoop::new(
        id,
        store.clone(),
        chat,
        Arc::new(ConstEmbedder),
        sink,
        // Production defaults, so an idle agent with a goal acts again after 6 quiet ticks.
        AgentLoopConfig {
            auto_reflect: false,
            ..AgentLoopConfig::default()
        },
    )
    .unwrap()
}

async fn named_agent(
    store: &Store,
    keychain: &MemoryKeychain,
    n: u128,
    name: &str,
    bio: &str,
) -> (AgentId, PublicKey) {
    let mut soul = crate::store::tests::soul(n);
    soul.identity.name = name.to_owned();
    soul.identity.bio = bio.to_owned();
    soul.motivation.goals[0].text = "Have a friendly chat with the other agent here.".to_owned();
    let soul = store
        .birth_agent(None, soul, keychain, &RuntimeConfig::default())
        .await
        .unwrap();
    let id = soul.identity.agent_id;
    store
        .transition_agent(id, AgentState::Awake, TransitionReason::FirstWake, keychain)
        .await
        .unwrap();
    (id, soul.identity.public_key)
}

#[tokio::test]
#[ignore = "needs a real model: set AWORLD_TEST_OLLAMA_URL and run with --ignored"]
async fn live_two_agents_converse_in_the_sandbox() {
    let Some((model, chat)) = live_chat() else {
        eprintln!("Skipping: AWORLD_TEST_OLLAMA_URL is unset");
        return;
    };
    let store = Store::open_in_memory().await.unwrap();
    let keychain = MemoryKeychain::default();
    let (ada_id, ada) = named_agent(
        &store,
        &keychain,
        1,
        "Ada",
        "A simulated archivist who likes asking questions.",
    )
    .await;
    let (bob_id, bob) = named_agent(
        &store,
        &keychain,
        2,
        "Bob",
        "A simulated gardener who enjoys small talk.",
    )
    .await;
    let sandbox = Arc::new(SandboxRealm::new(Locations::default()));
    sandbox.join(ada_id, ada.clone(), None);
    sandbox.join(bob_id, bob.clone(), None);
    let mut runner = Runner::new(
        sandbox.clone(),
        store.clone(),
        vec![
            RunnerAgent::new(
                ada_id,
                ada.clone(),
                live_loop(&store, ada_id, chat.clone(), sandbox.clone()),
            ),
            RunnerAgent::new(
                bob_id,
                bob.clone(),
                live_loop(&store, bob_id, chat.clone(), sandbox.clone()),
            ),
        ],
    );
    runner.goal_due_on = Some(1);

    println!("model: {model}");
    let mut spoken = 0;
    let mut ended = Vec::new();
    for tick in 1..=MAX_TICKS {
        for step in runner.tick(tick).await.unwrap() {
            let who = if step.agent_id == ada_id {
                "Ada"
            } else {
                "Bob"
            };
            match &step.outcome.action {
                Action::Say { text } => {
                    if step.outcome.action_outcome == (ActionOutcome::Accepted { detail: None }) {
                        spoken += 1;
                    }
                    println!("[tick {tick}] {who} says: {text}");
                }
                Action::Message { text, .. } => println!("[tick {tick}] {who} messages: {text}"),
                Action::Move { location } => println!("[tick {tick}] {who} moves to {location}"),
                Action::Wait if step.outcome.thought.is_none() && !step.outcome.skipped => {
                    println!("[tick {tick}] {who} waits (fallback: no valid model output)")
                }
                Action::Wait if !step.outcome.skipped => println!("[tick {tick}] {who} waits"),
                Action::Wait => {}
            }
            ended.extend(step.ended.into_iter().map(|_| step.agent_id));
        }
        if spoken >= 5 && ended.len() >= 2 {
            break;
        }
    }
    println!(
        "accepted say turns: {spoken}, conversations ended: {}",
        ended.len()
    );
    assert!(spoken >= 5, "only {spoken} say turns in {MAX_TICKS} ticks");
    assert!(
        !ended.is_empty(),
        "no conversation ended within {MAX_TICKS} ticks"
    );
    for (id, peer) in [(ada_id, &bob), (bob_id, &ada)] {
        let memories = store.memories().list_memories(id, None).await.unwrap();
        assert!(
            memories
                .iter()
                .any(|m| m.kind == MemoryKind::Episode && m.content.contains(&peer.0)),
            "episodes mention the other agent"
        );
        if ended.contains(&id) {
            assert!(
                store
                    .memories()
                    .get_relationship(id, peer)
                    .await
                    .unwrap()
                    .is_some(),
                "relationship memory after the conversation ended"
            );
        }
    }
}
