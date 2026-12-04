-- Disjoint per-book and currency operating budgets. Financing is not revenue.
INSERT INTO settlement_types VALUES ('operating_budget_fund'),('operating_expense_paid');

CREATE TABLE operating_requests(
 id TEXT PRIMARY KEY NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('fund','expense')),
 proposer TEXT NOT NULL REFERENCES users(id),
 account_id TEXT NOT NULL REFERENCES accounts(id),
 amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 reference TEXT NOT NULL CHECK(length(reference) BETWEEN 1 AND 64 AND reference NOT GLOB '*[^A-Z0-9._/-]*'),
 category TEXT NOT NULL CHECK(category IN ('funding','infrastructure','services','support','other')),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 CHECK ((kind='fund')=(category='funding')),
 UNIQUE(kind,account_id,reference)
) STRICT;
CREATE INDEX operating_requests_recent ON operating_requests(created_at DESC,id);
CREATE TABLE operating_decisions(
 id TEXT PRIMARY KEY NOT NULL,
 request_id TEXT NOT NULL UNIQUE REFERENCES operating_requests(id),
 reviewer TEXT NOT NULL REFERENCES users(id),
 decision TEXT NOT NULL CHECK(decision IN ('approve','reject')),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE TABLE operating_budgets(
 book TEXT NOT NULL, currency TEXT NOT NULL, account_id TEXT NOT NULL UNIQUE,
 PRIMARY KEY(book,currency), FOREIGN KEY(account_id,book,currency) REFERENCES accounts(id,book,currency)
) STRICT;
CREATE VIEW operating_active_deposits AS
 SELECT a.id,a.book,a.currency,a.owner_id FROM accounts a JOIN users u ON u.id=a.owner_id
 JOIN institution_licenses l ON l.institution_id=a.book AND l.kind='deposit' AND l.status='active'
 WHERE a.kind='deposit' AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
 AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
 AND NOT EXISTS(SELECT 1 FROM control_liquidated_banks b WHERE b.bank_id=a.book);
CREATE TRIGGER operating_submit_guard BEFORE INSERT ON operating_requests BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM operating_active_deposits a WHERE a.id=NEW.account_id
     AND ((NEW.kind='fund' AND a.owner_id=NEW.proposer) OR (NEW.kind='expense'
        AND a.owner_id<>NEW.proposer AND EXISTS(SELECT 1 FROM operating_budgets f WHERE f.book=a.book AND f.currency=a.currency))))
  THEN RAISE(ABORT,'operating_ineligible') END;
END;
CREATE TRIGGER operating_review_guard BEFORE INSERT ON operating_decisions BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM operating_requests p WHERE p.id=NEW.request_id AND p.proposer<>NEW.reviewer)
  THEN RAISE(ABORT,'independent_review_required') END;
 SELECT CASE WHEN NEW.decision='approve' AND NOT EXISTS(SELECT 1 FROM operating_requests p JOIN operating_active_deposits a ON a.id=p.account_id
   JOIN users u ON u.id=p.proposer AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
   WHERE p.id=NEW.request_id AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id) AND
    ((p.kind='fund' AND a.owner_id=p.proposer) OR (p.kind='expense' AND a.owner_id NOT IN (NEW.reviewer,p.proposer)
    AND EXISTS(SELECT 1 FROM operating_budgets f WHERE f.book=a.book AND f.currency=a.currency))))
  THEN RAISE(ABORT,'operating_ineligible') END;
END;
CREATE TRIGGER operating_budget_guard BEFORE INSERT ON operating_budgets BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM operating_requests p JOIN operating_decisions d ON d.request_id=p.id AND d.decision='approve'
  JOIN accounts a ON a.id=p.account_id JOIN accounts b ON b.id=p.id AND b.kind='fund' AND b.owner_id IS NULL
  WHERE p.kind='fund' AND a.book=NEW.book AND a.currency=NEW.currency AND p.id=NEW.account_id)
  THEN RAISE(ABORT,'operating_ineligible') END;
END;
CREATE VIEW operating_settlement_plan AS
 SELECT d.id,d.reviewer AS actor,CASE p.kind WHEN 'expense' THEN 'operating_expense_paid' ELSE 'operating_budget_fund' END AS event_type,
 a.book,a.currency,CASE p.kind WHEN 'fund' THEN a.id ELSE b.account_id END AS debit,
 CASE p.kind WHEN 'fund' THEN b.account_id ELSE a.id END AS credit,p.amount_minor
 FROM operating_decisions d JOIN operating_requests p ON p.id=d.request_id
 JOIN accounts a ON a.id=p.account_id JOIN operating_budgets b ON b.book=a.book AND b.currency=a.currency
 WHERE d.decision='approve';
CREATE TRIGGER operating_settlement_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('operating_budget_fund','operating_expense_paid') BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM operating_settlement_plan s WHERE s.id=NEW.id AND s.actor=NEW.actor AND s.event_type=NEW.event_type
  AND json_array_length(NEW.pairs)=1 AND json_extract(NEW.pairs,'$[0].id')=s.id
  AND json_extract(NEW.pairs,'$[0].book')=s.book AND json_extract(NEW.pairs,'$[0].currency')=s.currency
  AND json_extract(NEW.pairs,'$[0].debit')=s.debit AND json_extract(NEW.pairs,'$[0].credit')=s.credit
  AND json_extract(NEW.pairs,'$[0].amount')=s.amount_minor)
  THEN RAISE(ABORT,'operating_invalid_settlement') END;
END;
CREATE TRIGGER operating_approve AFTER INSERT ON operating_decisions WHEN NEW.decision='approve' BEGIN
 INSERT INTO accounts(id,book,currency,kind)
 SELECT p.id,a.book,a.currency,'fund' FROM operating_requests p JOIN accounts a ON a.id=p.account_id WHERE p.id=NEW.request_id
 AND p.kind='fund' AND NOT EXISTS (SELECT 1 FROM operating_budgets b WHERE b.book=a.book AND b.currency=a.currency);
 INSERT INTO operating_budgets(book,currency,account_id)
 SELECT a.book,a.currency,p.id FROM operating_requests p JOIN accounts a ON a.id=p.account_id WHERE p.id=NEW.request_id
 AND p.kind='fund' AND NOT EXISTS (SELECT 1 FROM operating_budgets b WHERE b.book=a.book AND b.currency=a.currency);
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,event_type,actor,json_array(json_object('id',id,'book',book,'currency',currency,'debit',debit,'credit',credit,'amount',amount_minor))
 FROM operating_settlement_plan WHERE id=NEW.id;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM settlement_batches WHERE id=NEW.id AND event_type IN ('operating_budget_fund','operating_expense_paid'))
  THEN RAISE(ABORT,'operating_invalid_settlement') END;
END;
CREATE TRIGGER operating_budgets_other_batch BEFORE INSERT ON settlement_batches WHEN NEW.event_type NOT IN ('operating_budget_fund','operating_expense_paid') AND EXISTS(
 SELECT 1 FROM json_each(NEW.pairs) j JOIN operating_budgets f ON f.account_id IN (json_extract(j.value,'$.credit'),json_extract(j.value,'$.debit')))
 BEGIN SELECT RAISE(ABORT,'isolated_operating_budget'); END;
CREATE TRIGGER operating_budgets_other_pair BEFORE INSERT ON ledger_pairs WHEN EXISTS (
 SELECT 1 FROM operating_budgets b WHERE b.account_id IN (NEW.debit,NEW.credit))
 BEGIN SELECT RAISE(ABORT,'isolated_operating_budget'); END;
CREATE TRIGGER operating_requests_no_update BEFORE UPDATE ON operating_requests BEGIN SELECT RAISE(ABORT,'immutable operating request'); END;
CREATE TRIGGER operating_requests_no_delete BEFORE DELETE ON operating_requests BEGIN SELECT RAISE(ABORT,'immutable operating request'); END;
CREATE TRIGGER operating_decisions_no_update BEFORE UPDATE ON operating_decisions BEGIN SELECT RAISE(ABORT,'immutable operating decision'); END;
CREATE TRIGGER operating_decisions_no_delete BEFORE DELETE ON operating_decisions BEGIN SELECT RAISE(ABORT,'immutable operating decision'); END;
CREATE TRIGGER operating_budgets_no_update BEFORE UPDATE ON operating_budgets BEGIN SELECT RAISE(ABORT,'immutable operating budget'); END;
CREATE TRIGGER operating_budgets_no_delete BEFORE DELETE ON operating_budgets BEGIN SELECT RAISE(ABORT,'immutable operating budget'); END;

CREATE VIEW operating_request_resource AS
 SELECT p.id,p.kind,p.category,p.reference,p.account_id,p.proposer,d.reviewer,p.reason,d.reason AS outcome_reason,p.created_at,
 d.created_at AS decided_at,a.book,a.currency,p.amount_minor,bal.balance AS budget_balance_minor,
 CASE WHEN s.id IS NOT NULL THEN 'settled' WHEN d.decision='reject' THEN 'rejected' ELSE 'pending' END AS status,
 s.id AS settlement_id FROM operating_requests p JOIN accounts a ON a.id=p.account_id LEFT JOIN operating_decisions d ON d.request_id=p.id
 LEFT JOIN settlement_batches s ON s.id=d.id LEFT JOIN operating_budgets bud ON bud.book=a.book AND bud.currency=a.currency
 LEFT JOIN account_balances bal ON bal.id=bud.account_id;

DROP INDEX control_report_settlements;
CREATE INDEX control_report_settlements ON settlement_batches(created_at,id)
 WHERE event_type IN ('payment_capture','payment_refund','payment_partial_return','payment_chargeback',
 'merchant_fee','terminal_fee','tariff_subscription_charge','company_formation','bank_application_fee','share_listing_fee',
 'acquiring_fee_allocation','acquiring_fee_recoup','operating_expense_paid');
