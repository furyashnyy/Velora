-- Experimental SQLite core. A journal row contains BOTH legs, so an incomplete
-- journal cannot be committed. All money is signed integer minor units.
CREATE TABLE currencies(code TEXT PRIMARY KEY NOT NULL CHECK(code GLOB 'SIM:[A-Z][A-Z][A-Z]'), name TEXT NOT NULL, decimals INTEGER NOT NULL DEFAULT 2 CHECK(decimals=2)) STRICT;
CREATE TABLE institutions(id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, kind TEXT NOT NULL CHECK(kind IN ('central_bank','commercial_bank','treasury')), currency TEXT NOT NULL REFERENCES currencies(code)) STRICT;
CREATE TABLE users(id TEXT PRIMARY KEY NOT NULL, username TEXT UNIQUE NOT NULL CHECK(length(username) BETWEEN 3 AND 32 AND username NOT GLOB '*[^a-z0-9_]*'), password_hash TEXT NOT NULL CHECK(length(password_hash)<=256 AND password_hash LIKE '$argon2id$%'), created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TABLE sessions(token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32), user_id TEXT NOT NULL REFERENCES users(id), expires_at INTEGER NOT NULL) STRICT;
CREATE INDEX sessions_expiry ON sessions(expires_at);
CREATE TABLE accounts(id TEXT PRIMARY KEY NOT NULL, book TEXT NOT NULL REFERENCES institutions(id), currency TEXT NOT NULL REFERENCES currencies(code), owner_id TEXT REFERENCES users(id), kind TEXT NOT NULL CHECK(kind IN ('deposit','fund','reserve_asset','reserve_liability','equity')), UNIQUE(id,book,currency), UNIQUE(owner_id,book,currency), CHECK((kind='deposit')=(owner_id IS NOT NULL))) STRICT;
CREATE TABLE institution_licenses(institution_id TEXT NOT NULL REFERENCES institutions(id), kind TEXT NOT NULL, status TEXT NOT NULL CHECK(status IN ('active','suspended','revoked')), PRIMARY KEY(institution_id,kind)) STRICT;
CREATE TABLE settings(key TEXT PRIMARY KEY NOT NULL, value INTEGER NOT NULL CHECK(value BETWEEN 1 AND 1000000000000)) STRICT;
-- Acquiring the single SQLite writer lock before checking sessions or balances.
CREATE TABLE writer_gate(id INTEGER PRIMARY KEY CHECK(id=1), marker INTEGER NOT NULL CHECK(marker=0)) STRICT;
INSERT INTO writer_gate VALUES(1,0);
CREATE TABLE ledger_pairs(id TEXT PRIMARY KEY NOT NULL, book TEXT NOT NULL, currency TEXT NOT NULL, event_type TEXT NOT NULL CHECK(event_type IN ('genesis','grant','transfer')), correlation TEXT NOT NULL, actor TEXT REFERENCES users(id), debit TEXT NOT NULL, credit TEXT NOT NULL, amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000000), created_at INTEGER NOT NULL DEFAULT(unixepoch()), CHECK(debit<>credit), FOREIGN KEY(debit,book,currency) REFERENCES accounts(id,book,currency), FOREIGN KEY(credit,book,currency) REFERENCES accounts(id,book,currency)) STRICT;
CREATE INDEX ledger_debit ON ledger_pairs(debit);
CREATE INDEX ledger_credit ON ledger_pairs(credit);
CREATE UNIQUE INDEX one_genesis_per_book ON ledger_pairs(book,currency) WHERE event_type='genesis';
CREATE UNIQUE INDEX one_starter_grant ON ledger_pairs(actor) WHERE event_type='grant';
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs;
CREATE VIEW postings AS SELECT id AS journal_id,debit AS account_id,book,currency,-amount AS amount FROM ledger_pairs UNION ALL SELECT id,credit,book,currency,amount FROM ledger_pairs;
CREATE VIEW account_balances AS SELECT a.*,COALESCE((SELECT sum(amount) FROM ledger_pairs WHERE credit=a.id),0)-COALESCE((SELECT sum(amount) FROM ledger_pairs WHERE debit=a.id),0) AS balance FROM accounts a;
CREATE TRIGGER ledger_no_update BEFORE UPDATE ON ledger_pairs BEGIN SELECT RAISE(ABORT,'immutable ledger'); END;
CREATE TRIGGER ledger_no_delete BEFORE DELETE ON ledger_pairs BEGIN SELECT RAISE(ABORT,'immutable ledger'); END;
CREATE TRIGGER account_no_update BEFORE UPDATE ON accounts BEGIN SELECT RAISE(ABORT,'immutable account'); END;
CREATE TRIGGER account_no_delete BEFORE DELETE ON accounts BEGIN SELECT RAISE(ABORT,'immutable account'); END;
CREATE TRIGGER ledger_guard BEFORE INSERT ON ledger_pairs BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.debit AND book=NEW.book AND currency=NEW.currency) OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.credit AND book=NEW.book AND currency=NEW.currency) THEN RAISE(ABORT,'invalid account or currency') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM account_balances WHERE id=NEW.debit AND kind IN ('deposit','fund') AND balance<NEW.amount) THEN RAISE(ABORT,'insufficient funds') END;
 SELECT CASE WHEN NEW.event_type='genesis' AND (NEW.actor IS NOT NULL OR NOT EXISTS(SELECT 1 FROM accounts d JOIN accounts c ON c.id=NEW.credit WHERE d.id=NEW.debit AND ((d.kind='equity' AND c.kind='reserve_liability') OR (d.kind='reserve_asset' AND c.kind='fund')))) THEN RAISE(ABORT,'invalid genesis') END;
 SELECT CASE WHEN NEW.event_type='grant' AND (NEW.actor IS NULL OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.credit AND owner_id=NEW.actor AND kind='deposit') OR NEW.debit<>'00000000-0000-4000-8000-000000000004' OR NEW.amount IS NOT (SELECT value FROM settings WHERE key='starter_grant_minor')) THEN RAISE(ABORT,'invalid grant') END;
 SELECT CASE WHEN NEW.event_type='transfer' AND (NEW.amount>1000000000000 OR NEW.actor IS NULL OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.debit AND owner_id=NEW.actor AND kind='deposit') OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.credit AND kind='deposit')) THEN RAISE(ABORT,'invalid transfer') END;
 SELECT CASE WHEN NEW.event_type IN ('grant','transfer') AND (NEW.book<>'velora' OR NEW.currency<>'SIM:VLR' OR NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id=NEW.book AND kind='deposit' AND status='active')) THEN RAISE(ABORT,'license unavailable') END;
 -- Bound per-account gross sums below i64 limits, including non-spendable accounts.
 SELECT CASE WHEN COALESCE((SELECT sum(amount) FROM ledger_pairs WHERE debit=NEW.debit),0)>9000000000000000000-NEW.amount OR COALESCE((SELECT sum(amount) FROM ledger_pairs WHERE credit=NEW.credit),0)>9000000000000000000-NEW.amount THEN RAISE(ABORT,'ledger limit') END;
END;
CREATE TABLE transfers(id TEXT PRIMARY KEY NOT NULL, actor TEXT NOT NULL REFERENCES users(id), idempotency_key TEXT NOT NULL, from_id TEXT NOT NULL REFERENCES accounts(id), to_id TEXT NOT NULL REFERENCES accounts(id), amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000), journal_id TEXT UNIQUE NOT NULL REFERENCES ledger_pairs(id), UNIQUE(actor,idempotency_key), CHECK(from_id<>to_id)) STRICT;
CREATE TRIGGER transfer_match BEFORE INSERT ON transfers BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM ledger_pairs WHERE id=NEW.journal_id AND event_type='transfer' AND actor=NEW.actor AND debit=NEW.from_id AND credit=NEW.to_id AND amount=NEW.amount AND correlation=NEW.id) THEN RAISE(ABORT,'invalid transfer journal') END; END;
CREATE TRIGGER transfer_no_update BEFORE UPDATE ON transfers BEGIN SELECT RAISE(ABORT,'immutable transfer'); END;
CREATE TRIGGER transfer_no_delete BEFORE DELETE ON transfers BEGIN SELECT RAISE(ABORT,'immutable transfer'); END;
CREATE TABLE grants(user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),journal_id TEXT UNIQUE NOT NULL REFERENCES ledger_pairs(id)) STRICT;
CREATE TRIGGER grant_match BEFORE INSERT ON grants BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM ledger_pairs WHERE id=NEW.journal_id AND event_type='grant' AND actor=NEW.user_id) THEN RAISE(ABORT,'invalid grant journal') END; END;
CREATE TRIGGER grant_no_update BEFORE UPDATE ON grants BEGIN SELECT RAISE(ABORT,'immutable grant'); END;
CREATE TRIGGER grant_no_delete BEFORE DELETE ON grants BEGIN SELECT RAISE(ABORT,'immutable grant'); END;
CREATE TABLE outbox(id TEXT PRIMARY KEY NOT NULL REFERENCES ledger_pairs(id),event_type TEXT NOT NULL,payload TEXT NOT NULL CHECK(json_valid(payload)),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
INSERT INTO currencies(code,name) VALUES ('SIM:VLR','Велор'),('SIM:NVA','Новара'),('SIM:ELN','Элион');
INSERT INTO institutions VALUES ('cb-vlr','Монетарный институт Велора','central_bank','SIM:VLR'),('cb-nva','Монетарный институт Новары','central_bank','SIM:NVA'),('cb-eln','Монетарный институт Элиона','central_bank','SIM:ELN'),('velora','Velora Bank','commercial_bank','SIM:VLR'),('treasury-vlr','Казначейство Велора','treasury','SIM:VLR'),('treasury-nva','Казначейство Новары','treasury','SIM:NVA'),('treasury-eln','Казначейство Элиона','treasury','SIM:ELN');
INSERT INTO institution_licenses VALUES('velora','deposit','active');
INSERT INTO settings VALUES ('starter_grant_minor',100000);
INSERT INTO accounts(id,book,currency,kind) VALUES ('00000000-0000-4000-8000-000000000001','cb-vlr','SIM:VLR','equity'),('00000000-0000-4000-8000-000000000002','cb-vlr','SIM:VLR','reserve_liability'),('00000000-0000-4000-8000-000000000003','velora','SIM:VLR','reserve_asset'),('00000000-0000-4000-8000-000000000004','velora','SIM:VLR','fund');
INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,debit,credit,amount) VALUES ('00000000-0000-4000-8000-000000000011','cb-vlr','SIM:VLR','genesis','00000000-0000-4000-8000-000000000010','00000000-0000-4000-8000-000000000001','00000000-0000-4000-8000-000000000002',10000000000),('00000000-0000-4000-8000-000000000012','velora','SIM:VLR','genesis','00000000-0000-4000-8000-000000000010','00000000-0000-4000-8000-000000000003','00000000-0000-4000-8000-000000000004',10000000000);
