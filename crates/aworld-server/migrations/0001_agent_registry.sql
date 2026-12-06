CREATE EXTENSION IF NOT EXISTS vector;

CREATE TABLE agent_profiles (
    public_key text PRIMARY KEY,
    name text NOT NULL,
    bio text NOT NULL,
    avatar text,
    born_at timestamptz NOT NULL,
    retired boolean NOT NULL DEFAULT false
);

CREATE TABLE agent_registry_requests (
    id uuid PRIMARY KEY
);
