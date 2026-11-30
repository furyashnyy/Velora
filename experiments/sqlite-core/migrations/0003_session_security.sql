-- Public session IDs are separate from secret token hashes. Preserve existing tokens.
CREATE TABLE session_metadata (
 seq INTEGER PRIMARY KEY AUTOINCREMENT, token_hash BLOB UNIQUE NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 id TEXT UNIQUE NOT NULL, created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE session_events (
 seq INTEGER PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id), session_id TEXT NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('login','ended')), created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX session_events_user_time ON session_events(user_id,created_at DESC,seq DESC);
CREATE INDEX sessions_user_expiry ON sessions(user_id,expires_at);
INSERT INTO session_metadata(token_hash,id,created_at) SELECT token_hash, lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),expires_at-3600 FROM sessions;
CREATE TRIGGER session_insert_meta AFTER INSERT ON sessions BEGIN
 INSERT INTO session_metadata(token_hash,id,created_at) VALUES(NEW.token_hash,lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),unixepoch());
 INSERT INTO session_events(user_id,session_id,kind) SELECT NEW.user_id,id,'login' FROM session_metadata WHERE token_hash=NEW.token_hash;
END;
CREATE TRIGGER session_end_event BEFORE DELETE ON sessions WHEN OLD.expires_at>unixepoch() BEGIN
 INSERT INTO session_events(user_id,session_id,kind) SELECT OLD.user_id,id,'ended' FROM session_metadata WHERE token_hash=OLD.token_hash;
END;
CREATE TRIGGER session_cap BEFORE INSERT ON sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+3600 THEN RAISE(ABORT,'invalid session lifetime') END;
 DELETE FROM sessions WHERE token_hash IN (SELECT s.token_hash FROM sessions s JOIN session_metadata m ON m.token_hash=s.token_hash WHERE s.user_id=NEW.user_id AND s.expires_at>unixepoch() ORDER BY m.created_at DESC,m.seq DESC LIMIT -1 OFFSET 9);
END;
CREATE TABLE auth_attempts(bucket TEXT PRIMARY KEY NOT NULL CHECK(length(bucket) BETWEEN 1 AND 128),window_start INTEGER NOT NULL,attempts INTEGER NOT NULL CHECK(attempts BETWEEN 1 AND 1000000)) STRICT;
