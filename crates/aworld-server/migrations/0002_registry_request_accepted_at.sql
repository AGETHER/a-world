ALTER TABLE agent_registry_requests
    ADD COLUMN accepted_at timestamptz NOT NULL DEFAULT now();

CREATE INDEX agent_registry_requests_accepted_at_idx ON agent_registry_requests (accepted_at);
