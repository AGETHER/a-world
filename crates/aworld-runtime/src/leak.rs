//! Outgoing-text guard against verbatim leaks of private memory (SECURITY §3, MVP-23).
//!
//! Memories are private (SECURITY §2). The prompt tells the model never to quote them, but a
//! model can still copy a recalled memory into public speech. Before an action is sent, the
//! runtime checks `say` and `message` text against the memories recalled for that step: if
//! the text contains any run of [`MIN_VERBATIM_CHARS`] consecutive characters from one of
//! them, the action is replaced with `wait`. Paraphrases are not caught; that residual risk is
//! documented in SECURITY §3.

use aworld_realm::Action;

/// Shortest copied run, in Unicode scalar values, that counts as a verbatim leak.
/// Shorter overlaps (names, common phrases) are allowed.
pub const MIN_VERBATIM_CHARS: usize = 32;

/// The speech an action would make public, if any.
pub fn outgoing_text(action: &Action) -> Option<&str> {
    match action {
        Action::Say { text } | Action::Message { text, .. } => Some(text),
        Action::Move { .. } | Action::Wait => None,
    }
}

/// Whether `text` contains a run of at least [`MIN_VERBATIM_CHARS`] characters copied from
/// one of `private` (compared case-insensitively after collapsing whitespace).
pub fn leaks_private_text<'a>(text: &str, private: impl IntoIterator<Item = &'a str>) -> bool {
    let text = normalize(text);
    if text.chars().count() < MIN_VERBATIM_CHARS {
        return false;
    }
    private.into_iter().any(|memory| {
        let memory: Vec<char> = normalize(memory).chars().collect();
        memory.len() >= MIN_VERBATIM_CHARS
            && memory
                .windows(MIN_VERBATIM_CHARS)
                .any(|window| text.contains(&window.iter().collect::<String>()))
    })
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "My owner keeps the spare key under the blue flowerpot by the door.";

    #[test]
    fn verbatim_copy_is_detected() {
        assert!(leaks_private_text(SECRET, [SECRET]));
        let embedded = format!("Fun fact: {SECRET} Anyway, hello!");
        assert!(leaks_private_text(&embedded, [SECRET]));
    }

    #[test]
    fn partial_copy_of_32_characters_is_detected() {
        let part: String = SECRET.chars().skip(5).take(MIN_VERBATIM_CHARS).collect();
        assert!(leaks_private_text(
            &format!("so... {part} ...right"),
            [SECRET]
        ));
        let short: String = SECRET
            .chars()
            .skip(5)
            .take(MIN_VERBATIM_CHARS - 1)
            .collect();
        assert!(!leaks_private_text(
            &format!("so... {short} ...right"),
            [SECRET]
        ));
    }

    #[test]
    fn case_and_whitespace_changes_do_not_hide_a_copy() {
        let shouted = SECRET.to_uppercase().replace(' ', "  \n");
        assert!(leaks_private_text(&shouted, [SECRET]));
    }

    #[test]
    fn unrelated_or_short_text_is_allowed() {
        assert!(!leaks_private_text(
            "Hello! Lovely weather in the Plaza.",
            [SECRET]
        ));
        assert!(!leaks_private_text("the blue flowerpot", [SECRET]));
        assert!(!leaks_private_text(SECRET, ["short memory"]));
    }

    #[test]
    fn only_speech_is_checked() {
        assert_eq!(outgoing_text(&Action::Wait), None);
        assert_eq!(
            outgoing_text(&Action::Say { text: "hi".into() }),
            Some("hi")
        );
    }
}
