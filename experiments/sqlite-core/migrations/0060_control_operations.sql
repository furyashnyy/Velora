-- Operational metadata is deliberately separate from the accounting pipeline.
CREATE TABLE control_incidents (
 id TEXT PRIMARY KEY NOT NULL,
 title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 100),
 service TEXT NOT NULL CHECK(length(service) BETWEEN 2 AND 64),
 severity TEXT NOT NULL CHECK(severity IN ('minor','major','critical')),
 details TEXT NOT NULL CHECK(length(details) BETWEEN 3 AND 2000),
 state TEXT NOT NULL DEFAULT 'open' CHECK(state IN ('open','investigating','resolved')),
 created_by TEXT NOT NULL REFERENCES users(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch()),
 resolved_at INTEGER,
 CHECK((state='resolved')=(resolved_at IS NOT NULL))
) STRICT;
CREATE INDEX control_incidents_state_time ON control_incidents(state,updated_at DESC,id);
CREATE TABLE control_support_priorities (
 ticket_id TEXT PRIMARY KEY NOT NULL REFERENCES support_tickets(id),
 priority TEXT NOT NULL CHECK(priority IN ('low','normal','high','urgent')),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TABLE control_runtime_flags (
 name TEXT PRIMARY KEY NOT NULL CHECK(name='mini_full_bank_paused'),
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TRIGGER control_mini_pause_guard BEFORE INSERT ON mini_bank_sessions
WHEN EXISTS(SELECT 1 FROM control_runtime_flags WHERE name='mini_full_bank_paused' AND enabled=1)
BEGIN SELECT RAISE(ABORT,'mini_bank_paused'); END;

CREATE TABLE control_merchant_restrictions (
 merchant_id TEXT PRIMARY KEY NOT NULL REFERENCES merchants(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
-- Keep disputes/refunds/capture of already-authorized funds available; a
-- restriction only blocks new invoices and new authorizations.
CREATE TRIGGER control_merchant_new_payments BEFORE INSERT ON payment_intents
WHEN EXISTS(SELECT 1 FROM payment_terminals t JOIN control_merchant_restrictions r ON r.merchant_id=t.merchant_id WHERE t.id=NEW.terminal_id)
BEGIN SELECT RAISE(ABORT,'merchant_acquiring_paused'); END;
CREATE TRIGGER control_merchant_new_terminals BEFORE INSERT ON payment_terminals
WHEN EXISTS(SELECT 1 FROM control_merchant_restrictions r WHERE r.merchant_id=NEW.merchant_id)
BEGIN SELECT RAISE(ABORT,'merchant_acquiring_paused'); END;
CREATE TRIGGER control_merchant_new_authorizations BEFORE INSERT ON payment_actions
WHEN NEW.action='authorized' AND EXISTS(
 SELECT 1 FROM payment_intents p JOIN payment_terminals t ON t.id=p.terminal_id
 JOIN control_merchant_restrictions r ON r.merchant_id=t.merchant_id WHERE p.id=NEW.payment_id
)
BEGIN SELECT RAISE(ABORT,'merchant_acquiring_paused'); END;

CREATE TABLE control_support_notes (
 id TEXT PRIMARY KEY NOT NULL,
 ticket_id TEXT NOT NULL REFERENCES support_tickets(id),
 author_id TEXT NOT NULL REFERENCES users(id),
 note TEXT NOT NULL CHECK(length(note) BETWEEN 1 AND 1000),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX control_support_notes_ticket ON control_support_notes(ticket_id,created_at,id);
CREATE TRIGGER control_support_note_no_update BEFORE UPDATE ON control_support_notes
BEGIN SELECT RAISE(ABORT,'immutable internal support note'); END;
CREATE TRIGGER control_support_note_no_delete BEFORE DELETE ON control_support_notes
BEGIN SELECT RAISE(ABORT,'immutable internal support note'); END;
