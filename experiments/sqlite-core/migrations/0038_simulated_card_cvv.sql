-- A deployment-local secret, not a stored card verification code.
CREATE TABLE virtual_card_secrets (
  key_id TEXT PRIMARY KEY CHECK(key_id = 'cvv-v1'),
  secret BLOB NOT NULL CHECK(typeof(secret) = 'blob' AND length(secret) = 32)
) STRICT;

CREATE TABLE virtual_card_reveal_challenges (
  id TEXT PRIMARY KEY,
  token_hash BLOB NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  card_id TEXT NOT NULL REFERENCES virtual_cards(id) ON DELETE CASCADE,
  method TEXT NOT NULL CHECK(method IN ('password','totp','email')),
  mail_hash BLOB CHECK((method = 'email' AND typeof(mail_hash) = 'blob' AND length(mail_hash) = 32)
    OR (method <> 'email' AND mail_hash IS NULL)),
  attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 5),
  created_at INTEGER NOT NULL DEFAULT(unixepoch()),
  expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX virtual_card_reveal_expiry ON virtual_card_reveal_challenges(expires_at);
CREATE INDEX virtual_card_reveal_owner ON virtual_card_reveal_challenges(user_id, method, created_at);
