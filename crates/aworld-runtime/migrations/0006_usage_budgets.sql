-- Per-agent token usage and call budget counters (docs/PRODUCT_SPEC.md,
-- docs/AGENT_LIFECYCLE.md §1/§3/§5, PROJECT_RULES §7, MVP-18).
--
-- Counters are persisted in SQLite so app restarts cannot reset an active hourly
-- budget window or lose daily token totals.
--
-- Counting semantics:
-- - `chat_calls`: chat completion (`LlmProvider::complete`) invocations (think,
--   parse-error retries, reflections, and MVP-19 fallback calls), enforced against
--   `Budgets::calls_per_hour`.
-- - `embed_calls`: embedding (`LlmProvider::embed`) invocations, tracked separately
--   and not counted against `calls_per_hour`.
-- - Hourly windows are UTC clock hours (`YYYY-MM-DDTHH:00:00Z`).
-- - Daily counters use UTC calendar days (`YYYY-MM-DD`).

CREATE TABLE agent_usage_hourly (
    agent_id      TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    hour_start    TEXT    NOT NULL,
    chat_calls    INTEGER NOT NULL DEFAULT 0 CHECK (chat_calls >= 0),
    embed_calls   INTEGER NOT NULL DEFAULT 0 CHECK (embed_calls >= 0),
    input_tokens  INTEGER NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens INTEGER NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    PRIMARY KEY (agent_id, hour_start)
) STRICT;

CREATE TABLE agent_usage_daily (
    agent_id          TEXT    NOT NULL REFERENCES souls(agent_id) ON DELETE CASCADE,
    day               TEXT    NOT NULL,
    steps             INTEGER NOT NULL DEFAULT 0 CHECK (steps >= 0),
    chat_calls        INTEGER NOT NULL DEFAULT 0 CHECK (chat_calls >= 0),
    embed_calls       INTEGER NOT NULL DEFAULT 0 CHECK (embed_calls >= 0),
    input_tokens      INTEGER NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens     INTEGER NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    step_input_tokens INTEGER NOT NULL DEFAULT 0 CHECK (step_input_tokens >= 0),
    step_output_tokens INTEGER NOT NULL DEFAULT 0 CHECK (step_output_tokens >= 0),
    PRIMARY KEY (agent_id, day)
) STRICT;
