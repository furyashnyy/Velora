-- Optional Telegram-owner sign-in bridge; never verifies an email or resets a password.
CREATE TABLE owner_recovery_codes(
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),
 owner_session BLOB NOT NULL REFERENCES owner_sessions(token_hash) ON DELETE CASCADE,
 email TEXT NOT NULL,
 linked_at INTEGER NOT NULL,
 credential_hash BLOB NOT NULL CHECK(length(credential_hash)=32),
 code_hash BLOB NOT NULL UNIQUE CHECK(length(code_hash)=32),
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX owner_recovery_owner ON owner_recovery_codes(owner_session);

CREATE TABLE owner_recovery_events(
 seq INTEGER PRIMARY KEY,
 owner_id INTEGER NOT NULL CHECK(owner_id>0),
 user_id TEXT NOT NULL REFERENCES users(id),
 action TEXT NOT NULL CHECK(action IN ('owner_recovery_issued','owner_recovery_used')),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX owner_recovery_events_time ON owner_recovery_events(created_at);
