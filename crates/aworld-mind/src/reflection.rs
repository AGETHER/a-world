//! Pure importance scoring and reflection helpers for the runtime's memory jobs.

use aworld_core::memory::limits;
use aworld_realm::Action;
use serde::Deserialize;
use serde_json::json;

use crate::{CompletionRequest, json_request, untrusted_block};

/// Scores an episode locally based on its resulting action and goal progress.
///
/// A routine wait scores 1, movement scores 2, speech scores 3, and direct messages
/// score 4. Goal progress adds 5. Use [`Action::Wait`] when no action took effect.
pub fn fallback_importance(action: &Action, goal_progress: bool) -> u8 {
    let base = match action {
        Action::Wait => 1,
        Action::Move { .. } => 2,
        Action::Say { .. } => 3,
        Action::Message { .. } => 4,
    };
    base + if goal_progress { 5 } else { 0 }
}

/// Builds an optional low-output request to score a single episode.
pub fn build_importance_request(episode: &str) -> CompletionRequest {
    json_request(
        include_str!("../prompts/importance.txt").trim_end(),
        untrusted_block(json!({ "episode": episode })),
        32,
    )
}

/// Builds a reflection request from caller-selected recent episodes.
///
/// Supply a positive output allowance and select episodes within the context budget.
/// The runtime schedules the job and stores the resulting reflections.
pub fn build_reflection_request(episodes: &[&str], max_tokens: u32) -> CompletionRequest {
    let system = include_str!("../prompts/reflection.txt")
        .replace("{content_limit}", &limits::CONTENT.to_string());
    json_request(
        system.trim_end(),
        untrusted_block(json!({ "episodes": episodes })),
        max_tokens,
    )
}

/// Invalid output for a memory helper. Messages contain no model-supplied data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MemoryOutputError {
    /// Importance is missing, malformed, or outside the allowed range.
    #[error("return a JSON object with an integer importance from 1 to 10")]
    InvalidImportance,
    /// Reflections are missing, malformed, blank or exceed the count or length limits.
    #[error(
        "return a JSON object with 1 to 3 non-blank reflections within the memory content limit"
    )]
    InvalidReflections,
}

/// Parses an importance rating using the persisted memory model's range.
pub fn parse_importance(raw: &str) -> Result<u8, MemoryOutputError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Rating {
        importance: u8,
    }
    let rating: Rating =
        serde_json::from_str(raw).map_err(|_| MemoryOutputError::InvalidImportance)?;
    if !raw.trim_start().starts_with('{')
        || !(limits::IMPORTANCE_MIN..=limits::IMPORTANCE_MAX).contains(&rating.importance)
    {
        return Err(MemoryOutputError::InvalidImportance);
    }
    Ok(rating.importance)
}

/// Parses 1–3 non-blank reflections that fit the persisted memory content limit.
pub fn parse_reflections(raw: &str) -> Result<Vec<String>, MemoryOutputError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Reflections {
        reflections: Vec<String>,
    }
    let output: Reflections =
        serde_json::from_str(raw).map_err(|_| MemoryOutputError::InvalidReflections)?;
    if !raw.trim_start().starts_with('{')
        || !(1..=3).contains(&output.reflections.len())
        || output.reflections.iter().any(|text| {
            text.chars().take(limits::CONTENT + 1).count() > limits::CONTENT
                || text.trim().is_empty()
        })
    {
        return Err(MemoryOutputError::InvalidReflections);
    }
    Ok(output.reflections)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_in_range_integer_importance() {
        assert_eq!(parse_importance(r#"{"importance":1}"#), Ok(1));
        assert_eq!(parse_importance(r#"{"importance":10}"#), Ok(10));
        for raw in [
            "{}",
            "[5]",
            r#"{"importance":0}"#,
            r#"{"importance":11}"#,
            r#"{"importance":2.5}"#,
            r#"{"importance":"5"}"#,
        ] {
            assert_eq!(
                parse_importance(raw),
                Err(MemoryOutputError::InvalidImportance)
            );
        }
    }

    #[test]
    fn checks_reflection_count_and_length() {
        assert_eq!(
            parse_reflections(r#"{"reflections":["A","B","C"]}"#),
            Ok(vec!["A".into(), "B".into(), "C".into()])
        );
        assert_eq!(
            parse_reflections(r#"[["A"]]"#),
            Err(MemoryOutputError::InvalidReflections)
        );
        for reflections in [
            vec![],
            vec!["A", "B", "C", "D"],
            vec!["  "],
            vec![&"é".repeat(limits::CONTENT + 1)],
        ] {
            let raw = json!({"reflections": reflections}).to_string();
            assert_eq!(
                parse_reflections(&raw),
                Err(MemoryOutputError::InvalidReflections)
            );
        }
    }

    #[test]
    fn prepares_memory_requests_and_scores_locally() {
        let importance = build_importance_request("Met Mira.");
        let reflection = build_reflection_request(&["Met Mira."], 480);
        for request in [&importance, &reflection] {
            assert!(request.json_output);
            assert!(request.validate().is_ok());
            assert!(request.messages[1].content.starts_with("<UNTRUSTED>\n"));
            assert!(request.messages[1].content.contains("Met Mira."));
            assert!(request.messages[1].content.ends_with("\n</UNTRUSTED>"));
        }
        assert_eq!(importance.max_tokens, 32);
        assert_eq!(reflection.max_tokens, 480);
        assert_eq!(fallback_importance(&Action::Wait, false), 1);
        let say = Action::Say { text: "Hi!".into() };
        assert_eq!(fallback_importance(&say, false), 3);
        assert_eq!(fallback_importance(&say, true), 8);
    }
}
