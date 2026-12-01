-- Sandbox only: no references or triggers to accounts, cards or the ledger.
CREATE TABLE pay_test_sessions (
 id TEXT PRIMARY KEY NOT NULL,
 idem TEXT NOT NULL UNIQUE,
 amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 description TEXT NOT NULL CHECK(length(description) BETWEEN 1 AND 120),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','captured','declined')),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 expires_at INTEGER NOT NULL DEFAULT(unixepoch()+900),
 CHECK(expires_at>created_at)
) STRICT;
CREATE INDEX pay_test_sessions_expiry ON pay_test_sessions(expires_at);
