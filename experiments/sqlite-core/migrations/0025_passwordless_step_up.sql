CREATE TABLE security_email_challenges (
 token_hash BLOB NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 purpose TEXT NOT NULL CHECK(purpose IN ('mfa_begin','mfa_change','delete','mini_enable')),
 code_hash BLOB NOT NULL CHECK(length(code_hash)=32),
 expires_at INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 5),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 PRIMARY KEY(token_hash,purpose)
) STRICT;
CREATE INDEX security_email_challenges_expiry ON security_email_challenges(expires_at);
