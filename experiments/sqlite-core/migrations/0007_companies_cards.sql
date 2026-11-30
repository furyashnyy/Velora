-- Company formation and cards: no new issuance. Existing tariffs are seeded once.
INSERT INTO settings VALUES ('company_fee_minor',50000),('company_capital_minor',200000),('company_tariff_version',1);
INSERT INTO accounts(id,book,currency,kind) VALUES ('00000000-0000-4000-8000-000000000005','velora','SIM:VLR','fund');
INSERT INTO institution_licenses VALUES('velora','card_issuance','active');
INSERT INTO settlement_types VALUES('company_formation'),('company_contribution'),('company_payment');
-- Expose each formation leg under its original event name and shared correlation.
DROP VIEW journal;
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),CASE WHEN s.event_type='company_formation' THEN CASE WHEN p.key=0 THEN 'company_fee' ELSE 'company_capital' END ELSE s.event_type END,s.id,s.actor,s.created_at FROM settlement_batches s,json_each(s.pairs) p;
CREATE TABLE companies(id TEXT PRIMARY KEY NOT NULL, founder TEXT NOT NULL REFERENCES users(id), name TEXT NOT NULL CHECK(length(name) BETWEEN 3 AND 64 AND name=trim(name)), name_key TEXT NOT NULL UNIQUE, account_id TEXT NOT NULL UNIQUE REFERENCES accounts(id), idempotency_key TEXT NOT NULL, tariff_version INTEGER NOT NULL, fee INTEGER NOT NULL CHECK(fee>0), capital INTEGER NOT NULL CHECK(capital>0), created_at INTEGER NOT NULL DEFAULT(unixepoch()), UNIQUE(founder,idempotency_key)) STRICT;
CREATE TABLE company_movements(id TEXT PRIMARY KEY NOT NULL REFERENCES settlement_batches(id),company_id TEXT NOT NULL REFERENCES companies(id),actor TEXT NOT NULL REFERENCES users(id),idem TEXT NOT NULL,direction TEXT NOT NULL CHECK(direction IN ('contribution','payment')),counterparty TEXT NOT NULL REFERENCES accounts(id),amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(actor,idem)) STRICT;
CREATE TRIGGER company_guard BEFORE INSERT ON companies BEGIN
 SELECT CASE WHEN NEW.tariff_version<>(SELECT value FROM settings WHERE key='company_tariff_version') OR NEW.fee<>(SELECT value FROM settings WHERE key='company_fee_minor') OR NEW.capital<>(SELECT value FROM settings WHERE key='company_capital_minor') THEN RAISE(ABORT,'tariff_changed') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND book='velora' AND currency='SIM:VLR' AND kind='fund') THEN RAISE(ABORT,'invalid company account') END;
END;
CREATE TRIGGER company_immutable BEFORE UPDATE ON companies BEGIN SELECT RAISE(ABORT,'immutable company formation'); END;
CREATE TRIGGER company_no_delete BEFORE DELETE ON companies BEGIN SELECT RAISE(ABORT,'immutable company formation'); END;
CREATE TRIGGER movement_no_update BEFORE UPDATE ON company_movements BEGIN SELECT RAISE(ABORT,'immutable movement'); END;
CREATE TRIGGER movement_no_delete BEFORE DELETE ON company_movements BEGIN SELECT RAISE(ABORT,'immutable movement'); END;
CREATE TRIGGER movement_guard BEFORE INSERT ON company_movements BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM companies c JOIN accounts a ON a.id=NEW.counterparty WHERE c.id=NEW.company_id AND c.founder=NEW.actor AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR' AND (NEW.direction='payment' OR a.owner_id=NEW.actor)) THEN RAISE(ABORT,'recipient_unavailable') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM settlement_batches s JOIN companies c ON c.id=NEW.company_id WHERE s.id=NEW.id AND s.actor=NEW.actor AND s.event_type='company_'||NEW.direction AND json_array_length(s.pairs)=1 AND json_extract(s.pairs,'$[0].amount')=NEW.amount AND json_extract(s.pairs,'$[0].debit')=CASE NEW.direction WHEN 'payment' THEN c.account_id ELSE NEW.counterparty END AND json_extract(s.pairs,'$[0].credit')=CASE NEW.direction WHEN 'payment' THEN NEW.counterparty ELSE c.account_id END) THEN RAISE(ABORT,'invalid movement settlement') END;
END;
CREATE TRIGGER company_formation_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type='company_formation' BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM companies c JOIN accounts a ON a.owner_id=c.founder AND a.book='velora' AND a.currency='SIM:VLR' AND a.kind='deposit' WHERE c.id=NEW.id AND c.founder=NEW.actor AND json_array_length(NEW.pairs)=2 AND json_extract(NEW.pairs,'$[0].debit')=a.id AND json_extract(NEW.pairs,'$[1].debit')=a.id AND json_extract(NEW.pairs,'$[0].credit')='00000000-0000-4000-8000-000000000005' AND json_extract(NEW.pairs,'$[1].credit')=c.account_id AND json_extract(NEW.pairs,'$[0].amount')=c.fee AND json_extract(NEW.pairs,'$[1].amount')=c.capital) THEN RAISE(ABORT,'invalid company formation') END;
END;
CREATE TABLE virtual_cards(id TEXT PRIMARY KEY NOT NULL,owner_id TEXT NOT NULL REFERENCES users(id),account_id TEXT NOT NULL REFERENCES accounts(id),issue_key TEXT NOT NULL,design TEXT NOT NULL CHECK(design IN ('azure','midnight','lilac')),status TEXT NOT NULL DEFAULT 'active' CHECK(status IN ('active','frozen','closed')),version INTEGER NOT NULL DEFAULT 1 CHECK(version>0),created_at INTEGER NOT NULL DEFAULT(unixepoch()),expires_at INTEGER NOT NULL DEFAULT(unixepoch('now','+3 years')),UNIQUE(owner_id,issue_key)) STRICT;
CREATE TABLE card_events(id TEXT PRIMARY KEY NOT NULL,card_id TEXT NOT NULL REFERENCES virtual_cards(id),actor TEXT NOT NULL REFERENCES users(id),action TEXT NOT NULL CHECK(action IN ('issued','active','frozen','closed')),version INTEGER NOT NULL,created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(card_id,version)) STRICT;
CREATE TRIGGER card_issue_guard BEFORE INSERT ON virtual_cards BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.account_id AND owner_id=NEW.owner_id AND book='velora' AND currency='SIM:VLR' AND kind='deposit') THEN RAISE(ABORT,'account_not_found') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active') THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN (SELECT count(*) FROM virtual_cards WHERE owner_id=NEW.owner_id AND status<>'closed')>=5 THEN RAISE(ABORT,'card_limit') END;
 SELECT CASE WHEN NEW.status<>'active' OR NEW.version<>1 OR NEW.expires_at<=NEW.created_at THEN RAISE(ABORT,'invalid_card_status') END;
END;
CREATE TRIGGER card_change_guard BEFORE UPDATE ON virtual_cards BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.owner_id<>OLD.owner_id OR NEW.account_id<>OLD.account_id OR NEW.issue_key<>OLD.issue_key OR NEW.design<>OLD.design OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at OR NEW.version<>OLD.version+1 OR NEW.status=OLD.status THEN RAISE(ABORT,'card_version_changed') END;
 SELECT CASE WHEN OLD.status='closed' OR (NEW.status='active' AND (OLD.expires_at<=unixepoch() OR NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active'))) THEN RAISE(ABORT,'card_unavailable') END;
END;
CREATE TRIGGER cards_no_delete BEFORE DELETE ON virtual_cards BEGIN SELECT RAISE(ABORT,'immutable card identity'); END;
CREATE TRIGGER card_events_no_update BEFORE UPDATE ON card_events BEGIN SELECT RAISE(ABORT,'immutable card event'); END;
CREATE TRIGGER card_events_no_delete BEFORE DELETE ON card_events BEGIN SELECT RAISE(ABORT,'immutable card event'); END;
CREATE TRIGGER card_event_guard BEFORE INSERT ON card_events BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM virtual_cards c WHERE c.id=NEW.card_id AND c.owner_id=NEW.actor AND c.version=NEW.version AND ((NEW.version=1 AND NEW.action='issued') OR (NEW.version>1 AND NEW.action=c.status))) THEN RAISE(ABORT,'invalid card event') END;
END;
