//! Pure selective context builder within a token budget (PROJECT_RULES §6, MVP-11).
//!
//! Assembles the agent's step context from its deterministic persona block
//! (`aworld_mind::persona`), active goals, simulated drive levels (`PROJECT_RULES §10`),
//! present-agent relationships, ranked retrieved memories, and current perception without
//! exceeding the configured token budget.
//!
//! # Budget and dropping policy
//!
//! - Token counts are estimated using `ceil(chars / 4)` (`0` for empty text), matching the
//!   heuristic used in `aworld-mind` providers.
//! - **Mandatory sections** (`persona`, `goals`, `drives`, `perception`) are never silently
//!   dropped or truncated. If those four sections alone exceed `budget.max_tokens`,
//!   [`build_context`] returns [`ContextError::BudgetExceeded`].
//! - **Memory sections** are trimmed monotonically until the rendered context fits within
//!   `budget.max_tokens`:
//!   1. Ranked retrieved memories are dropped lowest-scored first.
//!   2. If all ranked memories have been dropped and the context still exceeds the budget,
//!      present-agent relationship memories are dropped lowest-priority first, followed by
//!      present-agent relationship records (least recently seen first).
//!
//! This module is pure (no database, network, or LLM provider I/O). Callers persist
//! `last_accessed_at` updates only for [`AgentContext::included_memory_ids`].

use aworld_core::ValidationError;
use aworld_core::memory::{Memory, MemoryId, RelationshipRecord};
use aworld_core::soul::{Goal, GoalOrigin, Motivation, Priority, Soul};
use aworld_mind::persona::{PersonaCache, persona_block};

use crate::config::Budgets;
use crate::retrieval::{RetrievedMemories, ScoredMemory, compare_scored_memories};

/// Default context token budget per agent step (docs/PRODUCT_SPEC.md, MVP-11).
pub const DEFAULT_MAX_CONTEXT_TOKENS: u32 = 8_000;

/// Token budget configuration for [`build_context`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextBudget {
    /// Maximum estimated tokens allowed for the assembled step context.
    pub max_tokens: u32,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            max_tokens: DEFAULT_MAX_CONTEXT_TOKENS,
        }
    }
}

impl ContextBudget {
    /// Creates a budget with `max_tokens`.
    pub const fn new(max_tokens: u32) -> Self {
        Self { max_tokens }
    }

    /// Checks that `max_tokens` is positive.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.max_tokens == 0 {
            return Err(ValidationError::new(
                "context.max_tokens",
                "must be greater than 0",
            ));
        }
        Ok(())
    }
}

impl From<&Budgets> for ContextBudget {
    fn from(budgets: &Budgets) -> Self {
        Self {
            max_tokens: budgets.max_context_tokens,
        }
    }
}

/// Errors returned while assembling an [`AgentContext`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContextError {
    /// Invalid budget or input configuration.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
    /// Mandatory sections (persona, goals, drives, perception) alone exceed the budget.
    ///
    /// They are never dropped or truncated silently.
    #[error(
        "mandatory context sections require {required_tokens} estimated tokens, exceeding budget of {budget_tokens}"
    )]
    BudgetExceeded {
        /// Estimated tokens required by persona + goals + drives + perception alone.
        required_tokens: u32,
        /// Configured context token budget.
        budget_tokens: u32,
    },
}

/// Estimates token count using `ceil(chars / 4)`, returning `0` for empty text.
///
/// Uses the same `ceil(chars / 4)` heuristic as `aworld-mind` providers.
pub fn estimate_tokens(text: &str) -> u32 {
    tokens_from_char_count(text.chars().count())
}

fn tokens_from_char_count(chars: usize) -> u32 {
    u32::try_from(chars.div_ceil(4)).unwrap_or(u32::MAX)
}

/// Selective step context assembled within a token budget (PROJECT_RULES §6, MVP-11).
///
/// Structured fields let downstream prompt assembly (MVP-17) isolate external perception inside
/// an untrusted delimited block, while [`Self::render`] provides the canonical budgeted view.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentContext {
    /// Deterministic simulated persona block from `aworld_mind::persona`.
    pub persona: String,
    /// Rendered active goals (highest priority first).
    pub goals: String,
    /// One-line simulated drive summary (`Drives::summary`, PROJECT_RULES §10).
    pub drives: String,
    /// Structured relationship records for currently present agents included within budget.
    pub relationships: Vec<RelationshipRecord>,
    /// `MemoryKind::Relationship` memories for currently present agents included within budget.
    pub relationship_memories: Vec<Memory>,
    /// Ranked memories included within budget, highest score first.
    pub memories: Vec<ScoredMemory>,
    /// Current step perception text.
    pub perception: String,
    /// Number of ranked memories dropped to stay within [`Self::budget_tokens`].
    pub dropped_memories: usize,
    /// Number of present-agent relationship items dropped to stay within [`Self::budget_tokens`].
    pub dropped_relationships: usize,
    /// Estimated token count of [`Self::render`], guaranteed `<= budget_tokens`.
    pub estimated_tokens: u32,
    /// Configured token budget that was enforced.
    pub budget_tokens: u32,
}

impl AgentContext {
    /// Returns the IDs of every [`Memory`] record actually included in this context
    /// (both ranked memories and present-agent relationship memories).
    ///
    /// Pass these IDs to [`crate::MemoryStore::touch_memories`] or
    /// [`crate::MemoryRetriever::record_access`] so dropped memories do not have their
    /// `last_accessed_at` updated.
    pub fn included_memory_ids(&self) -> Vec<MemoryId> {
        let mut ids = Vec::with_capacity(self.relationship_memories.len() + self.memories.len());
        for mem in &self.relationship_memories {
            ids.push(mem.id);
        }
        for scored in &self.memories {
            ids.push(scored.memory.id);
        }
        ids
    }

    /// Renders all included context sections in a deterministic text layout.
    pub fn render(&self) -> String {
        render_sections(
            &self.persona,
            &self.goals,
            &self.drives,
            &self.relationships,
            &self.relationship_memories,
            &self.memories,
            &self.perception,
        )
    }
}

/// Builds a budgeted [`AgentContext`] from `soul`, `retrieved`, and `perception`.
///
/// Renders the persona block via [`aworld_mind::persona::persona_block`].
pub fn build_context(
    soul: &Soul,
    retrieved: &RetrievedMemories,
    perception: &str,
    budget: ContextBudget,
) -> Result<AgentContext, ContextError> {
    let persona = persona_block(&soul.identity.name, &soul.personality);
    build_context_with_persona(persona, &soul.motivation, retrieved, perception, budget)
}

/// Builds a budgeted [`AgentContext`] reusing a caller-owned [`PersonaCache`].
pub fn build_context_with_cache(
    soul: &Soul,
    persona_cache: &mut PersonaCache,
    retrieved: &RetrievedMemories,
    perception: &str,
    budget: ContextBudget,
) -> Result<AgentContext, ContextError> {
    let persona = persona_cache
        .get(&soul.identity.name, &soul.personality)
        .to_owned();
    build_context_with_persona(persona, &soul.motivation, retrieved, perception, budget)
}

/// Pure context builder taking an already-rendered `persona` block.
///
/// Mandatory sections (`persona`, `goals`, `drives`, `perception`) are never silently dropped:
/// if they alone exceed `budget.max_tokens`, returns [`ContextError::BudgetExceeded`].
/// Otherwise drops lowest-scored memories first (and then present-agent relationship items if
/// still over budget) until [`estimate_tokens`] of the rendered context is `<= budget.max_tokens`.
pub fn build_context_with_persona(
    persona: String,
    motivation: &Motivation,
    retrieved: &RetrievedMemories,
    perception: &str,
    budget: ContextBudget,
) -> Result<AgentContext, ContextError> {
    budget.validate()?;

    let goals = format_goals(motivation);
    let drives = motivation.drives.summary();
    let perception_owned = perception.to_owned();

    let mandatory_chars = mandatory_char_count(&persona, &goals, &drives, &perception_owned);
    let mandatory_tokens = tokens_from_char_count(mandatory_chars);
    if mandatory_tokens > budget.max_tokens {
        return Err(ContextError::BudgetExceeded {
            required_tokens: mandatory_tokens,
            budget_tokens: budget.max_tokens,
        });
    }

    let mut relationships = retrieved.relationships.clone();
    let mut relationship_memories = retrieved.relationship_memories.clone();
    let mut memories = retrieved.memories.clone();
    // Ensure highest-scored memories are first even if the caller constructed RetrievedMemories directly.
    memories.sort_by(compare_scored_memories);

    let mut rel_record_lens: Vec<usize> = relationships
        .iter()
        .map(|r| format_relationship_record(r).chars().count())
        .collect();
    let mut rel_mem_lens: Vec<usize> = relationship_memories
        .iter()
        .map(|m| format_memory(m).chars().count())
        .collect();
    let mut mem_lens: Vec<usize> = memories
        .iter()
        .map(|s| format_memory(&s.memory).chars().count())
        .collect();

    let mut rel_lines_chars: usize = section_lines_chars(&rel_record_lens, &rel_mem_lens);
    let mut mem_lines_chars: usize = lines_chars(&mem_lens);

    let mut dropped_memories = 0_usize;
    let mut dropped_relationships = 0_usize;

    while tokens_from_char_count(total_rendered_chars(
        mandatory_chars,
        rel_record_lens.len() + rel_mem_lens.len(),
        rel_lines_chars,
        mem_lens.len(),
        mem_lines_chars,
    )) > budget.max_tokens
    {
        if let Some(len) = mem_lens.pop() {
            memories.pop();
            dropped_memories += 1;
            mem_lines_chars = subtract_line_chars(mem_lines_chars, len, !mem_lens.is_empty());
        } else if let Some(len) = rel_mem_lens.pop() {
            relationship_memories.pop();
            dropped_relationships += 1;
            rel_lines_chars = subtract_line_chars(
                rel_lines_chars,
                len,
                !(rel_record_lens.is_empty() && rel_mem_lens.is_empty()),
            );
        } else if let Some(len) = rel_record_lens.pop() {
            relationships.pop();
            dropped_relationships += 1;
            rel_lines_chars =
                subtract_line_chars(rel_lines_chars, len, !rel_record_lens.is_empty());
        } else {
            break;
        }
    }

    let rendered = render_sections(
        &persona,
        &goals,
        &drives,
        &relationships,
        &relationship_memories,
        &memories,
        &perception_owned,
    );
    let estimated_tokens = estimate_tokens(&rendered);
    debug_assert!(estimated_tokens <= budget.max_tokens);

    Ok(AgentContext {
        persona,
        goals,
        drives,
        relationships,
        relationship_memories,
        memories,
        perception: perception_owned,
        dropped_memories,
        dropped_relationships,
        estimated_tokens,
        budget_tokens: budget.max_tokens,
    })
}

const PERSONA_HEADER: &str = "[Persona]\n";
const GOALS_HEADER: &str = "\n\n[Goals]\n";
const DRIVES_HEADER: &str = "\n\n[Drives]\n";
const RELATIONSHIPS_HEADER: &str = "\n\n[Relationships]\n";
const MEMORIES_HEADER: &str = "\n\n[Memories]\n";
const PERCEPTION_HEADER: &str = "\n\n[Perception]\n";

fn mandatory_char_count(persona: &str, goals: &str, drives: &str, perception: &str) -> usize {
    PERSONA_HEADER.len()
        + persona.chars().count()
        + GOALS_HEADER.len()
        + goals.chars().count()
        + DRIVES_HEADER.len()
        + drives.chars().count()
        + PERCEPTION_HEADER.len()
        + perception.chars().count()
}

fn lines_chars(lens: &[usize]) -> usize {
    if lens.is_empty() {
        return 0;
    }
    lens.iter().sum::<usize>() + (lens.len() - 1)
}

fn section_lines_chars(first: &[usize], second: &[usize]) -> usize {
    let total_count = first.len() + second.len();
    if total_count == 0 {
        return 0;
    }
    first.iter().sum::<usize>() + second.iter().sum::<usize>() + (total_count - 1)
}

fn subtract_line_chars(current: usize, removed_len: usize, has_remaining: bool) -> usize {
    let sep = usize::from(has_remaining);
    current.saturating_sub(removed_len + sep)
}

fn total_rendered_chars(
    mandatory_chars: usize,
    rel_count: usize,
    rel_lines_chars: usize,
    mem_count: usize,
    mem_lines_chars: usize,
) -> usize {
    let mut total = mandatory_chars;
    if rel_count > 0 {
        total += RELATIONSHIPS_HEADER.len() + rel_lines_chars;
    }
    if mem_count > 0 {
        total += MEMORIES_HEADER.len() + mem_lines_chars;
    }
    total
}

fn render_sections(
    persona: &str,
    goals: &str,
    drives: &str,
    relationships: &[RelationshipRecord],
    relationship_memories: &[Memory],
    memories: &[ScoredMemory],
    perception: &str,
) -> String {
    let mut out = String::new();
    out.push_str(PERSONA_HEADER);
    out.push_str(persona);
    out.push_str(GOALS_HEADER);
    out.push_str(goals);
    out.push_str(DRIVES_HEADER);
    out.push_str(drives);

    if !(relationships.is_empty() && relationship_memories.is_empty()) {
        out.push_str(RELATIONSHIPS_HEADER);
        let mut first = true;
        for record in relationships {
            if !first {
                out.push('\n');
            }
            out.push_str(&format_relationship_record(record));
            first = false;
        }
        for memory in relationship_memories {
            if !first {
                out.push('\n');
            }
            out.push_str(&format_memory(memory));
            first = false;
        }
    }

    if !memories.is_empty() {
        out.push_str(MEMORIES_HEADER);
        for (i, scored) in memories.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&format_memory(&scored.memory));
        }
    }

    out.push_str(PERCEPTION_HEADER);
    out.push_str(perception);
    out
}

fn format_goals(motivation: &Motivation) -> String {
    let active = motivation.active_goals();
    if active.is_empty() {
        return "None.".to_owned();
    }
    let lines: Vec<String> = active.into_iter().map(format_goal).collect();
    lines.join("\n")
}

fn format_goal(goal: &Goal) -> String {
    let priority = match goal.priority {
        Priority::High => "high",
        Priority::Medium => "medium",
        Priority::Low => "low",
    };
    let origin = match goal.origin {
        GoalOrigin::User => "user",
        GoalOrigin::Agent => "agent",
    };
    let note = goal.progress_note.trim();
    if note.is_empty() {
        format!("- [{priority}] ({origin}) {}", goal.text)
    } else {
        format!("- [{priority}] ({origin}) {} — progress: {note}", goal.text)
    }
}

fn format_relationship_record(record: &RelationshipRecord) -> String {
    format!(
        "- Peer {} (simulated sentiment {:+.2}): {}",
        record.peer_public_key.0, record.sentiment, record.summary
    )
}

fn format_memory(memory: &Memory) -> String {
    format!("- [{}] {}", memory.kind, memory.content)
}

#[cfg(test)]
mod tests {
    use aworld_core::memory::{Embedding, MemoryKind, RelationshipRecord};
    use aworld_core::soul::{Goal, GoalOrigin, GoalStatus, Priority, PublicKey};
    use aworld_mind::persona::PersonaCache;
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;
    use crate::memory_store::tests::{make_memory, test_soul};
    use crate::retrieval::{RetrievedMemories, ScoreBreakdown, ScoredMemory};

    fn sample_scored(
        agent_id: aworld_core::soul::AgentId,
        content: &str,
        score: f64,
        ts: i64,
    ) -> ScoredMemory {
        ScoredMemory {
            memory: make_memory(
                agent_id,
                MemoryKind::Episode,
                content,
                Some(Embedding::new("embed-v1", vec![1.0, 0.0]).unwrap()),
                5,
                ts,
            ),
            score,
            breakdown: ScoreBreakdown {
                recency: 1.0,
                importance: 0.5,
                cosine: 1.0,
            },
        }
    }

    #[test]
    fn estimate_tokens_matches_ceil_chars_div_four() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("a"), 1);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens("ğüşöç"), 2);
    }

    #[test]
    fn context_includes_persona_goals_drives_relationships_memories_and_perception() {
        let mut soul = test_soul(1);
        soul.identity.name = "Ada".to_owned();
        soul.motivation.goals.push(Goal {
            id: Uuid::from_u128(999),
            text: "Map the Library".to_owned(),
            origin: GoalOrigin::Agent,
            parent_id: Some(soul.motivation.goals[0].id),
            priority: Priority::High,
            status: GoalStatus::Active,
            progress_note: "Checked the east wing".to_owned(),
        });
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap();
        let agent = soul.identity.agent_id;

        let retrieved = RetrievedMemories {
            memories: vec![sample_scored(
                agent,
                "Saw Mira carrying old charts.",
                3.2,
                1_800_000_050,
            )],
            relationships: vec![RelationshipRecord {
                agent_id: agent,
                peer_public_key: PublicKey("mira-pk".to_owned()),
                summary: "Friendly archivist in the Library.".to_owned(),
                sentiment: 0.75,
                last_seen: now,
            }],
            relationship_memories: vec![make_memory(
                agent,
                MemoryKind::Relationship,
                "Mira prefers quiet study sessions.",
                None,
                6,
                1_800_000_060,
            )],
            retrieved_at: now,
        };

        let mut cache = PersonaCache::default();
        let ctx = build_context_with_cache(
            &soul,
            &mut cache,
            &retrieved,
            "You are in the Library. Mira waves.",
            ContextBudget::default(),
        )
        .unwrap();

        assert_eq!(cache.renders(), 1);
        assert_eq!(ctx.dropped_memories, 0);
        assert_eq!(ctx.dropped_relationships, 0);
        assert_eq!(ctx.estimated_tokens, estimate_tokens(&ctx.render()));
        assert!(ctx.estimated_tokens <= DEFAULT_MAX_CONTEXT_TOKENS);
        assert_eq!(ctx.included_memory_ids().len(), 2);

        let rendered = ctx.render();
        assert!(rendered.contains("You play Ada, a simulated character in A-WORLD."));
        assert!(rendered.contains("Simulated drive levels (0-100, not feelings):"));
        assert!(rendered.contains("simulated sentiment +0.75"));
        assert!(rendered.contains("Map the Library — progress: Checked the east wing"));
        assert!(rendered.contains("Saw Mira carrying old charts."));
        assert!(rendered.contains("Mira prefers quiet study sessions."));
        assert!(rendered.contains("You are in the Library. Mira waves."));
        // PROJECT_RULES §10 check: drives & persona never claim real feelings.
        assert!(!rendered.to_lowercase().contains("you feel"));
    }

    #[test]
    fn budget_drops_lowest_scored_memories_first_and_never_exceeds_budget() {
        let soul = test_soul(2);
        let agent = soul.identity.agent_id;
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap();

        // Intentionally provide memories unsorted to confirm builder enforces score order.
        let m_low = sample_scored(agent, &"L".repeat(200), 1.0, 1_800_000_001);
        let m_mid = sample_scored(agent, &"M".repeat(200), 2.0, 1_800_000_002);
        let m_high = sample_scored(agent, &"H".repeat(200), 3.0, 1_800_000_003);
        let high_id = m_high.memory.id;
        let mid_id = m_mid.memory.id;

        let retrieved = RetrievedMemories {
            memories: vec![m_low, m_high, m_mid],
            relationships: vec![],
            relationship_memories: vec![],
            retrieved_at: now,
        };

        let empty_retrieved = RetrievedMemories {
            memories: vec![],
            relationships: vec![],
            relationship_memories: vec![],
            retrieved_at: now,
        };
        let base_ctx = build_context(
            &soul,
            &empty_retrieved,
            "Quiet Plaza.",
            ContextBudget::default(),
        )
        .unwrap();
        // Give enough room for 2 memories (~215 chars each => ~112 tokens total + header), not 3.
        let tight_budget = ContextBudget::new(base_ctx.estimated_tokens + 125);

        let ctx = build_context(&soul, &retrieved, "Quiet Plaza.", tight_budget).unwrap();
        assert!(
            ctx.estimated_tokens <= tight_budget.max_tokens,
            "estimated {} > budget {}",
            ctx.estimated_tokens,
            tight_budget.max_tokens
        );
        assert_eq!(ctx.estimated_tokens, estimate_tokens(&ctx.render()));
        assert_eq!(ctx.memories.len(), 2);
        assert_eq!(ctx.dropped_memories, 1);
        assert_eq!(ctx.memories[0].memory.id, high_id);
        assert_eq!(ctx.memories[1].memory.id, mid_id);
        assert_eq!(ctx.included_memory_ids(), vec![high_id, mid_id]);
    }

    #[test]
    fn mandatory_sections_exceeding_budget_return_typed_error_never_silent_drop() {
        let soul = test_soul(3);
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap();
        let retrieved = RetrievedMemories {
            memories: vec![],
            relationships: vec![],
            relationship_memories: vec![],
            retrieved_at: now,
        };

        let err = build_context(&soul, &retrieved, "Perception text", ContextBudget::new(10))
            .unwrap_err();
        assert!(matches!(
            err,
            ContextError::BudgetExceeded {
                required_tokens,
                budget_tokens: 10
            } if required_tokens > 10
        ));

        let zero_err =
            build_context(&soul, &retrieved, "Perception", ContextBudget::new(0)).unwrap_err();
        assert!(matches!(
            zero_err,
            ContextError::Invalid(e) if e.field == "context.max_tokens"
        ));
    }

    #[test]
    fn exact_budget_boundary_with_relationships_and_memories_never_overflows() {
        let soul = test_soul(4);
        let agent = soul.identity.agent_id;
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap();

        let retrieved = RetrievedMemories {
            memories: (0..10)
                .map(|i| {
                    sample_scored(
                        agent,
                        &format!("Memory entry {i}: {}", "x".repeat(80)),
                        10.0 - i as f64,
                        1_800_000_000 + i,
                    )
                })
                .collect(),
            relationships: (0..4)
                .map(|i| RelationshipRecord {
                    agent_id: agent,
                    peer_public_key: PublicKey(format!("peer-{i}")),
                    summary: format!("Summary for peer {i}: {}", "y".repeat(60)),
                    sentiment: 0.25,
                    last_seen: now - time::Duration::seconds(i),
                })
                .collect(),
            relationship_memories: (0..3)
                .map(|i| {
                    make_memory(
                        agent,
                        MemoryKind::Relationship,
                        &format!("Rel mem {i}: {}", "z".repeat(60)),
                        None,
                        5,
                        1_800_000_000 + i,
                    )
                })
                .collect(),
            retrieved_at: now,
        };

        let empty = RetrievedMemories {
            memories: vec![],
            relationships: vec![],
            relationship_memories: vec![],
            retrieved_at: now,
        };
        let min_budget = build_context(&soul, &empty, "In the Workshop.", ContextBudget::default())
            .unwrap()
            .estimated_tokens;
        let full_tokens = build_context(
            &soul,
            &retrieved,
            "In the Workshop.",
            ContextBudget::default(),
        )
        .unwrap()
        .estimated_tokens;

        // Sweep every single integer token budget from min_budget to full_tokens + 5.
        for budget in min_budget..=(full_tokens + 5) {
            let ctx = build_context(
                &soul,
                &retrieved,
                "In the Workshop.",
                ContextBudget::new(budget),
            )
            .unwrap();
            let actual = estimate_tokens(&ctx.render());
            assert_eq!(ctx.estimated_tokens, actual, "budget={budget}");
            assert!(
                actual <= budget,
                "context exceeded budget: actual={actual} > budget={budget}"
            );
            // Relationships are only dropped after all ranked memories have been dropped.
            if ctx.dropped_relationships > 0 {
                assert!(ctx.memories.is_empty(), "budget={budget}");
            }
        }
    }

    #[test]
    fn inactive_goals_are_excluded_and_empty_active_goals_render_none() {
        let mut soul = test_soul(5);
        soul.motivation.goals[0].status = GoalStatus::Done;
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_100).unwrap();
        let retrieved = RetrievedMemories {
            memories: vec![],
            relationships: vec![],
            relationship_memories: vec![],
            retrieved_at: now,
        };
        let ctx = build_context(&soul, &retrieved, "Alone.", ContextBudget::default()).unwrap();
        assert_eq!(ctx.goals, "None.");
    }
}
