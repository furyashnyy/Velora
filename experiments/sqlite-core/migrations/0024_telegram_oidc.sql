CREATE TABLE telegram_oidc_states (
 state_hash BLOB PRIMARY KEY NOT NULL CHECK(length(state_hash)=32),
 verifier TEXT NOT NULL,
 nonce TEXT NOT NULL,
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX telegram_oidc_states_expiry ON telegram_oidc_states(expires_at);
CREATE TABLE telegram_oidc_grants (
 token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32),
 telegram_id INTEGER NOT NULL REFERENCES telegram_links(telegram_id) ON DELETE CASCADE,
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX telegram_oidc_grants_expiry ON telegram_oidc_grants(expires_at);
