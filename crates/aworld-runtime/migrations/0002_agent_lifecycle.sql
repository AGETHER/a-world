-- The latest linked event determines state. Deletion drops all linked events
-- and records a terminal event with no agent identifier.
CREATE TABLE agent_lifecycle_events (
    sequence    INTEGER PRIMARY KEY,
    agent_id    TEXT,
    state       TEXT NOT NULL CHECK (state IN ('draft', 'born', 'awake', 'paused', 'asleep', 'retired', 'deleted')),
    occurred_at TEXT NOT NULL,
    reason      TEXT NOT NULL,
    CHECK ((agent_id IS NULL) = (state = 'deleted'))
) STRICT;

CREATE INDEX agent_lifecycle_by_agent ON agent_lifecycle_events (agent_id, sequence);
