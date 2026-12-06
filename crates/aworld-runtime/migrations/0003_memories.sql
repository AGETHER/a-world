-- Persistent memories and relationship records (docs/A_SOUL_SPEC.md §2.3, MVP-10).
-- Embeddings are stored as packed little-endian IEEE 754 f32 BLOBs paired with their
-- producing model name and vector dimension so vectors from different models are never mixed.
CREATE TABLE memories (
    id               TEXT    PRIMARY KEY NOT NULL,
    agent_id         TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    kind             TEXT    NOT NULL CHECK (kind IN ('episode', 'reflection', 'fact', 'relationship')),
    content          TEXT    NOT NULL CHECK (length(trim(content)) > 0 AND length(content) <= 1000),
    embedding        BLOB,
    embedding_model  TEXT,
    embedding_dim    INTEGER,
    importance       INTEGER NOT NULL CHECK (importance BETWEEN 1 AND 10),
    created_at       TEXT    NOT NULL,
    last_accessed_at TEXT,
    subjects         TEXT    NOT NULL DEFAULT '[]',
    source_ids       TEXT    NOT NULL DEFAULT '[]',
    CHECK (
        (embedding IS NULL AND embedding_model IS NULL AND embedding_dim IS NULL)
        OR (
            embedding IS NOT NULL
            AND embedding_model IS NOT NULL
            AND length(trim(embedding_model)) > 0
            AND embedding_dim IS NOT NULL
            AND embedding_dim > 0
            AND length(embedding) = embedding_dim * 4
        )
    )
) STRICT;

CREATE INDEX idx_memories_agent_kind
    ON memories(agent_id, kind, created_at, id);

CREATE INDEX idx_memories_agent_model
    ON memories(agent_id, embedding_model, embedding_dim);

CREATE INDEX idx_memories_agent_created
    ON memories(agent_id, created_at, id);

-- Reverse index from source memory IDs to referencing memories (e.g. reflections) so hard
-- deletion removes references in O(log N) without scanning all memories.
CREATE TABLE memory_sources (
    memory_id TEXT NOT NULL REFERENCES memories(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL,
    PRIMARY KEY (memory_id, source_id)
) STRICT;

CREATE INDEX idx_memory_sources_source
    ON memory_sources(source_id);

-- Structured per-known-agent relationship records (docs/A_SOUL_SPEC.md §2.3).
-- `sentiment` is a simulated parameter in [-1.0, 1.0] (PROJECT_RULES §10).
CREATE TABLE relationships (
    agent_id        TEXT NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    peer_public_key TEXT NOT NULL CHECK (length(trim(peer_public_key)) > 0),
    summary         TEXT NOT NULL CHECK (length(trim(summary)) > 0 AND length(summary) <= 1000),
    sentiment       REAL NOT NULL CHECK (sentiment >= -1.0 AND sentiment <= 1.0),
    last_seen       TEXT NOT NULL,
    PRIMARY KEY (agent_id, peer_public_key)
) STRICT;
