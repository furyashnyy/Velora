CREATE TABLE terminal_web_sessions (
    token_hash BLOB PRIMARY KEY CHECK (length(token_hash) = 32),
    credential_id TEXT NOT NULL REFERENCES terminal_credentials(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX terminal_web_sessions_expiry ON terminal_web_sessions(expires_at);
