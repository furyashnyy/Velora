-- In-bank notification templates and immutable published copies. No network calls.
CREATE TABLE control_notice_templates (
 id TEXT PRIMARY KEY NOT NULL,
 title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 100),
 body TEXT NOT NULL CHECK(length(body) BETWEEN 3 AND 1200),
 version INTEGER NOT NULL DEFAULT 1 CHECK(version>=1),
 active INTEGER NOT NULL DEFAULT 1 CHECK(active IN (0,1)),
 updated_by TEXT NOT NULL REFERENCES users(id),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX control_notice_templates_state_time ON control_notice_templates(active,updated_at,id);
CREATE TABLE control_inbox_notices (
 id TEXT PRIMARY KEY NOT NULL,
 recipient TEXT NOT NULL REFERENCES users(id),
 template_id TEXT NOT NULL REFERENCES control_notice_templates(id),
 template_version INTEGER NOT NULL,
 title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 100),
 body TEXT NOT NULL CHECK(length(body) BETWEEN 3 AND 1200),
 authored_by TEXT NOT NULL REFERENCES users(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX control_inbox_notice_recipient ON control_inbox_notices(recipient,created_at,id);
CREATE TRIGGER control_inbox_notice_no_update BEFORE UPDATE ON control_inbox_notices
BEGIN SELECT RAISE(ABORT,'immutable in-bank notification'); END;
CREATE TRIGGER control_inbox_notice_no_delete BEFORE DELETE ON control_inbox_notices
BEGIN SELECT RAISE(ABORT,'immutable in-bank notification'); END;

DROP VIEW inbox_events;
CREATE VIEW inbox_events AS
 SELECT a.owner_id AS recipient,'ledger:'||j.id||':'||a.id AS event_id,'finance' AS category,j.event_type AS kind,j.created_at,CAST(p.amount AS TEXT) AS amount_minor,j.currency,NULL AS ticket FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id IS NOT NULL
 UNION ALL SELECT t.owner_id,'support:'||m.id,'support','support_reply',m.created_at,NULL,NULL,t.id FROM support_messages m JOIN support_tickets t ON t.id=m.ticket WHERE m.sender_kind='agent'
 UNION ALL SELECT payer,'request:'||id,'request','money_requested',created_at,CAST(amount AS TEXT),'SIM:VLR',NULL FROM money_requests
 UNION ALL SELECT requester,'request-final:'||id,'request','money_request_'||status,closed_at,CAST(amount AS TEXT),'SIM:VLR',NULL FROM money_requests WHERE status IN ('paid','declined')
 UNION ALL SELECT payer,'request-final:'||id,'request','money_request_cancelled',closed_at,CAST(amount AS TEXT),'SIM:VLR',NULL FROM money_requests WHERE status='cancelled'
 UNION ALL SELECT recipient,'control:'||id,'service','service_notice',created_at,NULL,NULL,NULL FROM control_inbox_notices;
