-- Preserve existing account, session and email data; extend only the permitted lifetime.
ALTER TABLE users ADD COLUMN telegram_only INTEGER NOT NULL DEFAULT 0 CHECK(telegram_only IN (0,1));

DROP TRIGGER session_cap;
CREATE TRIGGER session_cap BEFORE INSERT ON sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+2592000 THEN RAISE(ABORT,'invalid session lifetime') END;
 DELETE FROM sessions WHERE token_hash IN (SELECT s.token_hash FROM sessions s JOIN session_metadata m ON m.token_hash=s.token_hash WHERE s.user_id=NEW.user_id AND s.expires_at>unixepoch() ORDER BY m.created_at DESC,m.seq DESC LIMIT -1 OFFSET 9);
END;

DROP TRIGGER mini_session_cap;
CREATE TRIGGER mini_session_cap BEFORE INSERT ON mini_sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+2592000 THEN RAISE(ABORT,'invalid mini lifetime') END;
 DELETE FROM mini_sessions WHERE user_id=NEW.user_id AND expires_at<=unixepoch();
 DELETE FROM mini_sessions WHERE token_hash IN (SELECT m.token_hash FROM mini_sessions m JOIN mini_session_sequence s ON s.token_hash=m.token_hash WHERE m.user_id=NEW.user_id ORDER BY m.created_at DESC,s.seq DESC LIMIT -1 OFFSET 2);
END;

-- The original two purposes shared a verification code between web and Mini App.
-- New attachment codes have a distinct purpose; existing codes remain intact.
ALTER TABLE email_codes RENAME TO email_codes_old;
DROP INDEX email_codes_lookup;
DROP INDEX email_codes_expiry;
CREATE TABLE email_codes(
 id TEXT PRIMARY KEY NOT NULL,
 email TEXT NOT NULL,
 purpose TEXT NOT NULL CHECK(purpose IN ('verify','reset','attach')),
 code_hash BLOB NOT NULL CHECK(length(code_hash)=32),
 expires_at INTEGER NOT NULL,
 attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 10),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
INSERT INTO email_codes SELECT id,email,purpose,code_hash,expires_at,attempts,created_at FROM email_codes_old;
DROP TABLE email_codes_old;
CREATE INDEX email_codes_lookup ON email_codes(email,purpose,created_at DESC);
CREATE INDEX email_codes_expiry ON email_codes(expires_at);

-- Previously issued website admin credentials must not survive the channel change.
DELETE FROM owner_codes;
DELETE FROM owner_sessions;
