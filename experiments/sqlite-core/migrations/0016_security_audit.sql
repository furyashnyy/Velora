-- Preserve the legacy password-change audit event and all prior session events.
DROP TRIGGER session_insert_meta;
DROP TRIGGER session_end_event;
ALTER TABLE session_events RENAME TO session_events_v15;
CREATE TABLE session_events (
 seq INTEGER PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id), session_id TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('login','ended','password_changed')), created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;

INSERT INTO session_events(seq,user_id,session_id,kind,created_at) SELECT seq,user_id,session_id,kind,created_at FROM session_events_v15;
DROP TABLE session_events_v15;
CREATE INDEX session_events_user_time ON session_events(user_id,created_at DESC,seq DESC);
CREATE TRIGGER session_insert_meta AFTER INSERT ON sessions BEGIN
 INSERT INTO session_metadata(token_hash,id,created_at) VALUES(NEW.token_hash,lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),unixepoch());
 INSERT INTO session_events(user_id,session_id,kind) SELECT NEW.user_id,id,'login' FROM session_metadata WHERE token_hash=NEW.token_hash;
END;
CREATE TRIGGER session_end_event BEFORE DELETE ON sessions WHEN OLD.expires_at>unixepoch() BEGIN
 INSERT INTO session_events(user_id,session_id,kind) SELECT OLD.user_id,id,'ended' FROM session_metadata WHERE token_hash=OLD.token_hash;
END;
-- Stable insertion order for same-second messages and short-lived Mini sessions.
-- Existing rows are assigned order from the current rowids; no historical precision is invented.
CREATE TABLE support_message_sequence(seq INTEGER PRIMARY KEY AUTOINCREMENT, message TEXT NOT NULL UNIQUE REFERENCES support_messages(id)) STRICT;
INSERT INTO support_message_sequence(message) SELECT id FROM support_messages ORDER BY rowid;
CREATE TRIGGER support_message_sequence_insert AFTER INSERT ON support_messages BEGIN
 INSERT INTO support_message_sequence(message) VALUES(NEW.id);
END;
CREATE TABLE mini_session_sequence(seq INTEGER PRIMARY KEY AUTOINCREMENT, token_hash BLOB NOT NULL UNIQUE REFERENCES mini_sessions(token_hash) ON DELETE CASCADE) STRICT;
INSERT INTO mini_session_sequence(token_hash) SELECT token_hash FROM mini_sessions ORDER BY rowid;
CREATE TRIGGER mini_session_sequence_insert AFTER INSERT ON mini_sessions BEGIN
 INSERT INTO mini_session_sequence(token_hash) VALUES(NEW.token_hash);
END;
DROP TRIGGER mini_session_cap;
CREATE TRIGGER mini_session_cap BEFORE INSERT ON mini_sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+900 THEN RAISE(ABORT,'invalid mini lifetime') END;
 DELETE FROM mini_sessions WHERE user_id=NEW.user_id AND expires_at<=unixepoch();
 DELETE FROM mini_sessions WHERE token_hash IN (SELECT m.token_hash FROM mini_sessions m JOIN mini_session_sequence s ON s.token_hash=m.token_hash WHERE m.user_id=NEW.user_id ORDER BY m.created_at DESC,s.seq DESC LIMIT -1 OFFSET 2);
END;
