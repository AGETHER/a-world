-- Re-key local message history by (envelope id, agent, direction).
-- One envelope can belong to two local agents of the same app (the sender's outbound row and
-- the recipient's inbound row); keying by envelope ID alone allowed only one of them.
-- Every existing row is copied unchanged: the old key is unique, so it is also unique under
-- the wider key.
CREATE TABLE message_history_v2 (
    id           TEXT    NOT NULL,
    agent_id     TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    direction    TEXT    NOT NULL CHECK (direction IN ('in', 'out')),
    kind         TEXT    NOT NULL CHECK (kind IN ('say', 'message')),
    sender       TEXT    NOT NULL,
    recipient    TEXT,
    location     TEXT,
    text         TEXT    NOT NULL,
    -- Unix time in microseconds, so ordering and retention compare numbers.
    at_us        INTEGER NOT NULL,
    PRIMARY KEY (id, agent_id, direction),
    CHECK ((kind = 'message') = (recipient IS NOT NULL))
) STRICT;

INSERT INTO message_history_v2
    (id, agent_id, direction, kind, sender, recipient, location, text, at_us)
SELECT id, agent_id, direction, kind, sender, recipient, location, text, at_us
FROM message_history;

DROP INDEX idx_message_history_agent_at;
DROP INDEX idx_message_history_at;
DROP TABLE message_history;
ALTER TABLE message_history_v2 RENAME TO message_history;

CREATE INDEX idx_message_history_agent_at ON message_history(agent_id, at_us DESC, id DESC);
CREATE INDEX idx_message_history_at ON message_history(at_us);
