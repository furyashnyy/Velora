-- Banking tokens use the existing sessions and normal authorization path.
CREATE TABLE mini_bank_sessions (
 token_hash BLOB PRIMARY KEY NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 mini_token_hash BLOB NOT NULL UNIQUE REFERENCES mini_sessions(token_hash) ON DELETE CASCADE
) STRICT;
CREATE TRIGGER mini_bank_owner_guard BEFORE INSERT ON mini_bank_sessions BEGIN
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM sessions s JOIN mini_sessions m ON m.token_hash=NEW.mini_token_hash
  JOIN users u ON u.id=s.user_id JOIN telegram_links l ON l.user_id=u.id
  WHERE s.token_hash=NEW.token_hash AND s.user_id=m.user_id AND s.expires_at<=m.expires_at
  AND s.expires_at>unixepoch() AND u.email_verified=1 AND u.deleted_at IS NULL
 ) THEN RAISE(ABORT,'invalid Mini App bank session') END;
END;
CREATE TRIGGER mini_bank_revoke BEFORE DELETE ON mini_sessions BEGIN
 DELETE FROM sessions WHERE token_hash IN (SELECT token_hash FROM mini_bank_sessions WHERE mini_token_hash=OLD.token_hash);
END;
CREATE TRIGGER mini_bank_email_revoke AFTER UPDATE OF email_verified ON users WHEN NEW.email_verified=0 BEGIN
 DELETE FROM sessions WHERE user_id=NEW.id AND token_hash IN (SELECT token_hash FROM mini_bank_sessions);
END;
