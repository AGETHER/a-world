CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    login_hash BLOB NOT NULL UNIQUE
);

CREATE TABLE workspaces (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    name TEXT NOT NULL,
    UNIQUE (id, account_id)
);

CREATE INDEX workspaces_account ON workspaces(account_id);

CREATE TABLE sessions (
    token_hash BLOB PRIMARY KEY,
    account_id TEXT NOT NULL REFERENCES accounts(id),
    expires_at INTEGER NOT NULL,
    workspace_id TEXT,
    FOREIGN KEY (workspace_id, account_id) REFERENCES workspaces(id, account_id)
);

CREATE INDEX sessions_expiry ON sessions(expires_at);
