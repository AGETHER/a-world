-- Public realm event log (docs/ARCHITECTURE.md §7, MVP-24). Public data only: direct message
-- bodies are never stored. Rows older than the retention setting are deleted.
CREATE TABLE realm_event_log (
    seq bigserial PRIMARY KEY,
    kind text NOT NULL CHECK (kind IN ('moved', 'said', 'messaged', 'arrived', 'left')),
    agent text NOT NULL,
    location text,
    from_location text,
    recipient text,
    text text,
    at timestamptz NOT NULL
);

CREATE INDEX realm_event_log_location_idx ON realm_event_log (location, seq);
CREATE INDEX realm_event_log_from_location_idx ON realm_event_log (from_location, seq);
CREATE INDEX realm_event_log_at_idx ON realm_event_log (at);
