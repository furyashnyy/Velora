-- Simulated currency destruction reverses issuance, never credits a spendable account.
INSERT INTO settlement_types VALUES ('currency_burn');

CREATE VIEW currency_burn_routes AS
 SELECT r.bank_id AS book,a.currency,a.id AS asset,l.id AS liability,l.book AS cb,f.equity
 FROM bank_reserve_accounts r JOIN accounts a ON a.id=r.asset_id
 JOIN accounts l ON l.id=r.liability_id JOIN cb_facilities f ON f.cb=l.book
 WHERE a.currency=l.currency AND a.kind='reserve_asset' AND l.kind='reserve_liability'
 UNION ALL
 SELECT a.book,a.currency,a.id,l.id,l.book,f.equity
 FROM fx_reserves r JOIN accounts a ON a.id=r.asset
 JOIN accounts l ON l.id=r.liability JOIN cb_facilities f ON f.cb=l.book
 WHERE a.currency=r.currency AND l.currency=r.currency AND a.kind='reserve_asset' AND l.kind='reserve_liability';

CREATE TABLE currency_burn_quotes(
 id TEXT PRIMARY KEY NOT NULL, actor TEXT NOT NULL REFERENCES users(id),
 session_hash BLOB NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 from_id TEXT NOT NULL REFERENCES accounts(id),
 amount INTEGER NOT NULL CHECK(amount>0), expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX currency_burn_quote_expiry ON currency_burn_quotes(expires_at);
CREATE INDEX currency_burn_quote_session ON currency_burn_quotes(session_hash);

CREATE TABLE currency_burn_receipts(
 id TEXT PRIMARY KEY NOT NULL REFERENCES settlement_batches(id) DEFERRABLE INITIALLY DEFERRED,
 actor TEXT NOT NULL REFERENCES users(id), session_hash BLOB NOT NULL CHECK(length(session_hash)=32),
 idem TEXT NOT NULL, quote_id TEXT NOT NULL UNIQUE, from_id TEXT NOT NULL REFERENCES accounts(id),
 amount INTEGER NOT NULL CHECK(amount>0),
 total_after_minor TEXT NOT NULL CHECK(length(total_after_minor) BETWEEN 1 AND 39 AND total_after_minor NOT GLOB '*[^0-9]*'),
 UNIQUE(actor,idem)
) STRICT;
CREATE TRIGGER currency_burn_receipt_immutable_update BEFORE UPDATE ON currency_burn_receipts BEGIN SELECT RAISE(ABORT,'immutable currency burn'); END;
CREATE TRIGGER currency_burn_receipt_immutable_delete BEFORE DELETE ON currency_burn_receipts BEGIN SELECT RAISE(ABORT,'immutable currency burn'); END;
CREATE TABLE currency_burn_totals(
 currency TEXT PRIMARY KEY NOT NULL REFERENCES currencies(code),
 total_minor TEXT NOT NULL CHECK(length(total_minor) BETWEEN 1 AND 39 AND total_minor NOT GLOB '*[^0-9]*')
) STRICT;

-- Preserve normal settlement checks; only the dedicated two-leg burn can use
-- the ledger-wide representable bound instead of the ordinary per-pair limit.
DROP TRIGGER settlement_guard;
CREATE TRIGGER settlement_guard BEFORE INSERT ON settlement_batches BEGIN
 SELECT CASE WHEN EXISTS(SELECT 1 FROM json_each(NEW.pairs) p WHERE json_type(p.value)<>'object' OR COALESCE(json_type(p.value,'$.id'),'')<>'text' OR COALESCE(json_type(p.value,'$.book'),'')<>'text' OR COALESCE(json_type(p.value,'$.currency'),'')<>'text' OR COALESCE(json_type(p.value,'$.debit'),'')<>'text' OR COALESCE(json_type(p.value,'$.credit'),'')<>'text' OR COALESCE(json_type(p.value,'$.amount'),'')<>'integer' OR json_extract(p.value,'$.amount') NOT BETWEEN 1 AND CASE NEW.event_type WHEN 'currency_burn' THEN 9000000000000000000 ELSE 1000000000000000 END OR json_extract(p.value,'$.debit')=json_extract(p.value,'$.credit') OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=json_extract(p.value,'$.debit') AND book=json_extract(p.value,'$.book') AND currency=json_extract(p.value,'$.currency')) OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=json_extract(p.value,'$.credit') AND book=json_extract(p.value,'$.book') AND currency=json_extract(p.value,'$.currency')) OR EXISTS(SELECT 1 FROM journal WHERE id=json_extract(p.value,'$.id'))) THEN RAISE(ABORT,'invalid settlement pair') END;
 SELECT CASE WHEN (SELECT count(DISTINCT json_extract(value,'$.id')) FROM json_each(NEW.pairs))<>json_array_length(NEW.pairs) THEN RAISE(ABORT,'duplicate journal id') END;
 -- A transfer cannot mix unbalanced currencies. Each pair is already balanced.
 SELECT CASE WHEN EXISTS(SELECT 1 FROM (SELECT account_id,sum(debit) AS debits,sum(credit) AS credits FROM (SELECT json_extract(value,'$.debit') AS account_id,json_extract(value,'$.amount') AS debit,0 AS credit FROM json_each(NEW.pairs) UNION ALL SELECT json_extract(value,'$.credit'),0,json_extract(value,'$.amount') FROM json_each(NEW.pairs)) GROUP BY account_id)d JOIN account_balances a ON a.id=d.account_id WHERE (a.kind IN ('deposit','fund') AND a.balance<d.debits-d.credits) OR COALESCE((SELECT sum(-amount) FROM postings WHERE account_id=d.account_id AND amount<0),0)>9000000000000000000-d.debits OR COALESCE((SELECT sum(amount) FROM postings WHERE account_id=d.account_id AND amount>0),0)>9000000000000000000-d.credits) THEN RAISE(ABORT,'insufficient funds or ledger limit') END;
END;

CREATE TRIGGER currency_burn_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type='currency_burn' BEGIN
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM currency_burn_receipts b
  JOIN currency_burn_quotes q ON q.id=b.quote_id AND q.actor=b.actor AND q.session_hash=b.session_hash
    AND q.from_id=b.from_id AND q.amount=b.amount AND q.expires_at>unixepoch()
  JOIN sessions s ON s.token_hash=q.session_hash AND s.user_id=q.actor AND s.expires_at>unixepoch()
  JOIN accounts a ON a.id=b.from_id AND a.owner_id=b.actor AND a.kind='deposit'
  JOIN institution_licenses l ON l.institution_id=a.book AND l.kind='deposit' AND l.status='active'
  JOIN currency_burn_routes r ON r.book=a.book AND r.currency=a.currency
  WHERE b.id=NEW.id AND b.actor=NEW.actor AND json_array_length(NEW.pairs)=2
    AND json_extract(NEW.pairs,'$[0].debit')=a.id AND json_extract(NEW.pairs,'$[0].credit')=r.asset
    AND json_extract(NEW.pairs,'$[1].debit')=r.liability AND json_extract(NEW.pairs,'$[1].credit')=r.equity
    AND json_extract(NEW.pairs,'$[0].amount')=b.amount AND json_extract(NEW.pairs,'$[1].amount')=b.amount
 ) THEN RAISE(ABORT,'invalid currency burn') END;
END;
