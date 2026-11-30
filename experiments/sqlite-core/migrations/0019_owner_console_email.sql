-- Owner console access codes and email authentication.
CREATE TABLE owner_codes(
  code_hash BLOB PRIMARY KEY NOT NULL CHECK(length(code_hash)=32),
  telegram_id INTEGER NOT NULL CHECK(telegram_id>0),
  expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX owner_codes_expiry ON owner_codes(expires_at);

ALTER TABLE users ADD COLUMN email TEXT;
ALTER TABLE users ADD COLUMN email_verified INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX users_email_unique ON users(email) WHERE email IS NOT NULL;

CREATE TABLE email_codes(
  id TEXT PRIMARY KEY NOT NULL,
  email TEXT NOT NULL,
  purpose TEXT NOT NULL CHECK(purpose IN ('verify','reset')),
  code_hash BLOB NOT NULL CHECK(length(code_hash)=32),
  expires_at INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 10),
  created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX email_codes_lookup ON email_codes(email,purpose,created_at DESC);
CREATE INDEX email_codes_expiry ON email_codes(expires_at);
