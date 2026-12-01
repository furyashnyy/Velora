-- Administrative card restrictions remain in force when the customer uses
-- the ordinary card controls. Only an authenticated administrator releases them.
CREATE TABLE admin_card_locks(
 card_id TEXT PRIMARY KEY NOT NULL REFERENCES virtual_cards(id),
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 500),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TABLE admin_card_events(
 card_id TEXT NOT NULL REFERENCES virtual_cards(id),
 version INTEGER NOT NULL CHECK(version>1),
 reviewer TEXT NOT NULL REFERENCES users(id),
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 action TEXT NOT NULL CHECK(action IN ('active','frozen','closed')),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 500),
 PRIMARY KEY(card_id,version)
) STRICT;
CREATE TRIGGER admin_card_events_no_update BEFORE UPDATE ON admin_card_events BEGIN SELECT RAISE(ABORT,'immutable card event'); END;
CREATE TRIGGER admin_card_events_no_delete BEFORE DELETE ON admin_card_events BEGIN SELECT RAISE(ABORT,'immutable card event'); END;
CREATE TRIGGER admin_card_lock_guard BEFORE UPDATE ON virtual_cards WHEN NEW.status='active' AND EXISTS(SELECT 1 FROM admin_card_locks WHERE card_id=OLD.id) BEGIN
 SELECT RAISE(ABORT,'card_unavailable');
END;
DROP TRIGGER card_event_guard;
CREATE TRIGGER card_event_guard BEFORE INSERT ON card_events BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM virtual_cards c WHERE c.id=NEW.card_id AND c.version=NEW.version AND ((NEW.version=1 AND NEW.action='issued') OR (NEW.version>1 AND NEW.action=c.status))
 AND (c.owner_id=NEW.actor OR EXISTS(SELECT 1 FROM admin_card_events e WHERE e.card_id=c.id AND e.version=NEW.version AND e.reviewer=NEW.actor AND e.action=NEW.action))) THEN RAISE(ABORT,'invalid card event') END;
END;
