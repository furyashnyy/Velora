-- An invoice still expires for first-time authorization after fifteen minutes.
-- A configured hold gets its own deadline only when authorization commits.
ALTER TABLE payment_intents ADD COLUMN authorization_hold_seconds INTEGER CHECK(authorization_hold_seconds BETWEEN 60 AND 3600);
ALTER TABLE payment_intents ADD COLUMN verification_only INTEGER NOT NULL DEFAULT 0
  CHECK(verification_only=0 OR (verification_only=1 AND authorization_hold_seconds IS NOT NULL));
ALTER TABLE payment_intents ADD COLUMN hold_expires_at INTEGER;
DROP INDEX payment_intents_expiry;
CREATE INDEX payment_intents_expiry ON payment_intents(COALESCE(hold_expires_at,expires_at),id)
  WHERE status IN ('pending','authorized');

DROP TRIGGER payment_create_guard;
CREATE TRIGGER payment_create_guard BEFORE INSERT ON payment_intents BEGIN
 SELECT CASE WHEN NEW.status<>'pending' OR NEW.buyer IS NOT NULL OR NEW.hold_expires_at IS NOT NULL OR NEW.last_event IS NOT NULL OR NEW.expires_at<>NEW.created_at+900 OR NEW.changed_at<>NEW.created_at THEN RAISE(ABORT,'invalid payment creation') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
END;

DROP TRIGGER payment_action_guard;
CREATE TRIGGER payment_action_guard BEFORE INSERT ON payment_actions BEGIN
 SELECT CASE WHEN NEW.action='authorized' AND NEW.created_at<>unixepoch() THEN RAISE(ABORT,'invalid authorization time') END;
 SELECT CASE WHEN NEW.action='created' AND NOT EXISTS(SELECT 1 FROM payment_context p WHERE p.id=NEW.payment_id AND p.status='pending' AND p.last_event IS NULL AND p.merchant_owner=NEW.actor AND NEW.id=p.id) THEN RAISE(ABORT,'invalid creation event') END;
 SELECT CASE WHEN NEW.action='authorized' AND NOT EXISTS(SELECT 1 FROM payment_context p JOIN virtual_cards vc ON vc.id=NEW.card_id JOIN accounts a ON a.id=vc.account_id WHERE p.id=NEW.payment_id AND p.status='pending' AND p.expires_at>unixepoch() AND p.amount=NEW.expected_amount AND vc.owner_id=NEW.actor AND vc.status='active' AND vc.expires_at>unixepoch() AND a.owner_id=NEW.actor AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR') THEN RAISE(ABORT,'payment or card unavailable') END;
 SELECT CASE WHEN NEW.action='authorized' AND (SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind IN ('acquiring','card_issuance') AND status='active')<>2 THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN NEW.action='captured' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='authorized' AND verification_only=0 AND COALESCE(hold_expires_at,expires_at)>unixepoch() AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'capture unavailable') END;
 SELECT CASE WHEN NEW.action='refunded' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='captured' AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'refund unavailable') END;
 SELECT CASE WHEN NEW.action='cancelled' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND (merchant_owner=NEW.actor OR buyer=NEW.actor)) THEN RAISE(ABORT,'cancel unavailable') END;
 SELECT CASE WHEN NEW.action='expired' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND COALESCE(hold_expires_at,expires_at)<=unixepoch()) THEN RAISE(ABORT,'expiry unavailable') END;
END;

DROP TRIGGER payment_action_apply;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,event_type,actor,
   CASE WHEN fee=0 THEN json_array(json(main_pair)) ELSE
   json_insert(json_array(json(main_pair)), '$[#]',
      json_object('id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),
             'book','velora','currency','SIM:VLR','debit',fee_debit,'credit',fee_credit,'amount',fee)) END
 FROM (SELECT *,json_object('id',id,'book','velora','currency','SIM:VLR','debit',debit,'credit',credit,'amount',amount) AS main_pair
       FROM payment_settlement_plan WHERE id=NEW.id);
 UPDATE payment_intents SET status=CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END,card_id=COALESCE(NEW.card_id,card_id),buyer=CASE WHEN NEW.action='authorized' THEN NEW.actor ELSE buyer END,hold_account=CASE WHEN NEW.action='authorized' THEN NEW.id ELSE hold_account END,hold_expires_at=CASE WHEN NEW.action='authorized' THEN NEW.created_at+authorization_hold_seconds ELSE hold_expires_at END,changed_at=NEW.created_at,last_event=NEW.id WHERE id=NEW.payment_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'payment_'||NEW.action,json_object('payment_id',NEW.payment_id));
END;

DROP TRIGGER payment_update_guard;
CREATE TRIGGER payment_update_guard BEFORE UPDATE ON payment_intents BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.terminal_id<>OLD.terminal_id OR NEW.idem<>OLD.idem OR NEW.amount<>OLD.amount OR NEW.description<>OLD.description OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at OR NEW.authorization_hold_seconds IS NOT OLD.authorization_hold_seconds OR NEW.verification_only<>OLD.verification_only OR NEW.last_event IS OLD.last_event OR NOT EXISTS(SELECT 1 FROM payment_actions e WHERE e.id=NEW.last_event AND e.payment_id=OLD.id AND NEW.status=CASE WHEN e.action='created' THEN 'pending' ELSE e.action END AND NEW.changed_at=e.created_at AND NEW.hold_expires_at IS CASE WHEN e.action='authorized' THEN e.created_at+OLD.authorization_hold_seconds ELSE OLD.hold_expires_at END AND NEW.card_id IS COALESCE(e.card_id,OLD.card_id) AND NEW.buyer IS CASE WHEN e.action='authorized' THEN e.actor ELSE OLD.buyer END AND NEW.hold_account IS CASE WHEN e.action='authorized' THEN e.id ELSE OLD.hold_account END) THEN RAISE(ABORT,'immutable payment or missing event') END;
END;
