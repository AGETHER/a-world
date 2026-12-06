-- Per-step execution traces for observability and the trace inspector
-- (docs/AGENT_LIFECYCLE.md §2, docs/SECURITY.md §3/§6, MVP-17).
-- Full prompt text is kept only for the most recent N steps per agent (default 200);
-- older rows retain `prompt_hash` with `prompt` cleared to NULL.
CREATE TABLE step_traces (
    agent_id      TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    step_id       INTEGER NOT NULL CHECK (step_id >= 1),
    tick          INTEGER NOT NULL CHECK (tick >= 0),
    perception    TEXT    NOT NULL,
    recalled_ids  TEXT    NOT NULL DEFAULT '[]',
    prompt_hash   TEXT    NOT NULL,
    prompt        TEXT,
    raw_output    TEXT,
    action        TEXT    NOT NULL,
    result        TEXT    NOT NULL,
    input_tokens  INTEGER NOT NULL CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL CHECK (output_tokens >= 0),
    latency_ms    INTEGER NOT NULL CHECK (latency_ms >= 0),
    provider      TEXT    NOT NULL,
    created_at    TEXT    NOT NULL,
    PRIMARY KEY (agent_id, step_id)
) STRICT;

CREATE INDEX idx_step_traces_agent_created
    ON step_traces(agent_id, created_at DESC, step_id DESC);
