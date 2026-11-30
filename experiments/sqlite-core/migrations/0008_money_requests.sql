INSERT INTO settlement_types VALUES('money_request');
CREATE TABLE money_requests(id TEXT PRIMARY KEY NOT NULL,requester TEXT NOT NULL REFERENCES users(id),payer TEXT NOT NULL REFERENCES users(id),source TEXT NOT NULL REFERENCES accounts(id),destination TEXT NOT NULL REFERENCES accounts(id),amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000),note TEXT NOT NULL CHECK(length(note)<=120),status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','paid','declined','cancelled')),created_at INTEGER NOT NULL DEFAULT(unixepoch()),expires_at INTEGER NOT NULL DEFAULT(unixepoch()+604800),closed_at INTEGER,CHECK(requester<>payer),CHECK(source<>destination),CHECK((status='pending')=(closed_at IS NULL))) STRICT;
CREATE INDEX money_requests_payer ON money_requests(payer,created_at DESC);
CREATE INDEX money_requests_requester ON money_requests(requester,created_at DESC);
CREATE TABLE money_request_actions(actor TEXT NOT NULL REFERENCES users(id),idem TEXT NOT NULL,payload TEXT NOT NULL CHECK(json_valid(payload)),response TEXT NOT NULL CHECK(json_valid(response)),PRIMARY KEY(actor,idem)) STRICT;
CREATE TRIGGER money_action_no_update BEFORE UPDATE ON money_request_actions BEGIN SELECT RAISE(ABORT,'immutable request action'); END;
CREATE TRIGGER money_action_no_delete BEFORE DELETE ON money_request_actions BEGIN SELECT RAISE(ABORT,'immutable request action'); END;
CREATE TRIGGER money_request_create_guard BEFORE INSERT ON money_requests BEGIN
 SELECT CASE WHEN NEW.status<>'pending' OR NEW.expires_at<>NEW.created_at+604800 OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.source AND owner_id=NEW.payer AND book='velora' AND currency='SIM:VLR' AND kind='deposit') OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.destination AND owner_id=NEW.requester AND book='velora' AND currency='SIM:VLR' AND kind='deposit') THEN RAISE(ABORT,'invalid money request') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RAISE(ABORT,'license unavailable') END;
 SELECT CASE WHEN (SELECT count(*) FROM money_requests WHERE requester=NEW.requester AND status='pending' AND expires_at>unixepoch())>=20 OR (SELECT count(*) FROM money_requests WHERE payer=NEW.payer AND requester=NEW.requester AND created_at>unixepoch()-86400)>=5 THEN RAISE(ABORT,'request limit') END;
END;
CREATE TRIGGER money_request_payment_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type='money_request' BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM money_requests r WHERE r.id=NEW.id AND r.payer=NEW.actor AND r.status='pending' AND r.expires_at>unixepoch() AND json_array_length(NEW.pairs)=1 AND json_extract(NEW.pairs,'$[0].debit')=r.source AND json_extract(NEW.pairs,'$[0].credit')=r.destination AND json_extract(NEW.pairs,'$[0].amount')=r.amount) THEN RAISE(ABORT,'invalid request payment') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RAISE(ABORT,'license unavailable') END;
END;
CREATE TRIGGER money_request_change_guard BEFORE UPDATE ON money_requests BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.requester<>OLD.requester OR NEW.payer<>OLD.payer OR NEW.source<>OLD.source OR NEW.destination<>OLD.destination OR NEW.amount<>OLD.amount OR NEW.note<>OLD.note OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at OR OLD.status<>'pending' OR NEW.status='pending' OR OLD.expires_at<=unixepoch() THEN RAISE(ABORT,'request final or immutable') END;
 SELECT CASE WHEN (NEW.status='paid')<>EXISTS(SELECT 1 FROM settlement_batches WHERE id=OLD.id AND event_type='money_request') THEN RAISE(ABORT,'request settlement mismatch') END;
END;
CREATE TRIGGER money_request_no_delete BEFORE DELETE ON money_requests BEGIN SELECT RAISE(ABORT,'immutable money request'); END;
DROP VIEW inbox_events;
CREATE VIEW inbox_events AS
 SELECT a.owner_id AS recipient,'ledger:'||j.id||':'||a.id AS event_id,'finance' AS category,j.event_type AS kind,j.created_at,CAST(p.amount AS TEXT) AS amount_minor,j.currency,NULL AS ticket FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id IS NOT NULL
 UNION ALL SELECT t.owner_id,'support:'||m.id,'support','support_reply',m.created_at,NULL,NULL,t.id FROM support_messages m JOIN support_tickets t ON t.id=m.ticket WHERE m.sender_kind='agent'
 UNION ALL SELECT payer,'request:'||id,'request','money_requested',created_at,CAST(amount AS TEXT),'SIM:VLR',NULL FROM money_requests
 UNION ALL SELECT requester,'request-final:'||id,'request','money_request_'||status,closed_at,CAST(amount AS TEXT),'SIM:VLR',NULL FROM money_requests WHERE status IN ('paid','declined')
 UNION ALL SELECT payer,'request-final:'||id,'request','money_request_cancelled',closed_at,CAST(amount AS TEXT),'SIM:VLR',NULL FROM money_requests WHERE status='cancelled';
CREATE VIEW money_request_read AS SELECT r.*,p.username AS payer_name,q.username AS requester_name,CASE WHEN r.status='pending' AND r.expires_at<=unixepoch() THEN 'expired' ELSE r.status END AS visible_status FROM money_requests r JOIN users p ON p.id=r.payer JOIN users q ON q.id=r.requester;
