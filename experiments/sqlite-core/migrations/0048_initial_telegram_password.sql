-- Keep outstanding security prompts while allowing a distinct first-password proof.
ALTER TABLE security_email_challenges RENAME TO security_email_challenges_0048_old;
DROP INDEX security_email_challenges_expiry;
CREATE TABLE security_email_challenges (
 token_hash BLOB NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 purpose TEXT NOT NULL CHECK(purpose IN ('mfa_begin','mfa_change','delete','mini_enable','password_set')),
 code_hash BLOB NOT NULL CHECK(length(code_hash)=32),
 expires_at INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 5),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 PRIMARY KEY(token_hash,purpose)
) STRICT;
INSERT INTO security_email_challenges SELECT token_hash,purpose,code_hash,expires_at,attempts,created_at FROM security_email_challenges_0048_old;
DROP TABLE security_email_challenges_0048_old;
CREATE INDEX security_email_challenges_expiry ON security_email_challenges(expires_at);

-- First-password setup keeps previously given Telegram consent, not any session.
-- A later password change or reset still revokes consent as before.
DROP TRIGGER mini_password_changed;
CREATE TRIGGER mini_password_changed AFTER UPDATE OF password_hash ON users WHEN NEW.password_hash<>OLD.password_hash BEGIN
 INSERT INTO mini_access_events(user_id,kind) SELECT NEW.id,'password_reset' WHERE EXISTS(SELECT 1 FROM mini_consents WHERE user_id=NEW.id);
 DELETE FROM mini_sessions WHERE user_id=NEW.id;
 DELETE FROM mini_consents WHERE user_id=NEW.id AND NOT (OLD.telegram_only=1 AND NEW.telegram_only=0);
END;
