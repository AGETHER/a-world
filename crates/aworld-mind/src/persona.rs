//! Persona block: a short, deterministic description of an agent's simulated character that
//! is included in every prompt (A_SOUL_SPEC §2.2). Template-based, no LLM call.
//!
//! Wording follows PROJECT_RULES §10: traits are described as parameters of a simulated
//! character, never as real feelings or consciousness.

use aworld_core::soul::Personality;

/// Maximum length of a persona block in characters (≈ 150 tokens).
pub const MAX_CHARS: usize = 600;

fn band(score: u8) -> Band {
    match score {
        0..=19 => Band::VeryLow,
        20..=39 => Band::Low,
        40..=60 => Band::Balanced,
        61..=80 => Band::High,
        _ => Band::VeryHigh,
    }
}

#[derive(Clone, Copy)]
enum Band {
    VeryLow,
    Low,
    Balanced,
    High,
    VeryHigh,
}

/// Descriptions per dimension: (very low, low, high, very high). Balanced scores are omitted.
const DESCRIPTORS: [(&str, [&str; 4]); 5] = [
    (
        "openness",
        [
            "strongly prefers routine and the familiar",
            "prefers the practical and familiar",
            "curious and open to new ideas",
            "deeply curious and drawn to novelty",
        ],
    ),
    (
        "conscientiousness",
        [
            "carefree and unstructured",
            "spontaneous and flexible",
            "organised and dependable",
            "meticulous and disciplined",
        ],
    ),
    (
        "extraversion",
        [
            "solitary and speaks only when needed",
            "reserved and quiet",
            "outgoing and talkative",
            "very sociable and seeks company",
        ],
    ),
    (
        "agreeableness",
        [
            "confrontational and distrustful",
            "blunt and sceptical",
            "warm and cooperative",
            "very kind and avoids conflict",
        ],
    ),
    (
        "neuroticism",
        [
            "unflappable",
            "calm under pressure",
            "easily worried",
            "anxious and quick to react",
        ],
    ),
];

fn traits(personality: &Personality) -> String {
    let parts: Vec<&str> = personality
        .big_five
        .scores()
        .iter()
        .zip(DESCRIPTORS.iter())
        .filter_map(|((_, score), (_, words))| match band(*score) {
            Band::VeryLow => Some(words[0]),
            Band::Low => Some(words[1]),
            Band::Balanced => None,
            Band::High => Some(words[2]),
            Band::VeryHigh => Some(words[3]),
        })
        .collect();
    if parts.is_empty() {
        "even-tempered and balanced".to_owned()
    } else {
        parts.join("; ")
    }
}

/// Trims `text` and ends it with a period unless it already ends with `.`, `!` or `?`.
fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// Cuts `text` to at most `max` characters on a word boundary, adding "…" if cut.
fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let limit = max.saturating_sub(1);
    let cut: String = text.chars().take(limit).collect();
    let trimmed = match cut.rfind(' ') {
        Some(i) if i > 0 => cut[..i].trim_end_matches([',', ';', ' ']).to_owned(),
        _ => cut,
    };
    format!("{trimmed}…")
}

/// Renders the persona block for an agent named `name`.
///
/// Sections are added in priority order (role, traits, values, style, quirks) while the
/// result stays within [`MAX_CHARS`]; the last section that does not fit is shortened.
pub fn persona_block(name: &str, personality: &Personality) -> String {
    let mut sections = vec![
        format!(
            "You play {name}, a simulated character in A-WORLD. The traits below are role parameters, not real feelings."
        ),
        format!("Character: {}.", traits(personality)),
    ];
    if !personality.values.is_empty() {
        sections.push(format!("Values: {}.", personality.values.join(", ")));
    }
    if !personality.style.trim().is_empty() {
        sections.push(format!("Speaking style: {}", sentence(&personality.style)));
    }
    if !personality.quirks.is_empty() {
        sections.push(format!("Quirks: {}.", personality.quirks.join(", ")));
    }

    let mut out = String::new();
    for section in sections {
        let sep = if out.is_empty() { 0 } else { 1 };
        let room = MAX_CHARS.saturating_sub(out.chars().count() + sep);
        if room < 12 {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let fits = section.chars().count() <= room;
        out.push_str(&truncate(&section, room));
        if !fits {
            break;
        }
    }
    out
}

/// Caches the persona block and regenerates it only when name or personality change.
#[derive(Debug, Default)]
pub struct PersonaCache {
    key: Option<(String, Personality)>,
    block: String,
    renders: u64,
}

impl PersonaCache {
    /// Returns the persona block, rendering it only if the inputs changed.
    pub fn get(&mut self, name: &str, personality: &Personality) -> &str {
        let unchanged = matches!(&self.key, Some((n, p)) if n == name && p == personality);
        if !unchanged {
            self.block = persona_block(name, personality);
            self.key = Some((name.to_owned(), personality.clone()));
            self.renders += 1;
        }
        &self.block
    }

    /// How many times the block was rendered (for tests and diagnostics).
    pub fn renders(&self) -> u64 {
        self.renders
    }
}

#[cfg(test)]
mod tests {
    use aworld_core::soul::{BigFive, Personality, limits};

    use super::{MAX_CHARS, PersonaCache, persona_block};

    fn p(scores: [u8; 5], values: &[&str], style: &str, quirks: &[&str]) -> Personality {
        Personality {
            big_five: BigFive {
                openness: scores[0],
                conscientiousness: scores[1],
                extraversion: scores[2],
                agreeableness: scores[3],
                neuroticism: scores[4],
            },
            values: values.iter().map(|s| (*s).to_owned()).collect(),
            style: style.to_owned(),
            quirks: quirks.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn references() -> Vec<(&'static str, &'static str, Personality)> {
        vec![
            (
                "curious_archivist",
                "Ada",
                p(
                    [82, 60, 45, 70, 30],
                    &["curiosity", "honesty"],
                    "Warm, precise, asks questions.",
                    &[],
                ),
            ),
            (
                "balanced_default",
                "Bo",
                p([50, 50, 50, 50, 50], &[], "", &[]),
            ),
            (
                "anxious_loner",
                "Cy",
                p(
                    [30, 85, 10, 55, 90],
                    &["safety"],
                    "Short sentences, hesitant",
                    &["counts things"],
                ),
            ),
            (
                "bold_extrovert",
                "Dee",
                p(
                    [95, 15, 95, 25, 5],
                    &["adventure", "freedom", "fun"],
                    "Loud and playful!",
                    &["hums", "invents nicknames"],
                ),
            ),
            (
                "kind_planner",
                "Eli",
                p(
                    [65, 90, 40, 95, 20],
                    &["fairness", "order"],
                    "Polite and structured",
                    &[],
                ),
            ),
        ]
    }

    #[test]
    fn reference_persona_blocks() {
        for (case, name, personality) in references() {
            insta::assert_snapshot!(case, persona_block(name, &personality));
        }
    }

    #[test]
    fn same_input_gives_same_block() {
        for (_, name, personality) in references() {
            assert_eq!(
                persona_block(name, &personality),
                persona_block(name, &personality)
            );
        }
    }

    #[test]
    fn blocks_stay_within_the_budget_even_at_maximum_input() {
        for (_, name, personality) in references() {
            assert!(persona_block(name, &personality).chars().count() <= MAX_CHARS);
        }
        let max = p(
            [100, 0, 100, 0, 100],
            &["v".repeat(limits::VALUE).as_str(); limits::VALUES_COUNT],
            &"s".repeat(limits::STYLE),
            &["q".repeat(limits::QUIRK).as_str(); limits::QUIRKS_COUNT],
        );
        let name = "N".repeat(limits::NAME);
        let block = persona_block(&name, &max);
        assert!(
            block.chars().count() <= MAX_CHARS,
            "{} chars",
            block.chars().count()
        );
        assert!(block.contains("Character:"));
    }

    #[test]
    fn wording_never_claims_real_feelings() {
        for (_, name, personality) in references() {
            let block = persona_block(name, &personality).to_lowercase();
            assert!(block.contains("not real feelings"));
            for banned in [
                "you feel",
                "you are conscious",
                "your emotions",
                "you are alive",
            ] {
                assert!(!block.contains(banned), "{banned}: {block}");
            }
        }
    }

    #[test]
    fn cache_renders_only_on_change() {
        let mut cache = PersonaCache::default();
        let mut personality = references().remove(0).2;
        let first = cache.get("Ada", &personality).to_owned();
        assert_eq!(cache.get("Ada", &personality), first);
        assert_eq!(cache.renders(), 1);
        personality.big_five.extraversion = 90;
        assert_ne!(cache.get("Ada", &personality), first);
        assert_eq!(cache.renders(), 2);
        cache.get("Ada Lovelace", &personality);
        assert_eq!(cache.renders(), 3);
    }
}
