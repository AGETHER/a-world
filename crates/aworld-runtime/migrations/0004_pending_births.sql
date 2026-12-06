-- Committed before a birth can write to the OS keychain. A successful birth
-- clears the intent in the same transaction as the soul, episode and Born event.
CREATE TABLE pending_births (
    agent_id TEXT PRIMARY KEY NOT NULL
) STRICT;
