-- Durable inbox for direct messages delivered over A-LINK (docs/protocol/A_LINK_V1.md §5,
-- docs/AGENT_LIFECYCLE.md §2). Private to the device; not part of the soul export; removed
-- with the agent.
--
-- Two separate states:
--   received  - the row exists. It is written before the client confirms `received` to the
--               server, so a confirmed message is never only in memory.
--   processed - `processed_at_us` is set in the same transaction as the step intent that
--               perceived the message. The text is cleared then; the message history keeps it.
-- Unprocessed rows are given to the agent again on its next step, including after a restart.
CREATE TABLE message_inbox (
    envelope_id     TEXT    NOT NULL,
    agent_id        TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    sender          TEXT    NOT NULL,
    text            TEXT    NOT NULL,
    received_at_us  INTEGER NOT NULL,
    processed_at_us INTEGER,
    PRIMARY KEY (envelope_id, agent_id)
) STRICT;

CREATE INDEX idx_message_inbox_pending
    ON message_inbox(agent_id, received_at_us)
    WHERE processed_at_us IS NULL;
