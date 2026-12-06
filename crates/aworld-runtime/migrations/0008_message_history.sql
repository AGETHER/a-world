-- Local per-agent message history (ROADMAP D15, docs/ARCHITECTURE.md §7, MVP-24).
-- Inbound and outbound `say` and `message`. Private to the device; not part of the soul export;
-- removed with the agent; pruned after the configured retention (default 30 days).
CREATE TABLE message_history (
    id           TEXT    PRIMARY KEY NOT NULL,
    agent_id     TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    direction    TEXT    NOT NULL CHECK (direction IN ('in', 'out')),
    kind         TEXT    NOT NULL CHECK (kind IN ('say', 'message')),
    sender       TEXT    NOT NULL,
    recipient    TEXT,
    location     TEXT,
    text         TEXT    NOT NULL,
    -- Unix time in microseconds, so ordering and retention compare numbers.
    at_us        INTEGER NOT NULL,
    CHECK ((kind = 'message') = (recipient IS NOT NULL))
) STRICT;

CREATE INDEX idx_message_history_agent_at ON message_history(agent_id, at_us DESC, id DESC);
CREATE INDEX idx_message_history_at ON message_history(at_us);
