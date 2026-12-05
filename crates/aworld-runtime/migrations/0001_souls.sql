-- Souls (docs/A_SOUL_SPEC.md, schema soul.v1).
-- The full soul is stored as JSON in `data`; key fields are duplicated in columns for
-- uniqueness checks and listing.
CREATE TABLE souls (
    agent_id     TEXT    PRIMARY KEY NOT NULL,
    public_key   TEXT    NOT NULL UNIQUE,
    name         TEXT    NOT NULL,
    schema       TEXT    NOT NULL,
    soul_version INTEGER NOT NULL CHECK (soul_version >= 1),
    data         TEXT    NOT NULL,
    created_at   TEXT    NOT NULL,
    updated_at   TEXT    NOT NULL
) STRICT;
