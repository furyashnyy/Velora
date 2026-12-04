-- Record the actual control operator for a canonical virtual-card event.
CREATE TABLE control_card_issuances(
 card_id TEXT PRIMARY KEY NOT NULL REFERENCES virtual_cards(id),
 actor_id TEXT NOT NULL REFERENCES users(id),
 replaces_card_id TEXT UNIQUE REFERENCES virtual_cards(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK(replaces_card_id<>card_id)
) STRICT;
CREATE TRIGGER control_card_issuance_guard BEFORE INSERT ON control_card_issuances BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM virtual_cards c WHERE c.id=NEW.card_id
   AND c.status='active' AND c.version=1 AND c.owner_id<>NEW.actor_id AND (
    NEW.replaces_card_id IS NULL OR EXISTS(
      SELECT 1 FROM virtual_cards old WHERE old.id=NEW.replaces_card_id
      AND old.owner_id=c.owner_id AND old.account_id=c.account_id AND old.status='closed'
      AND old.currency=c.currency AND old.network=c.network AND old.design=c.design
      AND NOT EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=old.id)
      AND EXISTS(SELECT 1 FROM virtual_multicurrency_cards WHERE card_id=old.id)=
          EXISTS(SELECT 1 FROM virtual_multicurrency_cards WHERE card_id=c.id)
   ))) THEN RAISE(ABORT,'invalid control card issuance') END;
END;
CREATE TRIGGER control_card_issuance_no_update BEFORE UPDATE ON control_card_issuances BEGIN SELECT RAISE(ABORT,'immutable card issuance'); END;
CREATE TRIGGER control_card_issuance_no_delete BEFORE DELETE ON control_card_issuances BEGIN SELECT RAISE(ABORT,'immutable card issuance'); END;

DROP TRIGGER card_event_guard;
CREATE TRIGGER card_event_guard BEFORE INSERT ON card_events BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM virtual_cards c WHERE c.id=NEW.card_id AND c.version=NEW.version
 AND ((NEW.version=1 AND NEW.action='issued') OR (NEW.version>1 AND NEW.action=c.status))
 AND (c.owner_id=NEW.actor OR EXISTS(SELECT 1 FROM admin_card_events e
   WHERE e.card_id=c.id AND e.version=NEW.version AND e.reviewer=NEW.actor AND e.action=NEW.action)
 OR (NEW.action='closed' AND EXISTS(SELECT 1 FROM control_card_closures x
   WHERE x.card_id=c.id AND x.version=NEW.version AND x.actor_id=NEW.actor))
 OR (NEW.action='issued' AND EXISTS(SELECT 1 FROM control_card_issuances x
   WHERE x.card_id=c.id AND x.actor_id=NEW.actor)))) THEN RAISE(ABORT,'invalid card event') END;
END;
