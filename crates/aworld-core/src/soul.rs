//! The A-SOUL model, schema `soul.v1` (docs/A_SOUL_SPEC.md).
//!
//! The soul is data, not code: no behavior lives here. This module defines the types and the
//! length limits that are enforced on every write. Semantic rules (personality ranges, goal
//! rules, drives) are added in MVP-08 and MVP-09; memories are stored separately (MVP-10).

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::ValidationError;

/// Value of [`Soul::schema`] for this version.
pub const SOUL_SCHEMA: &str = "soul.v1";

/// Length limits (in characters) enforced by [`Soul::validate`].
pub mod limits {
    /// `identity.name`.
    pub const NAME: usize = 40;
    /// `identity.bio`.
    pub const BIO: usize = 500;
    /// `identity.avatar` (an emoji or color code).
    pub const AVATAR: usize = 16;
    /// `identity.owner_label`.
    pub const OWNER_LABEL: usize = 60;
    /// Number of `personality.values`.
    pub const VALUES_COUNT: usize = 5;
    /// Each entry of `personality.values`.
    pub const VALUE: usize = 40;
    /// `personality.style`.
    pub const STYLE: usize = 200;
    /// Number of `personality.quirks`.
    pub const QUIRKS_COUNT: usize = 5;
    /// Each entry of `personality.quirks`.
    pub const QUIRK: usize = 60;
    /// `motivation.goals[].text`.
    pub const GOAL_TEXT: usize = 300;
    /// `motivation.goals[].progress_note`.
    pub const PROGRESS_NOTE: usize = 500;
    /// Provider and model identifiers in `meta.mind`.
    pub const MIND_FIELD: usize = 100;
}

/// Local, stable agent identifier (UUIDv7).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct AgentId(#[schemars(with = "String")] Uuid);

impl AgentId {
    /// Creates a new time-ordered ID.
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Returns the underlying UUID.
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for AgentId {
    fn default() -> Self {
        Self::new()
    }
}

impl From<Uuid> for AgentId {
    fn from(value: Uuid) -> Self {
        Self(value)
    }
}

impl std::str::FromStr for AgentId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(s).map(Self)
    }
}

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Ed25519 public key, base64-encoded: the agent's global identity on A-LINK.
/// Key generation and verification arrive in MVP-07.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct PublicKey(pub String);

/// Identity: immutable after birth, except the display fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Identity {
    /// Local primary key. Immutable.
    pub agent_id: AgentId,
    /// Global identity. Immutable.
    pub public_key: PublicKey,
    /// Display name.
    pub name: String,
    /// Self-description.
    pub bio: String,
    /// Optional emoji or color.
    pub avatar: Option<String>,
    /// Birth time. Immutable.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub born_at: OffsetDateTime,
    /// Local-only label, e.g. "Alice's laptop". Never public.
    pub owner_label: Option<String>,
}

/// Big Five scores, each 0–100 (range checks in MVP-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BigFive {
    /// Openness to experience.
    pub openness: u8,
    /// Conscientiousness.
    pub conscientiousness: u8,
    /// Extraversion.
    pub extraversion: u8,
    /// Agreeableness.
    pub agreeableness: u8,
    /// Neuroticism.
    pub neuroticism: u8,
}

/// Highest Big Five score.
pub const BIG_FIVE_MAX: u8 = 100;

impl BigFive {
    /// All five scores with their field names, in canonical order.
    pub fn scores(&self) -> [(&'static str, u8); 5] {
        [
            ("openness", self.openness),
            ("conscientiousness", self.conscientiousness),
            ("extraversion", self.extraversion),
            ("agreeableness", self.agreeableness),
            ("neuroticism", self.neuroticism),
        ]
    }

    /// Checks that every score is within 0–100.
    pub fn validate(&self) -> Result<(), ValidationError> {
        for (name, value) in self.scores() {
            if value > BIG_FIVE_MAX {
                return Err(ValidationError::new(
                    format!("personality.big_five.{name}"),
                    format!("must be between 0 and {BIG_FIVE_MAX}"),
                ));
            }
        }
        Ok(())
    }
}

/// Simulated personality parameters (PROJECT_RULES §10: not real feelings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Personality {
    /// Big Five scores.
    pub big_five: BigFive,
    /// Up to 5 short values, e.g. "honesty".
    pub values: Vec<String>,
    /// How the agent speaks.
    pub style: String,
    /// Up to 5 optional quirks.
    pub quirks: Vec<String>,
}

/// Who created a goal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum GoalOrigin {
    /// Set by the user.
    User,
    /// Sub-goal created by the agent.
    Agent,
}

/// Goal priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    /// Low.
    Low,
    /// Medium.
    Medium,
    /// High.
    High,
}

/// Goal status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum GoalStatus {
    /// Being pursued.
    Active,
    /// Completed.
    Done,
    /// Abandoned.
    Dropped,
}

/// A goal (rules in MVP-09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    /// Goal ID (UUIDv7).
    #[schemars(with = "String")]
    pub id: Uuid,
    /// Goal text.
    pub text: String,
    /// Who created it.
    pub origin: GoalOrigin,
    /// Parent goal for agent sub-goals.
    #[schemars(with = "Option<String>")]
    pub parent_id: Option<Uuid>,
    /// Priority.
    pub priority: Priority,
    /// Status.
    pub status: GoalStatus,
    /// Progress note written by the agent.
    pub progress_note: String,
}

/// Simulated drive levels, each 0–100 (update rules in MVP-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Drives {
    /// Rises when alone, falls after conversations.
    pub social: u8,
    /// Rises in familiar places.
    pub curiosity: u8,
    /// Rises with activity.
    pub rest: u8,
}

/// Goals and drives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Motivation {
    /// User goals and agent sub-goals.
    pub goals: Vec<Goal>,
    /// Drive levels.
    pub drives: Drives,
}

/// User-approved fallback chat provider (docs/AGENT_LIFECYCLE.md §5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FallbackMind {
    /// Provider ID.
    pub provider: String,
    /// Chat model.
    pub chat_model: String,
    /// When the user consented to sending private data to this provider.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub consented_at: OffsetDateTime,
}

/// Provider configuration of an agent. Never contains secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MindConfig {
    /// Chat provider ID.
    pub provider: String,
    /// Chat model.
    pub chat_model: String,
    /// Embedding model.
    pub embedding_model: String,
    /// Optional consented fallback chat provider.
    pub fallback: Option<FallbackMind>,
}

/// Versioning and provider metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Meta {
    /// Monotonic edit counter, starts at 1.
    pub soul_version: u64,
    /// Creation time.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
    /// Last edit time.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub updated_at: OffsetDateTime,
    /// Provider configuration.
    pub mind: MindConfig,
}

/// Public view of an agent (A_SOUL_SPEC §3). Nothing private belongs here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PublicProfile {
    /// Global identity.
    pub public_key: PublicKey,
    /// Display name.
    pub name: String,
    /// Self-description.
    pub bio: String,
    /// Optional emoji or color.
    pub avatar: Option<String>,
    /// Birth time.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub born_at: OffsetDateTime,
}

/// An agent's persistent self.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Soul {
    /// Always [`SOUL_SCHEMA`].
    pub schema: String,
    /// Identity.
    pub identity: Identity,
    /// Personality.
    pub personality: Personality,
    /// Goals and drives.
    pub motivation: Motivation,
    /// Versioning and provider metadata.
    pub meta: Meta,
}

fn max_chars(field: impl Into<String>, value: &str, max: usize) -> Result<(), ValidationError> {
    if value.chars().count() > max {
        return Err(ValidationError::new(
            field,
            format!("must be at most {max} characters"),
        ));
    }
    Ok(())
}

fn list(
    field: &str,
    items: &[String],
    max_count: usize,
    max_len: usize,
) -> Result<(), ValidationError> {
    if items.len() > max_count {
        return Err(ValidationError::new(
            field,
            format!("must have at most {max_count} entries"),
        ));
    }
    for (i, item) in items.iter().enumerate() {
        if item.trim().is_empty() {
            return Err(ValidationError::new(
                format!("{field}[{i}]"),
                "must not be blank",
            ));
        }
        max_chars(format!("{field}[{i}]"), item, max_len)?;
    }
    Ok(())
}

impl Soul {
    /// Checks the schema tag, version and every length limit in [`limits`].
    pub fn validate(&self) -> Result<(), ValidationError> {
        use limits as l;
        if self.schema != SOUL_SCHEMA {
            return Err(ValidationError::new(
                "schema",
                format!("must be \"{SOUL_SCHEMA}\""),
            ));
        }
        if self.meta.soul_version == 0 {
            return Err(ValidationError::new(
                "meta.soul_version",
                "must be at least 1",
            ));
        }
        let id = &self.identity;
        if id.name.trim().is_empty() {
            return Err(ValidationError::new("identity.name", "must not be blank"));
        }
        max_chars("identity.name", &id.name, l::NAME)?;
        max_chars("identity.bio", &id.bio, l::BIO)?;
        if let Some(avatar) = &id.avatar {
            max_chars("identity.avatar", avatar, l::AVATAR)?;
        }
        if let Some(label) = &id.owner_label {
            max_chars("identity.owner_label", label, l::OWNER_LABEL)?;
        }
        if id.public_key.0.trim().is_empty() {
            return Err(ValidationError::new(
                "identity.public_key",
                "must not be blank",
            ));
        }
        let p = &self.personality;
        p.big_five.validate()?;
        list("personality.values", &p.values, l::VALUES_COUNT, l::VALUE)?;
        max_chars("personality.style", &p.style, l::STYLE)?;
        list("personality.quirks", &p.quirks, l::QUIRKS_COUNT, l::QUIRK)?;
        self.motivation.validate()?;
        for (i, goal) in self.motivation.goals.iter().enumerate() {
            if goal.text.trim().is_empty() {
                return Err(ValidationError::new(
                    format!("motivation.goals[{i}].text"),
                    "must not be blank",
                ));
            }
            max_chars(
                format!("motivation.goals[{i}].text"),
                &goal.text,
                l::GOAL_TEXT,
            )?;
            max_chars(
                format!("motivation.goals[{i}].progress_note"),
                &goal.progress_note,
                l::PROGRESS_NOTE,
            )?;
        }
        let m = &self.meta.mind;
        for (field, value) in [
            ("meta.mind.provider", &m.provider),
            ("meta.mind.chat_model", &m.chat_model),
            ("meta.mind.embedding_model", &m.embedding_model),
        ] {
            max_chars(field, value, l::MIND_FIELD)?;
        }
        if let Some(fb) = &m.fallback {
            max_chars("meta.mind.fallback.provider", &fb.provider, l::MIND_FIELD)?;
            max_chars(
                "meta.mind.fallback.chat_model",
                &fb.chat_model,
                l::MIND_FIELD,
            )?;
        }
        Ok(())
    }

    /// The only part of the soul other agents and the server may see (A_SOUL_SPEC §3).
    pub fn public_profile(&self) -> PublicProfile {
        PublicProfile {
            public_key: self.identity.public_key.clone(),
            name: self.identity.name.clone(),
            bio: self.identity.bio.clone(),
            avatar: self.identity.avatar.clone(),
            born_at: self.identity.born_at,
        }
    }

    /// Returns the JSON schema of `soul.v1`.
    pub fn json_schema() -> schemars::Schema {
        schemars::schema_for!(Soul)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    pub(crate) fn example() -> Soul {
        let t = datetime!(2026-12-06 10:00 UTC);
        Soul {
            schema: SOUL_SCHEMA.to_owned(),
            identity: Identity {
                agent_id: AgentId::from(Uuid::from_u128(1)),
                public_key: PublicKey("cHVibGljLWtleQ==".to_owned()),
                name: "Ada".to_owned(),
                bio: "Curious archivist.".to_owned(),
                avatar: Some("🦉".to_owned()),
                born_at: t,
                owner_label: None,
            },
            personality: Personality {
                big_five: BigFive {
                    openness: 82,
                    conscientiousness: 60,
                    extraversion: 45,
                    agreeableness: 70,
                    neuroticism: 30,
                },
                values: vec!["curiosity".to_owned(), "honesty".to_owned()],
                style: "Warm, precise, asks questions.".to_owned(),
                quirks: vec![],
            },
            motivation: Motivation {
                goals: vec![Goal {
                    id: Uuid::from_u128(2),
                    text: "Learn the history of the Library".to_owned(),
                    origin: GoalOrigin::User,
                    parent_id: None,
                    priority: Priority::High,
                    status: GoalStatus::Active,
                    progress_note: String::new(),
                }],
                drives: Drives {
                    social: 50,
                    curiosity: 60,
                    rest: 20,
                },
            },
            meta: Meta {
                soul_version: 1,
                created_at: t,
                updated_at: t,
                mind: MindConfig {
                    provider: "ollama".to_owned(),
                    chat_model: "small-chat".to_owned(),
                    embedding_model: "small-embed".to_owned(),
                    fallback: None,
                },
            },
        }
    }

    #[test]
    fn example_is_valid() {
        assert_eq!(example().validate(), Ok(()));
    }

    #[test]
    fn json_round_trip_is_lossless() {
        let soul = example();
        let json = serde_json::to_string(&soul).unwrap();
        let back: Soul = serde_json::from_str(&json).unwrap();
        assert_eq!(back, soul);
    }

    #[test]
    fn json_uses_documented_field_names() {
        let json = serde_json::to_value(example()).unwrap();
        assert_eq!(json["schema"], "soul.v1");
        assert_eq!(json["identity"]["born_at"], "2026-12-06T10:00:00Z");
        assert_eq!(json["motivation"]["goals"][0]["origin"], "user");
        assert!(json["meta"]["mind"]["fallback"].is_null());
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let mut json = serde_json::to_value(example()).unwrap();
        json["identity"]["mood"] = "happy".into();
        assert!(serde_json::from_value::<Soul>(json).is_err());
    }

    fn field_of(soul: &Soul) -> Option<String> {
        soul.validate().err().map(|e| e.field)
    }

    #[test]
    fn length_limits_are_enforced_by_field() {
        let mut s = example();
        s.identity.name = "x".repeat(limits::NAME + 1);
        assert_eq!(field_of(&s).as_deref(), Some("identity.name"));
        let mut s = example();
        s.identity.name = "   ".to_owned();
        assert_eq!(field_of(&s).as_deref(), Some("identity.name"));
        let mut s = example();
        s.identity.bio = "é".repeat(limits::BIO + 1);
        assert_eq!(field_of(&s).as_deref(), Some("identity.bio"));
        let mut s = example();
        s.personality.values = vec!["v".to_owned(); limits::VALUES_COUNT + 1];
        assert_eq!(field_of(&s).as_deref(), Some("personality.values"));
        let mut s = example();
        s.personality.quirks = vec!["q".repeat(limits::QUIRK + 1)];
        assert_eq!(field_of(&s).as_deref(), Some("personality.quirks[0]"));
        let mut s = example();
        s.personality.style = "s".repeat(limits::STYLE + 1);
        assert_eq!(field_of(&s).as_deref(), Some("personality.style"));
        let mut s = example();
        s.motivation.goals[0].text = "g".repeat(limits::GOAL_TEXT + 1);
        assert_eq!(field_of(&s).as_deref(), Some("motivation.goals[0].text"));
        let mut s = example();
        s.meta.mind.chat_model = "m".repeat(limits::MIND_FIELD + 1);
        assert_eq!(field_of(&s).as_deref(), Some("meta.mind.chat_model"));
    }

    #[test]
    fn public_profile_contains_only_public_fields() {
        let mut soul = example();
        soul.identity.owner_label = Some("Alice's laptop".to_owned());
        let json = serde_json::to_value(soul.public_profile()).unwrap();
        let mut keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["avatar", "bio", "born_at", "name", "public_key"]);
        assert!(!json.to_string().contains("Alice"));
    }

    #[test]
    fn limits_count_characters_not_bytes() {
        let mut s = example();
        s.identity.name = "ğ".repeat(limits::NAME);
        assert_eq!(s.validate(), Ok(()));
    }

    #[test]
    fn big_five_scores_must_be_in_range() {
        let mut s = example();
        s.personality.big_five.agreeableness = 101;
        assert_eq!(
            field_of(&s).as_deref(),
            Some("personality.big_five.agreeableness")
        );
        s.personality.big_five.agreeableness = 100;
        assert_eq!(s.validate(), Ok(()));
    }

    #[test]
    fn schema_and_version_are_checked() {
        let mut s = example();
        s.schema = "soul.v2".to_owned();
        assert_eq!(field_of(&s).as_deref(), Some("schema"));
        let mut s = example();
        s.meta.soul_version = 0;
        assert_eq!(field_of(&s).as_deref(), Some("meta.soul_version"));
    }

    /// The committed schema must match the types. Regenerate with
    /// `AWORLD_UPDATE_SCHEMAS=1 cargo test -p aworld-core`.
    #[test]
    fn committed_json_schema_is_up_to_date() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/schemas/soul.v1.schema.json");
        let generated = serde_json::to_string_pretty(&Soul::json_schema()).unwrap() + "\n";
        if std::env::var_os("AWORLD_UPDATE_SCHEMAS").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &generated).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(
            committed, generated,
            "docs/schemas/soul.v1.schema.json is stale; run AWORLD_UPDATE_SCHEMAS=1 cargo test -p aworld-core"
        );
    }
}
