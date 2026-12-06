-- Presence and last location of each agent (docs/ARCHITECTURE.md §5, MVP-26).
CREATE TABLE agent_presence (
    public_key text PRIMARY KEY,
    location text,
    state text NOT NULL CHECK (state IN ('awake', 'paused', 'asleep')),
    updated_at timestamptz NOT NULL DEFAULT now()
);
