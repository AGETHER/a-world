//! Persistent memory model (docs/A_SOUL_SPEC.md §2.3, MVP-10). Pure data and validation.
//!
//! Memories and relationship records live in the local SQLite store (`aworld-runtime`),
//! separate from the `soul.v1` JSON row. This module contains no I/O.

use std::fmt;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::ValidationError;
use crate::soul::{AgentId, PublicKey};

/// Validation limits for memory and relationship records (A_SOUL_SPEC §2.3).
pub mod limits {
    /// Maximum character length of [`super::Memory::content`].
    pub const CONTENT: usize = 1_000;
    /// Minimum [`super::Memory::importance`] score.
    pub const IMPORTANCE_MIN: u8 = 1;
    /// Maximum [`super::Memory::importance`] score.
    pub const IMPORTANCE_MAX: u8 = 10;
    /// Maximum character length of [`super::Embedding::model`].
    pub const MODEL_NAME: usize = crate::soul::limits::MIND_FIELD;
    /// Maximum character length of [`super::RelationshipRecord::summary`].
    pub const RELATIONSHIP_SUMMARY: usize = 1_000;
    /// Minimum [`super::RelationshipRecord::sentiment`] score.
    pub const SENTIMENT_MIN: f32 = -1.0;
    /// Maximum [`super::RelationshipRecord::sentiment`] score.
    pub const SENTIMENT_MAX: f32 = 1.0;
}

/// Stable memory identifier (UUIDv7).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct MemoryId(#[schemars(with = "String")] Uuid);

impl MemoryId {
    /// Creates a new time-ordered memory ID.
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    /// Returns the underlying UUID.
    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for MemoryId {
    fn default() -> Self {
        Self::new()
    }
}

impl From<Uuid> for MemoryId {
    fn from(value: Uuid) -> Self {
        Self(value)
    }
}

impl From<MemoryId> for Uuid {
    fn from(value: MemoryId) -> Self {
        value.0
    }
}

impl FromStr for MemoryId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(s).map(Self)
    }
}

impl fmt::Display for MemoryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The four memory categories defined in A_SOUL_SPEC §2.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MemoryKind {
    /// Created by an agent loop step with an observable event.
    Episode,
    /// Synthesized by a reflection job from earlier episodes.
    Reflection,
    /// Entered by the user or extracted from episodes.
    Fact,
    /// Relationship memory about another agent.
    Relationship,
}

impl MemoryKind {
    /// Canonical lowercase storage representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Episode => "episode",
            Self::Reflection => "reflection",
            Self::Fact => "fact",
            Self::Relationship => "relationship",
        }
    }
}

impl fmt::Display for MemoryKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for MemoryKind {
    type Err = ValidationError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "episode" => Ok(Self::Episode),
            "reflection" => Ok(Self::Reflection),
            "fact" => Ok(Self::Fact),
            "relationship" => Ok(Self::Relationship),
            _ => Err(ValidationError::new(
                "memory.kind",
                "must be one of: episode, reflection, fact, relationship",
            )),
        }
    }
}

/// Dense `f32` embedding vector paired with the model name that produced it (ROADMAP D17).
///
/// Vectors from different models must never be compared; storing `model` alongside `values`
/// lets the store and retrieval layers enforce model and dimension consistency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Embedding {
    /// Identifier of the embedding model that produced `values`.
    pub model: String,
    /// Non-empty vector of finite `f32` components.
    pub values: Vec<f32>,
}

impl Embedding {
    /// Constructs a validated embedding.
    pub fn new(model: impl Into<String>, values: Vec<f32>) -> Result<Self, ValidationError> {
        let embedding = Self {
            model: model.into(),
            values,
        };
        embedding.validate()?;
        Ok(embedding)
    }

    /// Number of components (dimensions) in the vector.
    pub fn dimension(&self) -> usize {
        self.values.len()
    }

    /// Validates the model name and vector values.
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.validate_with_prefix("embedding")
    }

    fn validate_with_prefix(&self, prefix: &str) -> Result<(), ValidationError> {
        let model_field = format!("{prefix}.model");
        if self.model.trim().is_empty() {
            return Err(ValidationError::new(model_field, "must not be blank"));
        }
        if self.model.chars().count() > limits::MODEL_NAME {
            return Err(ValidationError::new(
                model_field,
                format!("must be at most {} characters", limits::MODEL_NAME),
            ));
        }
        let values_field = format!("{prefix}.values");
        if self.values.is_empty() {
            return Err(ValidationError::new(values_field, "must not be empty"));
        }
        if self.values.iter().any(|v| !v.is_finite()) {
            return Err(ValidationError::new(
                values_field,
                "must contain only finite numbers",
            ));
        }
        Ok(())
    }

    /// Encodes `values` as a packed little-endian IEEE 754 `f32` byte blob.
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.values.len() * 4);
        for value in &self.values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    /// Decodes a packed little-endian IEEE 754 `f32` byte blob and validates the result.
    pub fn from_le_bytes(model: impl Into<String>, bytes: &[u8]) -> Result<Self, ValidationError> {
        if bytes.is_empty() {
            return Err(ValidationError::new(
                "embedding.values",
                "byte blob must not be empty",
            ));
        }
        let (chunks, remainder) = bytes.as_chunks::<4>();
        if !remainder.is_empty() {
            return Err(ValidationError::new(
                "embedding.values",
                "byte blob length must be a multiple of 4",
            ));
        }
        let values: Vec<f32> = chunks.iter().map(|c| f32::from_le_bytes(*c)).collect();
        Self::new(model, values)
    }
}

/// One memory record belonging to an agent (A_SOUL_SPEC §2.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Memory {
    /// Stable memory identifier (UUIDv7).
    pub id: MemoryId,
    /// Owning agent.
    pub agent_id: AgentId,
    /// Memory category.
    pub kind: MemoryKind,
    /// Natural-language memory text (1 to 1,000 characters, not blank).
    pub content: String,
    /// Optional embedding vector with its producing model name.
    pub embedding: Option<Embedding>,
    /// Importance score, 1–10.
    pub importance: u8,
    /// When the memory was created.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub created_at: OffsetDateTime,
    /// When the memory was last retrieved, or `None` if never accessed.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schemars(with = "Option<String>")]
    pub last_accessed_at: Option<OffsetDateTime>,
    /// Public keys of agents this memory is about.
    pub subjects: Vec<PublicKey>,
    /// Source memory IDs (for reflections: the episodes that produced it).
    pub source_ids: Vec<MemoryId>,
}

impl Memory {
    /// Checks all field limits and invariants from A_SOUL_SPEC §2.3.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.content.trim().is_empty() {
            return Err(ValidationError::new("memory.content", "must not be blank"));
        }
        if self.content.chars().count() > limits::CONTENT {
            return Err(ValidationError::new(
                "memory.content",
                format!("must be at most {} characters", limits::CONTENT),
            ));
        }
        if !(limits::IMPORTANCE_MIN..=limits::IMPORTANCE_MAX).contains(&self.importance) {
            return Err(ValidationError::new(
                "memory.importance",
                format!(
                    "must be between {} and {}",
                    limits::IMPORTANCE_MIN,
                    limits::IMPORTANCE_MAX
                ),
            ));
        }
        if let Some(embedding) = &self.embedding {
            embedding.validate_with_prefix("memory.embedding")?;
        }
        for (i, subject) in self.subjects.iter().enumerate() {
            if subject.0.trim().is_empty() {
                return Err(ValidationError::new(
                    format!("memory.subjects[{i}]"),
                    "must not be blank",
                ));
            }
        }
        for (i, source_id) in self.source_ids.iter().enumerate() {
            if *source_id == self.id {
                return Err(ValidationError::new(
                    format!("memory.source_ids[{i}]"),
                    "memory cannot reference itself as a source",
                ));
            }
            if self.source_ids[..i].contains(source_id) {
                return Err(ValidationError::new(
                    format!("memory.source_ids[{i}]"),
                    "duplicate source memory id",
                ));
            }
        }
        Ok(())
    }
}

/// Per-known-agent relationship record (A_SOUL_SPEC §2.3).
///
/// `sentiment` is a simulated parameter in `-1.0..=1.0`, not a real feeling (PROJECT_RULES §10).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RelationshipRecord {
    /// Owning agent.
    pub agent_id: AgentId,
    /// Global identity (Ed25519 public key) of the known peer agent.
    pub peer_public_key: PublicKey,
    /// Natural-language summary of the relationship (1 to 1,000 characters, not blank).
    pub summary: String,
    /// Simulated sentiment score in `-1.0..=1.0`.
    pub sentiment: f32,
    /// Timestamp of the last observed interaction with this peer.
    #[serde(with = "time::serde::rfc3339")]
    #[schemars(with = "String")]
    pub last_seen: OffsetDateTime,
}

impl RelationshipRecord {
    /// Checks all field limits and invariants.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.peer_public_key.0.trim().is_empty() {
            return Err(ValidationError::new(
                "relationship.peer_public_key",
                "must not be blank",
            ));
        }
        if self.summary.trim().is_empty() {
            return Err(ValidationError::new(
                "relationship.summary",
                "must not be blank",
            ));
        }
        if self.summary.chars().count() > limits::RELATIONSHIP_SUMMARY {
            return Err(ValidationError::new(
                "relationship.summary",
                format!(
                    "must be at most {} characters",
                    limits::RELATIONSHIP_SUMMARY
                ),
            ));
        }
        if !self.sentiment.is_finite()
            || !(limits::SENTIMENT_MIN..=limits::SENTIMENT_MAX).contains(&self.sentiment)
        {
            return Err(ValidationError::new(
                "relationship.sentiment",
                "must be a finite number between -1.0 and 1.0",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;
    use uuid::Uuid;

    use super::*;

    fn sample_memory() -> Memory {
        let t = datetime!(2026-12-06 10:00 UTC);
        Memory {
            id: MemoryId::from(Uuid::from_u128(10)),
            agent_id: AgentId::from(Uuid::from_u128(1)),
            kind: MemoryKind::Episode,
            content: "Mira said she studies old maps in the Library.".to_owned(),
            embedding: Some(Embedding::new("nomic-embed-text", vec![0.25, -0.5, 0.75]).unwrap()),
            importance: 6,
            created_at: t,
            last_accessed_at: None,
            subjects: vec![PublicKey("mira-key".to_owned())],
            source_ids: vec![],
        }
    }

    fn sample_relationship() -> RelationshipRecord {
        RelationshipRecord {
            agent_id: AgentId::from(Uuid::from_u128(1)),
            peer_public_key: PublicKey("mira-key".to_owned()),
            summary: "Shares an interest in historical maps.".to_owned(),
            sentiment: 0.65,
            last_seen: datetime!(2026-12-06 10:15 UTC),
        }
    }

    #[test]
    fn memory_and_relationship_json_round_trip() {
        let mem = sample_memory();
        assert_eq!(mem.validate(), Ok(()));
        let json = serde_json::to_string(&mem).unwrap();
        let back: Memory = serde_json::from_str(&json).unwrap();
        assert_eq!(back, mem);

        let rel = sample_relationship();
        assert_eq!(rel.validate(), Ok(()));
        let rel_json = serde_json::to_string(&rel).unwrap();
        let rel_back: RelationshipRecord = serde_json::from_str(&rel_json).unwrap();
        assert_eq!(rel_back, rel);
    }

    #[test]
    fn memory_kind_string_round_trip() {
        for (kind, expected) in [
            (MemoryKind::Episode, "episode"),
            (MemoryKind::Reflection, "reflection"),
            (MemoryKind::Fact, "fact"),
            (MemoryKind::Relationship, "relationship"),
        ] {
            assert_eq!(kind.as_str(), expected);
            assert_eq!(kind.to_string(), expected);
            assert_eq!(expected.parse::<MemoryKind>(), Ok(kind));
        }
        assert_eq!(
            "unknown".parse::<MemoryKind>().unwrap_err().field,
            "memory.kind"
        );
    }

    #[test]
    fn embedding_le_bytes_round_trip_and_validation() {
        let emb = Embedding::new("embed-v1", vec![0.0, -1.25, 3.5, f32::MIN_POSITIVE]).unwrap();
        assert_eq!(emb.dimension(), 4);
        let bytes = emb.to_le_bytes();
        assert_eq!(bytes.len(), 16);
        let decoded = Embedding::from_le_bytes("embed-v1", &bytes).unwrap();
        assert_eq!(decoded, emb);

        assert_eq!(
            Embedding::from_le_bytes("embed-v1", &[]).unwrap_err().field,
            "embedding.values"
        );
        assert_eq!(
            Embedding::from_le_bytes("embed-v1", &[1, 2, 3])
                .unwrap_err()
                .field,
            "embedding.values"
        );
        let nan_bytes = f32::NAN.to_le_bytes();
        assert_eq!(
            Embedding::from_le_bytes("embed-v1", &nan_bytes)
                .unwrap_err()
                .field,
            "embedding.values"
        );
        assert_eq!(
            Embedding::new("   ", vec![1.0]).unwrap_err().field,
            "embedding.model"
        );
        assert_eq!(
            Embedding::new("m".repeat(limits::MODEL_NAME + 1), vec![1.0])
                .unwrap_err()
                .field,
            "embedding.model"
        );
        assert_eq!(
            Embedding::new("embed-v1", vec![f32::INFINITY])
                .unwrap_err()
                .field,
            "embedding.values"
        );
    }

    #[test]
    fn memory_content_and_importance_validation() {
        let mut m = sample_memory();
        m.content = "   ".to_owned();
        assert_eq!(m.validate().unwrap_err().field, "memory.content");

        let mut m = sample_memory();
        m.content = "ğ".repeat(limits::CONTENT);
        assert_eq!(m.validate(), Ok(()));

        m.content = "ğ".repeat(limits::CONTENT + 1);
        assert_eq!(m.validate().unwrap_err().field, "memory.content");

        for invalid in [0, 11, 255] {
            let mut m = sample_memory();
            m.importance = invalid;
            assert_eq!(m.validate().unwrap_err().field, "memory.importance");
        }
        for valid in [limits::IMPORTANCE_MIN, 5, limits::IMPORTANCE_MAX] {
            let mut m = sample_memory();
            m.importance = valid;
            assert_eq!(m.validate(), Ok(()));
        }
    }

    #[test]
    fn memory_subjects_and_source_ids_validation() {
        let mut m = sample_memory();
        m.subjects.push(PublicKey("  ".to_owned()));
        assert_eq!(m.validate().unwrap_err().field, "memory.subjects[1]");

        let mut m = sample_memory();
        m.source_ids = vec![m.id];
        assert_eq!(m.validate().unwrap_err().field, "memory.source_ids[0]");

        let src = MemoryId::from(Uuid::from_u128(99));
        let mut m = sample_memory();
        m.source_ids = vec![src, src];
        assert_eq!(m.validate().unwrap_err().field, "memory.source_ids[1]");
    }

    #[test]
    fn relationship_validation_enforces_bounds() {
        let mut r = sample_relationship();
        r.peer_public_key = PublicKey(" ".to_owned());
        assert_eq!(
            r.validate().unwrap_err().field,
            "relationship.peer_public_key"
        );

        let mut r = sample_relationship();
        r.summary = "   ".to_owned();
        assert_eq!(r.validate().unwrap_err().field, "relationship.summary");

        let mut r = sample_relationship();
        r.summary = "s".repeat(limits::RELATIONSHIP_SUMMARY + 1);
        assert_eq!(r.validate().unwrap_err().field, "relationship.summary");

        for bad in [-1.01, 1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut r = sample_relationship();
            r.sentiment = bad;
            assert_eq!(r.validate().unwrap_err().field, "relationship.sentiment");
        }
        for ok in [-1.0, 0.0, 1.0] {
            let mut r = sample_relationship();
            r.sentiment = ok;
            assert_eq!(r.validate(), Ok(()));
        }
    }
}
