-- Consent is local to this installation and tied to the approved chat destination.
CREATE TABLE fallback_consents (
    agent_id TEXT PRIMARY KEY NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    fingerprint TEXT NOT NULL
) STRICT;
