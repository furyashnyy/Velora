-- Administrative operations retain their actual Telegram identity and the linked
-- ledger actor. Existing financial history and migration checksums are unchanged.
CREATE TABLE admin_operations(
 seq INTEGER PRIMARY KEY,
 operation_id TEXT NOT NULL UNIQUE,
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 target_kind TEXT NOT NULL CHECK(target_kind IN ('user','bank','system')),
 target_id TEXT NOT NULL,
 target_label TEXT NOT NULL,
 action TEXT NOT NULL,
 fields TEXT NOT NULL CHECK(json_valid(fields)),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX admin_operations_time ON admin_operations(created_at DESC,seq DESC);
CREATE TRIGGER admin_operations_no_update BEFORE UPDATE ON admin_operations BEGIN SELECT RAISE(ABORT,'immutable admin operation'); END;
CREATE TRIGGER admin_operations_no_delete BEFORE DELETE ON admin_operations BEGIN SELECT RAISE(ABORT,'immutable admin operation'); END;
CREATE TABLE admin_bank_reviews(
 application_id TEXT PRIMARY KEY REFERENCES bank_applications(id),
 reviewer TEXT NOT NULL REFERENCES users(id),
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 decision TEXT NOT NULL CHECK(decision IN ('approve','reject')),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 500)
) STRICT;
CREATE TRIGGER admin_bank_reviews_no_update BEFORE UPDATE ON admin_bank_reviews BEGIN SELECT RAISE(ABORT,'immutable admin review'); END;
CREATE TRIGGER admin_bank_reviews_no_delete BEFORE DELETE ON admin_bank_reviews BEGIN SELECT RAISE(ABORT,'immutable admin review'); END;
DROP TRIGGER bank_decision_guard;
CREATE TRIGGER bank_decision_guard BEFORE INSERT ON bank_decisions BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM bank_applications a WHERE a.id=NEW.application_id AND a.status='under_review' AND ((NEW.decision='cancel' AND a.founder=NEW.reviewer) OR (NEW.decision<>'cancel' AND a.founder<>NEW.reviewer AND (EXISTS(SELECT 1 FROM regulator_members WHERE user_id=NEW.reviewer) OR EXISTS(SELECT 1 FROM admin_bank_reviews r WHERE r.application_id=NEW.application_id AND r.reviewer=NEW.reviewer AND r.decision=NEW.decision AND r.reason=NEW.reason)))) AND (SELECT balance FROM account_balances WHERE id=a.capital_account)=a.capital AND (SELECT balance FROM account_balances WHERE id=a.collateral_account)=a.collateral) THEN RAISE(ABORT,'bank decision forbidden or final') END;
 SELECT CASE WHEN NEW.decision='approve' AND EXISTS(SELECT 1 FROM bank_applications a JOIN institutions i ON lower(i.name)=lower(a.name) WHERE a.id=NEW.application_id) THEN RAISE(ABORT,'bank name taken') END;
 SELECT CASE WHEN NEW.decision='approve' AND (SELECT -balance FROM account_balances WHERE id=(SELECT asset_id FROM bank_reserve_accounts WHERE bank_id='velora'))<(SELECT capital FROM bank_applications WHERE id=NEW.application_id) THEN RAISE(ABORT,'bank reserves') END;
END;

INSERT INTO settlement_types VALUES ('admin_balance_credit'),('admin_balance_debit');
CREATE TABLE admin_balance_changes(
 id TEXT PRIMARY KEY,
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 reviewer TEXT NOT NULL REFERENCES users(id),
 account_id TEXT NOT NULL REFERENCES accounts(id),
 delta INTEGER NOT NULL CHECK(delta<>0 AND delta BETWEEN -1000000000000 AND 1000000000000),
 before_minor INTEGER NOT NULL CHECK(before_minor>=0),
 after_minor INTEGER NOT NULL CHECK(after_minor>=0 AND after_minor=before_minor+delta),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 500),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TRIGGER admin_balance_changes_no_update BEFORE UPDATE ON admin_balance_changes BEGIN SELECT RAISE(ABORT,'immutable balance change'); END;
CREATE TRIGGER admin_balance_changes_no_delete BEFORE DELETE ON admin_balance_changes BEGIN SELECT RAISE(ABORT,'immutable balance change'); END;
CREATE TRIGGER admin_balance_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('admin_balance_credit','admin_balance_debit') BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM admin_balance_changes c JOIN account_balances a ON a.id=c.account_id
 WHERE c.id=NEW.id AND c.reviewer=NEW.actor AND a.kind='deposit' AND a.balance=c.before_minor AND NEW.event_type=CASE WHEN c.delta>0 THEN 'admin_balance_credit' ELSE 'admin_balance_debit' END
 AND (SELECT COALESCE(sum(CASE WHEN json_extract(p.value,'$.credit')=c.account_id THEN json_extract(p.value,'$.amount') WHEN json_extract(p.value,'$.debit')=c.account_id THEN -json_extract(p.value,'$.amount') ELSE 0 END),0) FROM json_each(NEW.pairs) p)=c.delta
 AND NOT EXISTS(SELECT 1 FROM json_each(NEW.pairs) p JOIN accounts x ON x.id IN (json_extract(p.value,'$.credit'),json_extract(p.value,'$.debit')) WHERE x.kind='deposit' AND x.id<>c.account_id))
 THEN RAISE(ABORT,'invalid admin balance correction') END;
END;
