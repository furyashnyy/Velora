-- A committed settlement stores all pair journals together. Each pair balances its book
-- and currency; the trigger checks final spendable balances and linked reserves for the
-- whole batch, not intermediate legs. No public raw-posting endpoint is provided.
CREATE TABLE bank_reserve_accounts(bank_id TEXT PRIMARY KEY NOT NULL REFERENCES institutions(id),asset_id TEXT UNIQUE NOT NULL REFERENCES accounts(id),liability_id TEXT UNIQUE NOT NULL REFERENCES accounts(id),equity_id TEXT UNIQUE REFERENCES accounts(id),CHECK(asset_id<>liability_id)) STRICT;
CREATE TRIGGER reserve_mapping_guard BEFORE INSERT ON bank_reserve_accounts BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM institutions i JOIN accounts a ON a.id=NEW.asset_id JOIN accounts l ON l.id=NEW.liability_id JOIN institutions c ON c.id=l.book WHERE i.id=NEW.bank_id AND i.kind='commercial_bank' AND a.book=i.id AND a.currency=i.currency AND a.kind='reserve_asset' AND l.currency=i.currency AND l.kind='reserve_liability' AND c.kind='central_bank' AND c.currency=i.currency) THEN RAISE(ABORT,'invalid reserve mapping') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM account_balances a JOIN account_balances l ON l.id=NEW.liability_id WHERE a.id=NEW.asset_id AND (a.balance>0 OR l.balance<0 OR a.balance+l.balance<>0)) THEN RAISE(ABORT,'reserve reconciliation failed') END;
 SELECT CASE WHEN NEW.equity_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM accounts WHERE id=NEW.equity_id AND book=NEW.bank_id AND kind='equity' AND currency=(SELECT currency FROM institutions WHERE id=NEW.bank_id)) THEN RAISE(ABORT,'invalid equity mapping') END;
END;
CREATE TRIGGER reserve_mapping_no_update BEFORE UPDATE ON bank_reserve_accounts BEGIN SELECT RAISE(ABORT,'immutable reserve mapping'); END;
CREATE TRIGGER reserve_mapping_no_delete BEFORE DELETE ON bank_reserve_accounts BEGIN SELECT RAISE(ABORT,'immutable reserve mapping'); END;
INSERT INTO bank_reserve_accounts VALUES('velora','00000000-0000-4000-8000-000000000003','00000000-0000-4000-8000-000000000002',NULL);
CREATE TABLE settlement_types(event_type TEXT PRIMARY KEY NOT NULL) STRICT;
INSERT INTO settlement_types VALUES('rtgs');
CREATE TABLE settlement_batches(id TEXT PRIMARY KEY NOT NULL,event_type TEXT NOT NULL REFERENCES settlement_types(event_type),actor TEXT NOT NULL REFERENCES users(id),pairs TEXT NOT NULL CHECK(json_valid(pairs) AND json_type(pairs)='array' AND json_array_length(pairs) BETWEEN 1 AND 16),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
CREATE TRIGGER settlement_no_update BEFORE UPDATE ON settlement_batches BEGIN SELECT RAISE(ABORT,'immutable settlement'); END;
CREATE TRIGGER settlement_no_delete BEFORE DELETE ON settlement_batches BEGIN SELECT RAISE(ABORT,'immutable settlement'); END;
-- Retain all original pair rows and expose new journals through the same read views.
DROP VIEW journal;
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),s.event_type,s.id,s.actor,s.created_at FROM settlement_batches s,json_each(s.pairs) p;
DROP VIEW postings;
CREATE VIEW postings AS SELECT id AS journal_id,debit AS account_id,book,currency,-amount AS amount FROM ledger_pairs UNION ALL SELECT id,credit,book,currency,amount FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.debit'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),-json_extract(p.value,'$.amount') FROM settlement_batches s,json_each(s.pairs) p UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.credit'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),json_extract(p.value,'$.amount') FROM settlement_batches s,json_each(s.pairs) p;
DROP VIEW account_balances;
CREATE VIEW account_balances AS SELECT a.*,COALESCE((SELECT sum(CASE WHEN amount>0 THEN amount ELSE 0 END) FROM postings WHERE account_id=a.id),0)-COALESCE((SELECT sum(CASE WHEN amount<0 THEN -amount ELSE 0 END) FROM postings WHERE account_id=a.id),0) AS balance FROM accounts a;
CREATE VIEW bank_reserve_report AS SELECT i.id,i.name,i.currency,-a.balance AS reserve_minor,l.balance AS cb_liability_minor,e.balance AS equity_minor FROM bank_reserve_accounts r JOIN institutions i ON i.id=r.bank_id JOIN account_balances a ON a.id=r.asset_id JOIN account_balances l ON l.id=r.liability_id LEFT JOIN account_balances e ON e.id=r.equity_id;
CREATE TRIGGER settlement_guard BEFORE INSERT ON settlement_batches BEGIN
 SELECT CASE WHEN EXISTS(SELECT 1 FROM json_each(NEW.pairs) p WHERE json_type(p.value)<>'object' OR COALESCE(json_type(p.value,'$.id'),'')<>'text' OR COALESCE(json_type(p.value,'$.book'),'')<>'text' OR COALESCE(json_type(p.value,'$.currency'),'')<>'text' OR COALESCE(json_type(p.value,'$.debit'),'')<>'text' OR COALESCE(json_type(p.value,'$.credit'),'')<>'text' OR COALESCE(json_type(p.value,'$.amount'),'')<>'integer' OR json_extract(p.value,'$.amount') NOT BETWEEN 1 AND 1000000000000000 OR json_extract(p.value,'$.debit')=json_extract(p.value,'$.credit') OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=json_extract(p.value,'$.debit') AND book=json_extract(p.value,'$.book') AND currency=json_extract(p.value,'$.currency')) OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=json_extract(p.value,'$.credit') AND book=json_extract(p.value,'$.book') AND currency=json_extract(p.value,'$.currency')) OR EXISTS(SELECT 1 FROM journal WHERE id=json_extract(p.value,'$.id'))) THEN RAISE(ABORT,'invalid settlement pair') END;
 SELECT CASE WHEN (SELECT count(DISTINCT json_extract(value,'$.id')) FROM json_each(NEW.pairs))<>json_array_length(NEW.pairs) THEN RAISE(ABORT,'duplicate journal id') END;
 -- A transfer cannot mix unbalanced currencies. Each pair is already balanced.
 SELECT CASE WHEN EXISTS(SELECT 1 FROM (SELECT account_id,sum(debit) AS debits,sum(credit) AS credits FROM (SELECT json_extract(value,'$.debit') AS account_id,json_extract(value,'$.amount') AS debit,0 AS credit FROM json_each(NEW.pairs) UNION ALL SELECT json_extract(value,'$.credit'),0,json_extract(value,'$.amount') FROM json_each(NEW.pairs)) GROUP BY account_id)d JOIN account_balances a ON a.id=d.account_id WHERE (a.kind IN ('deposit','fund') AND a.balance<d.debits-d.credits) OR COALESCE((SELECT sum(-amount) FROM postings WHERE account_id=d.account_id AND amount<0),0)>9000000000000000000-d.debits OR COALESCE((SELECT sum(amount) FROM postings WHERE account_id=d.account_id AND amount>0),0)>9000000000000000000-d.credits) THEN RAISE(ABORT,'insufficient funds or ledger limit') END;
END;
-- Recheck linked reserves after the entire batch becomes visible. ABORT rolls back the insert.
CREATE TRIGGER settlement_reserve_guard AFTER INSERT ON settlement_batches BEGIN
 SELECT CASE WHEN EXISTS(SELECT 1 FROM bank_reserve_accounts r JOIN account_balances a ON a.id=r.asset_id JOIN account_balances l ON l.id=r.liability_id WHERE a.balance>0 OR l.balance<0 OR a.balance+l.balance<>0) THEN RAISE(ABORT,'reserve reconciliation failed') END;
END;
-- Old pair inserts must respect gross bounds and journal uniqueness across both stores.
CREATE TRIGGER pair_shared_guard BEFORE INSERT ON ledger_pairs BEGIN
 SELECT CASE WHEN EXISTS(SELECT 1 FROM journal WHERE id=NEW.id) OR COALESCE((SELECT sum(-amount) FROM postings WHERE account_id=NEW.debit AND amount<0),0)>9000000000000000000-NEW.amount OR COALESCE((SELECT sum(amount) FROM postings WHERE account_id=NEW.credit AND amount>0),0)>9000000000000000000-NEW.amount THEN RAISE(ABORT,'duplicate journal or ledger limit') END;
END;
CREATE TRIGGER pair_reserve_guard AFTER INSERT ON ledger_pairs BEGIN
 SELECT CASE WHEN EXISTS(SELECT 1 FROM bank_reserve_accounts r JOIN account_balances a ON a.id=r.asset_id JOIN account_balances l ON l.id=r.liability_id WHERE a.balance>0 OR l.balance<0 OR a.balance+l.balance<>0) THEN RAISE(ABORT,'reserve reconciliation failed') END;
END;
CREATE TABLE rtgs_transfers(id TEXT PRIMARY KEY NOT NULL REFERENCES settlement_batches(id),actor TEXT NOT NULL REFERENCES users(id),idem TEXT NOT NULL,from_id TEXT NOT NULL REFERENCES accounts(id),to_id TEXT NOT NULL REFERENCES accounts(id),amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),created_at INTEGER NOT NULL DEFAULT(unixepoch()),UNIQUE(actor,idem),CHECK(from_id<>to_id)) STRICT;
CREATE TRIGGER rtgs_no_update BEFORE UPDATE ON rtgs_transfers BEGIN SELECT RAISE(ABORT,'immutable RTGS'); END;
CREATE TRIGGER rtgs_no_delete BEFORE DELETE ON rtgs_transfers BEGIN SELECT RAISE(ABORT,'immutable RTGS'); END;
-- Outbox events may identify a multi-journal correlation (matching existing PostgreSQL semantics).
ALTER TABLE outbox RENAME TO outbox_old;
CREATE TABLE outbox(id TEXT PRIMARY KEY NOT NULL,event_type TEXT NOT NULL,payload TEXT NOT NULL CHECK(json_valid(payload)),created_at INTEGER NOT NULL DEFAULT(unixepoch())) STRICT;
INSERT INTO outbox SELECT * FROM outbox_old;
DROP TABLE outbox_old;
-- A posting note can now reference either ledger store. The ownership trigger is the
-- referential check against the immutable unified posting view, not a single base table.
DROP TRIGGER note_guard_insert;
DROP TRIGGER note_guard_update;
ALTER TABLE personal_posting_notes RENAME TO personal_posting_notes_old;
CREATE TABLE personal_posting_notes(user_id TEXT NOT NULL REFERENCES users(id),journal_id TEXT NOT NULL,account_id TEXT NOT NULL REFERENCES accounts(id),category TEXT NOT NULL CHECK(length(category)<=48),note TEXT NOT NULL CHECK(length(note)<=240),updated_at INTEGER NOT NULL DEFAULT(unixepoch()),PRIMARY KEY(user_id,journal_id,account_id),CHECK(length(trim(category))+length(trim(note))>0)) STRICT;
INSERT INTO personal_posting_notes SELECT * FROM personal_posting_notes_old;
DROP TABLE personal_posting_notes_old;
CREATE TRIGGER note_guard_insert BEFORE INSERT ON personal_posting_notes BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM owned_postings WHERE user_id=NEW.user_id AND journal_id=NEW.journal_id AND account_id=NEW.account_id) THEN RAISE(ABORT,'planning_not_found') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM personal_posting_notes WHERE user_id=NEW.user_id AND journal_id=NEW.journal_id AND account_id=NEW.account_id) AND (SELECT count(*) FROM personal_posting_notes WHERE user_id=NEW.user_id)>=2000 THEN RAISE(ABORT,'planning_limit') END;
END;
CREATE TRIGGER note_guard_update BEFORE UPDATE ON personal_posting_notes BEGIN SELECT CASE WHEN NEW.user_id<>OLD.user_id OR NEW.journal_id<>OLD.journal_id OR NEW.account_id<>OLD.account_id THEN RAISE(ABORT,'planning_invalid') END; END;
