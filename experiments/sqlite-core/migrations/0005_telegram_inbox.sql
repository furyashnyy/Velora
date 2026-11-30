CREATE VIEW inbox_events AS
 SELECT a.owner_id AS recipient,'ledger:'||j.id||':'||a.id AS event_id,'finance' AS category,j.event_type AS kind,j.created_at,CAST(p.amount AS TEXT) AS amount_minor,j.currency,NULL AS ticket
 FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id IS NOT NULL
 UNION ALL SELECT t.owner_id,'support:'||m.id,'support','support_reply',m.created_at,NULL,NULL,t.id FROM support_messages m JOIN support_tickets t ON t.id=m.ticket WHERE m.sender_kind='agent';
CREATE TABLE inbox_read(recipient TEXT NOT NULL REFERENCES users(id),event_id TEXT NOT NULL CHECK(length(event_id)<=100),read_at INTEGER NOT NULL DEFAULT(unixepoch()),PRIMARY KEY(recipient,event_id)) STRICT;
CREATE TABLE telegram_links(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),telegram_id INTEGER UNIQUE NOT NULL CHECK(telegram_id>0),linked_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TABLE telegram_challenges(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),token_hash BLOB UNIQUE NOT NULL CHECK(length(token_hash)=32),expires_at INTEGER NOT NULL,claimed_id INTEGER CHECK(claimed_id>0)) STRICT;
CREATE TABLE telegram_link_events(seq INTEGER PRIMARY KEY,user_id TEXT NOT NULL REFERENCES users(id),event TEXT NOT NULL CHECK(event IN ('linked','unlinked')),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TRIGGER telegram_events_no_update BEFORE UPDATE ON telegram_link_events BEGIN SELECT RAISE(ABORT,'immutable telegram event'); END;
CREATE TRIGGER telegram_events_no_delete BEFORE DELETE ON telegram_link_events BEGIN SELECT RAISE(ABORT,'immutable telegram event'); END;
CREATE TABLE mini_consents(user_id TEXT PRIMARY KEY NOT NULL REFERENCES telegram_links(user_id) ON DELETE CASCADE,enabled_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TABLE mini_proofs(proof_hash BLOB PRIMARY KEY NOT NULL CHECK(length(proof_hash)=32),expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE mini_sessions(token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32),user_id TEXT NOT NULL REFERENCES mini_consents(user_id) ON DELETE CASCADE,created_at INTEGER NOT NULL DEFAULT(unixepoch()),expires_at INTEGER NOT NULL) STRICT;
CREATE INDEX mini_sessions_user ON mini_sessions(user_id,created_at);
CREATE INDEX mini_proofs_expiry ON mini_proofs(expires_at);
CREATE TABLE mini_access_events(seq INTEGER PRIMARY KEY,user_id TEXT NOT NULL REFERENCES users(id),kind TEXT NOT NULL CHECK(kind IN ('enabled','disabled','revoked','exchanged','logout','password_reset','unlinked')),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE INDEX mini_events_user ON mini_access_events(user_id,created_at DESC,seq DESC);
CREATE TRIGGER mini_unlink_event AFTER DELETE ON telegram_links BEGIN INSERT INTO mini_access_events(user_id,kind) VALUES(OLD.user_id,'unlinked'); END;
CREATE TRIGGER mini_password_changed AFTER UPDATE OF password_hash ON users WHEN NEW.password_hash<>OLD.password_hash BEGIN
 INSERT INTO mini_access_events(user_id,kind) SELECT NEW.id,'password_reset' WHERE EXISTS(SELECT 1 FROM mini_consents WHERE user_id=NEW.id);
 DELETE FROM mini_consents WHERE user_id=NEW.id;
END;
CREATE TRIGGER mini_session_cap BEFORE INSERT ON mini_sessions BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+900 THEN RAISE(ABORT,'invalid mini lifetime') END;
 DELETE FROM mini_sessions WHERE user_id=NEW.user_id AND expires_at<=unixepoch();
 DELETE FROM mini_sessions WHERE token_hash IN (SELECT token_hash FROM mini_sessions WHERE user_id=NEW.user_id ORDER BY created_at DESC,token_hash DESC LIMIT -1 OFFSET 2);
END;
