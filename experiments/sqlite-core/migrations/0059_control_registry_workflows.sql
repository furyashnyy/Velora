CREATE TABLE control_currency_requests(
 id TEXT PRIMARY KEY NOT NULL,
 code TEXT NOT NULL CHECK(code GLOB '[A-Z][A-Z][A-Z]'),
 currency_name TEXT NOT NULL CHECK(length(currency_name) BETWEEN 2 AND 64),
 bank_name TEXT NOT NULL CHECK(length(bank_name) BETWEEN 3 AND 80),
 proposer_id TEXT NOT NULL REFERENCES users(id),
 reviewer_id TEXT NOT NULL REFERENCES users(id),
 daily_issue_cap INTEGER NOT NULL CHECK(daily_issue_cap BETWEEN 1 AND 1000000000),
 requester_id TEXT NOT NULL REFERENCES users(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK(proposer_id<>reviewer_id)
) STRICT;
CREATE INDEX control_currency_requests_time ON control_currency_requests(created_at DESC,id);
CREATE TABLE control_currency_decisions(
 request_id TEXT PRIMARY KEY NOT NULL REFERENCES control_currency_requests(id),
 actor_id TEXT NOT NULL REFERENCES users(id),
 decision TEXT NOT NULL CHECK(decision IN ('approve','reject')),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 500),
 charter_currency TEXT REFERENCES currencies(code),
 decided_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK((decision='approve')=(charter_currency IS NOT NULL))
) STRICT;
CREATE TRIGGER control_currency_decision_guard BEFORE INSERT ON control_currency_decisions
BEGIN SELECT CASE WHEN NOT EXISTS (
 SELECT 1 FROM control_currency_requests r JOIN regulator_members m ON m.user_id=NEW.actor_id
 WHERE r.id=NEW.request_id AND r.requester_id<>NEW.actor_id
 AND (NEW.decision='reject' OR (NEW.charter_currency='SIM:'||r.code AND EXISTS(
 SELECT 1 FROM currency_charters c WHERE c.currency=NEW.charter_currency AND c.regulator=NEW.actor_id AND c.idem=r.id)))
) THEN RAISE(ABORT,'invalid charter decision') END; END;
CREATE TRIGGER control_currency_request_no_update BEFORE UPDATE ON control_currency_requests BEGIN SELECT RAISE(ABORT,'immutable charter request'); END;
CREATE TRIGGER control_currency_request_no_delete BEFORE DELETE ON control_currency_requests BEGIN SELECT RAISE(ABORT,'immutable charter request'); END;
CREATE TRIGGER control_currency_decision_no_update BEFORE UPDATE ON control_currency_decisions BEGIN SELECT RAISE(ABORT,'immutable charter decision'); END;
CREATE TRIGGER control_currency_decision_no_delete BEFORE DELETE ON control_currency_decisions BEGIN SELECT RAISE(ABORT,'immutable charter decision'); END;

-- Administrative closure is a versioned card event with the actual admin
-- account as actor. It does not override the customer's freeze or undo a hold.
CREATE TABLE control_card_closures(
 card_id TEXT PRIMARY KEY NOT NULL REFERENCES virtual_cards(id),
 version INTEGER NOT NULL CHECK(version>1),
 actor_id TEXT NOT NULL REFERENCES users(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TRIGGER control_card_closure_no_update BEFORE UPDATE ON control_card_closures BEGIN SELECT RAISE(ABORT,'immutable card closure'); END;
CREATE TRIGGER control_card_closure_no_delete BEFORE DELETE ON control_card_closures BEGIN SELECT RAISE(ABORT,'immutable card closure'); END;
DROP TRIGGER card_event_guard;
CREATE TRIGGER card_event_guard BEFORE INSERT ON card_events BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM virtual_cards c WHERE c.id=NEW.card_id AND c.version=NEW.version
 AND ((NEW.version=1 AND NEW.action='issued') OR (NEW.version>1 AND NEW.action=c.status))
 AND (c.owner_id=NEW.actor OR EXISTS(SELECT 1 FROM admin_card_events e
   WHERE e.card_id=c.id AND e.version=NEW.version AND e.reviewer=NEW.actor AND e.action=NEW.action)
 OR (NEW.action='closed' AND EXISTS(SELECT 1 FROM control_card_closures x
   WHERE x.card_id=c.id AND x.version=NEW.version AND x.actor_id=NEW.actor)))) THEN RAISE(ABORT,'invalid card event') END;
END;
