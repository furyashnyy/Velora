-- VLR acquiring: each accepted action and its accounting entry are one SQLite statement.
INSERT INTO settings VALUES ('merchant_fee_minor',10000),('terminal_fee_minor',5000),('network_tariff_version',1);
INSERT INTO institution_licenses VALUES('velora','acquiring','active');
INSERT INTO settlement_types VALUES('merchant_fee'),('terminal_fee'),('payment_hold'),('payment_capture'),('payment_release'),('payment_refund');
CREATE TABLE merchants(id TEXT PRIMARY KEY NOT NULL,company_id TEXT NOT NULL UNIQUE REFERENCES companies(id),idem TEXT NOT NULL,fee INTEGER NOT NULL CHECK(fee BETWEEN 1 AND 1000000000000),tariff_version INTEGER NOT NULL,created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TABLE payment_terminals(id TEXT PRIMARY KEY NOT NULL,merchant_id TEXT NOT NULL REFERENCES merchants(id),idem TEXT NOT NULL,name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 64 AND name=trim(name)),fee INTEGER NOT NULL CHECK(fee BETWEEN 1 AND 1000000000000),tariff_version INTEGER NOT NULL,created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(merchant_id,idem)) STRICT;
CREATE TRIGGER merchant_validate BEFORE INSERT ON merchants BEGIN
 SELECT CASE WHEN NEW.fee IS NOT (SELECT value FROM settings WHERE key='merchant_fee_minor') OR NEW.tariff_version IS NOT (SELECT value FROM settings WHERE key='network_tariff_version') THEN RAISE(ABORT,'tariff_changed') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
END;
CREATE TRIGGER merchant_fund AFTER INSERT ON merchants BEGIN
 INSERT INTO settlement_batches(id,event_type,actor,pairs) SELECT NEW.id,'merchant_fee',founder,json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR','debit',account_id,'credit','00000000-0000-4000-8000-000000000005','amount',NEW.fee)) FROM companies WHERE id=NEW.company_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'merchant_registered',json_object('id',NEW.id));
END;
CREATE TRIGGER terminal_validate BEFORE INSERT ON payment_terminals BEGIN
 SELECT CASE WHEN NEW.fee IS NOT (SELECT value FROM settings WHERE key='terminal_fee_minor') OR NEW.tariff_version IS NOT (SELECT value FROM settings WHERE key='network_tariff_version') THEN RAISE(ABORT,'tariff_changed') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN (SELECT count(*) FROM payment_terminals WHERE merchant_id=NEW.merchant_id)>=50 THEN RAISE(ABORT,'terminal_limit') END;
END;
CREATE TRIGGER terminal_fund AFTER INSERT ON payment_terminals BEGIN
 INSERT INTO settlement_batches(id,event_type,actor,pairs) SELECT NEW.id,'terminal_fee',c.founder,json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR','debit',c.account_id,'credit','00000000-0000-4000-8000-000000000005','amount',NEW.fee)) FROM merchants m JOIN companies c ON c.id=m.company_id WHERE m.id=NEW.merchant_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'terminal_registered',json_object('id',NEW.id));
END;
CREATE TRIGGER merchant_no_update BEFORE UPDATE ON merchants BEGIN SELECT RAISE(ABORT,'immutable merchant'); END;
CREATE TRIGGER merchant_no_delete BEFORE DELETE ON merchants BEGIN SELECT RAISE(ABORT,'immutable merchant'); END;
CREATE TRIGGER terminal_no_update BEFORE UPDATE ON payment_terminals BEGIN SELECT RAISE(ABORT,'immutable terminal'); END;
CREATE TRIGGER terminal_no_delete BEFORE DELETE ON payment_terminals BEGIN SELECT RAISE(ABORT,'immutable terminal'); END;
CREATE TABLE payment_intents(
 id TEXT PRIMARY KEY NOT NULL,terminal_id TEXT NOT NULL REFERENCES payment_terminals(id),idem TEXT NOT NULL,amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),description TEXT NOT NULL CHECK(length(description) BETWEEN 1 AND 120),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','authorized','captured','cancelled','expired','refunded')),
 card_id TEXT REFERENCES virtual_cards(id),buyer TEXT REFERENCES users(id),hold_account TEXT UNIQUE REFERENCES accounts(id),created_at INTEGER NOT NULL DEFAULT(unixepoch()),expires_at INTEGER NOT NULL DEFAULT(unixepoch()+900),changed_at INTEGER NOT NULL DEFAULT(unixepoch()),last_event TEXT,
 UNIQUE(terminal_id,idem),CHECK((card_id IS NULL)=(buyer IS NULL) AND (buyer IS NULL)=(hold_account IS NULL)),CHECK(status NOT IN ('authorized','captured','refunded') OR buyer IS NOT NULL)) STRICT;
CREATE INDEX payment_intents_expiry ON payment_intents(expires_at,id) WHERE status IN ('pending','authorized');
CREATE INDEX payment_intents_buyer ON payment_intents(buyer,created_at);
CREATE VIEW payment_context AS SELECT p.*,c.founder AS merchant_owner,c.account_id AS merchant_account,c.name AS merchant,t.name AS terminal,vc.account_id AS buyer_account FROM payment_intents p JOIN payment_terminals t ON t.id=p.terminal_id JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id LEFT JOIN virtual_cards vc ON vc.id=p.card_id;
CREATE TABLE payment_actions(id TEXT PRIMARY KEY NOT NULL,payment_id TEXT NOT NULL REFERENCES payment_intents(id),action TEXT NOT NULL CHECK(action IN ('created','authorized','captured','cancelled','expired','refunded')),actor TEXT REFERENCES users(id),card_id TEXT REFERENCES virtual_cards(id),expected_amount INTEGER,created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(payment_id,action),CHECK((action='authorized')=(card_id IS NOT NULL)),CHECK((action='authorized')=(expected_amount IS NOT NULL)),CHECK((action='expired')=(actor IS NULL))) STRICT;
CREATE VIEW payment_events AS SELECT e.id,e.payment_id,e.action,e.actor,s.id AS journal_id,e.created_at FROM payment_actions e LEFT JOIN settlement_batches s ON s.id=e.id;
CREATE TRIGGER payment_create_guard BEFORE INSERT ON payment_intents BEGIN
 SELECT CASE WHEN NEW.status<>'pending' OR NEW.buyer IS NOT NULL OR NEW.last_event IS NOT NULL OR NEW.expires_at<>NEW.created_at+900 OR NEW.changed_at<>NEW.created_at THEN RAISE(ABORT,'invalid payment creation') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
END;
CREATE TRIGGER payment_created AFTER INSERT ON payment_intents BEGIN
 INSERT INTO payment_actions(id,payment_id,action,actor) SELECT NEW.id,NEW.id,'created',merchant_owner FROM payment_context WHERE id=NEW.id;
END;
CREATE TRIGGER payment_action_guard BEFORE INSERT ON payment_actions BEGIN
 SELECT CASE WHEN NEW.action='created' AND NOT EXISTS(SELECT 1 FROM payment_context p WHERE p.id=NEW.payment_id AND p.status='pending' AND p.last_event IS NULL AND p.merchant_owner=NEW.actor AND NEW.id=p.id) THEN RAISE(ABORT,'invalid creation event') END;
 SELECT CASE WHEN NEW.action='authorized' AND NOT EXISTS(SELECT 1 FROM payment_context p JOIN virtual_cards vc ON vc.id=NEW.card_id JOIN accounts a ON a.id=vc.account_id WHERE p.id=NEW.payment_id AND p.status='pending' AND p.expires_at>unixepoch() AND p.amount=NEW.expected_amount AND vc.owner_id=NEW.actor AND vc.status='active' AND vc.expires_at>unixepoch() AND a.owner_id=NEW.actor AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR') THEN RAISE(ABORT,'payment or card unavailable') END;
 SELECT CASE WHEN NEW.action='authorized' AND (SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind IN ('acquiring','card_issuance') AND status='active')<>2 THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN NEW.action='captured' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='authorized' AND expires_at>unixepoch() AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'capture unavailable') END;
 SELECT CASE WHEN NEW.action='refunded' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='captured' AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'refund unavailable') END;
 SELECT CASE WHEN NEW.action='cancelled' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND (merchant_owner=NEW.actor OR buyer=NEW.actor)) THEN RAISE(ABORT,'cancel unavailable') END;
 SELECT CASE WHEN NEW.action='expired' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND expires_at<=unixepoch()) THEN RAISE(ABORT,'expiry unavailable') END;
END;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 -- The authorization event UUID also identifies its isolated hold account.
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT NEW.id,CASE NEW.action WHEN 'authorized' THEN 'payment_hold' WHEN 'captured' THEN 'payment_capture' WHEN 'refunded' THEN 'payment_refund' ELSE 'payment_release' END,
 COALESCE(NEW.actor,p.buyer),json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR','debit',CASE NEW.action WHEN 'authorized' THEN (SELECT account_id FROM virtual_cards WHERE id=NEW.card_id) WHEN 'refunded' THEN p.merchant_account ELSE p.hold_account END,'credit',CASE NEW.action WHEN 'authorized' THEN NEW.id WHEN 'captured' THEN p.merchant_account ELSE p.buyer_account END,'amount',p.amount))
 FROM payment_context p WHERE p.id=NEW.payment_id AND (NEW.action IN ('authorized','captured','refunded') OR (NEW.action IN ('expired','cancelled') AND p.status='authorized'));
 UPDATE payment_intents SET status=CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END,card_id=COALESCE(NEW.card_id,card_id),buyer=CASE WHEN NEW.action='authorized' THEN NEW.actor ELSE buyer END,hold_account=CASE WHEN NEW.action='authorized' THEN NEW.id ELSE hold_account END,changed_at=NEW.created_at,last_event=NEW.id WHERE id=NEW.payment_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'payment_'||NEW.action,json_object('payment_id',NEW.payment_id));
END;
CREATE TRIGGER payment_update_guard BEFORE UPDATE ON payment_intents BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.terminal_id<>OLD.terminal_id OR NEW.idem<>OLD.idem OR NEW.amount<>OLD.amount OR NEW.description<>OLD.description OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at OR NEW.last_event IS OLD.last_event OR NOT EXISTS(SELECT 1 FROM payment_actions e WHERE e.id=NEW.last_event AND e.payment_id=OLD.id AND NEW.status=CASE WHEN e.action='created' THEN 'pending' ELSE e.action END AND NEW.changed_at=e.created_at AND NEW.card_id IS COALESCE(e.card_id,OLD.card_id) AND NEW.buyer IS CASE WHEN e.action='authorized' THEN e.actor ELSE OLD.buyer END AND NEW.hold_account IS CASE WHEN e.action='authorized' THEN e.id ELSE OLD.hold_account END) THEN RAISE(ABORT,'immutable payment or missing event') END;
END;
CREATE TRIGGER payment_no_delete BEFORE DELETE ON payment_intents BEGIN SELECT RAISE(ABORT,'immutable payment'); END;
CREATE TRIGGER payment_action_no_update BEFORE UPDATE ON payment_actions BEGIN SELECT RAISE(ABORT,'immutable payment event'); END;
CREATE TRIGGER payment_action_no_delete BEFORE DELETE ON payment_actions BEGIN SELECT RAISE(ABORT,'immutable payment event'); END;
-- Keep the original API correlation (payment ID), not the unique action ID.
DROP VIEW journal;
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),CASE WHEN s.event_type='company_formation' THEN CASE WHEN p.key=0 THEN 'company_fee' ELSE 'company_capital' END ELSE s.event_type END,COALESCE(e.payment_id,s.id),CASE WHEN e.action='expired' THEN NULL ELSE s.actor END,s.created_at FROM settlement_batches s,json_each(s.pairs) p LEFT JOIN payment_actions e ON e.id=s.id;
CREATE TRIGGER payment_state_monotonic BEFORE UPDATE ON payment_intents BEGIN
 SELECT CASE WHEN NOT ((OLD.last_event IS NULL AND NEW.status='pending' AND OLD.status='pending') OR (OLD.status='pending' AND NEW.status IN ('authorized','cancelled','expired')) OR (OLD.status='authorized' AND NEW.status IN ('captured','cancelled','expired')) OR (OLD.status='captured' AND NEW.status='refunded')) THEN RAISE(ABORT,'invalid payment state transition') END;
END;
CREATE TRIGGER network_fee_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('merchant_fee','terminal_fee') BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM (SELECT m.id,m.fee,c.founder,c.account_id,'merchant_fee' AS typ FROM merchants m JOIN companies c ON c.id=m.company_id UNION ALL SELECT t.id,t.fee,c.founder,c.account_id,'terminal_fee' FROM payment_terminals t JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id) f WHERE f.id=NEW.id AND f.typ=NEW.event_type AND f.founder=NEW.actor AND json_array_length(NEW.pairs)=1 AND json_extract(NEW.pairs,'$[0].id')=NEW.id AND json_extract(NEW.pairs,'$[0].debit')=f.account_id AND json_extract(NEW.pairs,'$[0].credit')='00000000-0000-4000-8000-000000000005' AND json_extract(NEW.pairs,'$[0].amount')=f.fee) THEN RAISE(ABORT,'invalid network fee') END;
END;
CREATE TRIGGER network_payment_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund') BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM payment_actions e JOIN payment_context p ON p.id=e.payment_id WHERE e.id=NEW.id AND NEW.actor=COALESCE(e.actor,p.buyer) AND json_array_length(NEW.pairs)=1 AND json_extract(NEW.pairs,'$[0].id')=NEW.id AND json_extract(NEW.pairs,'$[0].amount')=p.amount AND ((NEW.event_type='payment_hold' AND e.action='authorized' AND p.status='pending' AND json_extract(NEW.pairs,'$[0].debit')=(SELECT account_id FROM virtual_cards WHERE id=e.card_id) AND json_extract(NEW.pairs,'$[0].credit')=e.id) OR (NEW.event_type='payment_capture' AND e.action='captured' AND p.status='authorized' AND json_extract(NEW.pairs,'$[0].debit')=p.hold_account AND json_extract(NEW.pairs,'$[0].credit')=p.merchant_account) OR (NEW.event_type='payment_release' AND e.action IN ('cancelled','expired') AND p.status='authorized' AND json_extract(NEW.pairs,'$[0].debit')=p.hold_account AND json_extract(NEW.pairs,'$[0].credit')=p.buyer_account) OR (NEW.event_type='payment_refund' AND e.action='refunded' AND p.status='captured' AND json_extract(NEW.pairs,'$[0].debit')=p.merchant_account AND json_extract(NEW.pairs,'$[0].credit')=p.buyer_account))) THEN RAISE(ABORT,'invalid payment settlement') END;
END;
