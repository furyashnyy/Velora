-- Authentication state, scoped keys and support. All writes serialize with writer_gate.
CREATE TABLE mfa_factors(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),id TEXT UNIQUE NOT NULL,sealed BLOB NOT NULL CHECK(length(sealed)=48),last_counter INTEGER NOT NULL CHECK(last_counter>=0),enabled_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TABLE mfa_pending(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),id TEXT UNIQUE NOT NULL,token_hash BLOB NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,sealed BLOB NOT NULL CHECK(length(sealed)=48),expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE mfa_recovery(factor_id TEXT NOT NULL REFERENCES mfa_factors(id) ON DELETE CASCADE,digest BLOB NOT NULL CHECK(length(digest)=32),PRIMARY KEY(factor_id,digest)) STRICT;
CREATE TABLE mfa_events(seq INTEGER PRIMARY KEY,user_id TEXT NOT NULL REFERENCES users(id),kind TEXT NOT NULL CHECK(kind IN ('enabled','disabled','recovery_used','recovery_rotated')),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE INDEX mfa_event_user ON mfa_events(user_id,created_at DESC,seq DESC);
CREATE INDEX mfa_pending_expiry ON mfa_pending(expires_at);
CREATE TABLE developer_keys(id TEXT PRIMARY KEY NOT NULL,user_id TEXT NOT NULL REFERENCES users(id),label TEXT NOT NULL CHECK(length(label) BETWEEN 1 AND 48),scope TEXT NOT NULL CHECK(scope IN ('accounts:read','history:read')),token_hash BLOB NOT NULL UNIQUE CHECK(length(token_hash)=32),created_at INTEGER NOT NULL DEFAULT(unixepoch()),expires_at INTEGER NOT NULL,revoked_at INTEGER,CHECK(expires_at>created_at)) STRICT;
CREATE INDEX developer_keys_user ON developer_keys(user_id,created_at DESC);
CREATE TRIGGER developer_cap BEFORE INSERT ON developer_keys BEGIN
 SELECT CASE WHEN NEW.expires_at<=unixepoch() OR NEW.expires_at>unixepoch()+2592000 OR NEW.revoked_at IS NOT NULL THEN RAISE(ABORT,'invalid key lifetime') END;
 SELECT CASE WHEN (SELECT count(*) FROM developer_keys WHERE user_id=NEW.user_id AND revoked_at IS NULL AND expires_at>unixepoch())>=5 THEN RAISE(ABORT,'developer_key_limit') END;
END;
CREATE TRIGGER password_changed AFTER UPDATE OF password_hash ON users WHEN OLD.password_hash<>NEW.password_hash BEGIN
 DELETE FROM sessions WHERE user_id=NEW.id;
 UPDATE developer_keys SET revoked_at=unixepoch() WHERE user_id=NEW.id AND revoked_at IS NULL;
END;
CREATE TABLE support_agents(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id)) STRICT;
CREATE TABLE support_tickets(id TEXT PRIMARY KEY NOT NULL,owner_id TEXT NOT NULL REFERENCES users(id),agent_id TEXT REFERENCES users(id),subject TEXT NOT NULL CHECK(length(subject) BETWEEN 3 AND 100),status TEXT NOT NULL CHECK(status IN ('open','closed')),created_at INTEGER NOT NULL DEFAULT(unixepoch()),updated_at INTEGER NOT NULL DEFAULT(unixepoch()),CHECK(agent_id IS NULL OR agent_id<>owner_id)) STRICT;
CREATE INDEX support_owner ON support_tickets(owner_id,updated_at DESC);
CREATE INDEX support_queue ON support_tickets(created_at) WHERE status='open' AND agent_id IS NULL;
CREATE TABLE support_messages(id TEXT PRIMARY KEY NOT NULL,ticket TEXT NOT NULL REFERENCES support_tickets(id),sender TEXT NOT NULL REFERENCES users(id),sender_kind TEXT NOT NULL CHECK(sender_kind IN ('customer','agent')),body TEXT NOT NULL CHECK(length(body) BETWEEN 1 AND 2000),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE INDEX support_messages_ticket ON support_messages(ticket,created_at,id);
CREATE TABLE support_requests(actor TEXT NOT NULL REFERENCES users(id),idem TEXT NOT NULL,payload TEXT NOT NULL CHECK(json_valid(payload)),response TEXT NOT NULL CHECK(json_valid(response)),PRIMARY KEY(actor,idem)) STRICT;
CREATE TRIGGER support_message_no_update BEFORE UPDATE ON support_messages BEGIN SELECT RAISE(ABORT,'immutable support message'); END;
CREATE TRIGGER support_message_no_delete BEFORE DELETE ON support_messages BEGIN SELECT RAISE(ABORT,'immutable support message'); END;
CREATE TRIGGER support_ticket_cap BEFORE INSERT ON support_tickets WHEN NEW.status='open' BEGIN SELECT CASE WHEN (SELECT count(*) FROM support_tickets WHERE owner_id=NEW.owner_id AND status='open')>=10 THEN RAISE(ABORT,'support_limit') END; END;
CREATE TRIGGER support_message_guard BEFORE INSERT ON support_messages BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=NEW.ticket AND t.status='open' AND ((NEW.sender_kind='customer' AND t.owner_id=NEW.sender) OR (NEW.sender_kind='agent' AND t.agent_id=NEW.sender AND EXISTS(SELECT 1 FROM support_agents WHERE user_id=NEW.sender)))) THEN RAISE(ABORT,'support_not_found') END;
 SELECT CASE WHEN (SELECT count(*) FROM support_messages WHERE ticket=NEW.ticket)>=200 THEN RAISE(ABORT,'support_limit') END;
END;
