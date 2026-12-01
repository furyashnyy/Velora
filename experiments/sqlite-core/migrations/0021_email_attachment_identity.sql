-- Pending addresses are not reserved on users until ownership is proven.
CREATE TABLE mini_email_challenges (
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),
 email TEXT NOT NULL,
 code_hash BLOB NOT NULL CHECK(length(code_hash)=32),
 expires_at INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 5),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX mini_email_challenges_expiry ON mini_email_challenges(expires_at);
CREATE TRIGGER mini_email_unlink_cleanup AFTER DELETE ON telegram_links BEGIN
 DELETE FROM mini_email_challenges WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER mini_email_verified_cleanup AFTER UPDATE OF email_verified ON users WHEN NEW.email_verified=1 BEGIN
 DELETE FROM mini_email_challenges WHERE user_id=NEW.id;
END;
-- Legacy attachment codes were not identity-bound. Invalidate those proofs only.
DELETE FROM email_codes WHERE purpose='attach';
