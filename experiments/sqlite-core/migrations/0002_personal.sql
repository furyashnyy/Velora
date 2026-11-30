-- Personal metadata port, no money mutations. A posting reference must belong to its owner.
CREATE TABLE personal_budgets (
 user_id TEXT NOT NULL REFERENCES users(id), id TEXT NOT NULL,
 label TEXT NOT NULL CHECK(length(trim(label)) BETWEEN 1 AND 48),
 currency TEXT NOT NULL REFERENCES currencies(code), event_type TEXT NOT NULL CHECK(event_type IN ('shop_purchase','transfer','rtgs','money_request','insurance_premium','loan_interest')),
 limit_minor INTEGER NOT NULL CHECK(limit_minor BETWEEN 1 AND 1000000000000),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()), PRIMARY KEY(user_id,id), UNIQUE(user_id,currency,event_type)
) STRICT;
CREATE TABLE personal_contacts (
 user_id TEXT NOT NULL REFERENCES users(id), account_id TEXT NOT NULL REFERENCES accounts(id),
 label TEXT NOT NULL CHECK(length(trim(label)) BETWEEN 1 AND 48), created_at INTEGER NOT NULL DEFAULT(unixepoch()), PRIMARY KEY(user_id,account_id)
) STRICT;
CREATE TABLE personal_posting_notes (
 user_id TEXT NOT NULL REFERENCES users(id), journal_id TEXT NOT NULL REFERENCES ledger_pairs(id), account_id TEXT NOT NULL REFERENCES accounts(id),
 category TEXT NOT NULL CHECK(length(category)<=48), note TEXT NOT NULL CHECK(length(note)<=240),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch()), PRIMARY KEY(user_id,journal_id,account_id), CHECK(length(trim(category))+length(trim(note))>0)
) STRICT;
CREATE TABLE payment_templates (
 user_id TEXT NOT NULL REFERENCES users(id), id TEXT NOT NULL, label TEXT NOT NULL CHECK(length(trim(label)) BETWEEN 1 AND 48), recipient TEXT NOT NULL REFERENCES accounts(id),
 amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000), updated_at INTEGER NOT NULL DEFAULT(unixepoch()), PRIMARY KEY(user_id,id), UNIQUE(user_id,label)
) STRICT;
CREATE TRIGGER budget_guard_insert BEFORE INSERT ON personal_budgets BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM accounts WHERE owner_id=NEW.user_id AND currency=NEW.currency) THEN RAISE(ABORT,'planning_invalid') END;
 SELECT CASE WHEN (SELECT count(*) FROM personal_budgets WHERE user_id=NEW.user_id)>=30 THEN RAISE(ABORT,'planning_limit') END;
END;
CREATE TRIGGER budget_guard_update BEFORE UPDATE ON personal_budgets BEGIN
 SELECT CASE WHEN NEW.user_id<>OLD.user_id OR NEW.id<>OLD.id OR NEW.currency<>OLD.currency OR NEW.event_type<>OLD.event_type THEN RAISE(ABORT,'planning_invalid') END;
END;
CREATE VIEW eligible_recipients AS SELECT id,owner_id,book,currency FROM accounts WHERE kind='deposit' AND book='velora' AND currency='SIM:VLR';
CREATE TRIGGER contact_guard_insert BEFORE INSERT ON personal_contacts BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM eligible_recipients WHERE id=NEW.account_id AND owner_id<>NEW.user_id) THEN RAISE(ABORT,'recipient_unavailable') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM personal_contacts WHERE user_id=NEW.user_id AND account_id=NEW.account_id) AND (SELECT count(*) FROM personal_contacts WHERE user_id=NEW.user_id)>=50 THEN RAISE(ABORT,'planning_limit') END;
END;
CREATE TRIGGER contact_guard_update BEFORE UPDATE ON personal_contacts BEGIN
 SELECT CASE WHEN NEW.user_id<>OLD.user_id OR NEW.account_id<>OLD.account_id THEN RAISE(ABORT,'planning_invalid') END;
END;
CREATE VIEW owned_postings AS SELECT a.owner_id AS user_id,j.id AS journal_id,a.id AS account_id,a.book AS bank,j.event_type,j.currency,p.amount,j.created_at FROM postings p JOIN accounts a ON a.id=p.account_id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id IS NOT NULL;
CREATE TRIGGER note_guard_insert BEFORE INSERT ON personal_posting_notes BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM owned_postings WHERE user_id=NEW.user_id AND journal_id=NEW.journal_id AND account_id=NEW.account_id) THEN RAISE(ABORT,'planning_not_found') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM personal_posting_notes WHERE user_id=NEW.user_id AND journal_id=NEW.journal_id AND account_id=NEW.account_id) AND (SELECT count(*) FROM personal_posting_notes WHERE user_id=NEW.user_id)>=2000 THEN RAISE(ABORT,'planning_limit') END;
END;
CREATE TRIGGER note_guard_update BEFORE UPDATE ON personal_posting_notes BEGIN
 SELECT CASE WHEN NEW.user_id<>OLD.user_id OR NEW.journal_id<>OLD.journal_id OR NEW.account_id<>OLD.account_id THEN RAISE(ABORT,'planning_invalid') END;
END;
CREATE TRIGGER template_guard_insert BEFORE INSERT ON payment_templates BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM eligible_recipients WHERE id=NEW.recipient AND owner_id<>NEW.user_id) THEN RAISE(ABORT,'recipient_unavailable') END;
 SELECT CASE WHEN (SELECT count(*) FROM payment_templates WHERE user_id=NEW.user_id)>=30 THEN RAISE(ABORT,'workspace_limit') END;
END;
CREATE TRIGGER template_guard_update BEFORE UPDATE ON payment_templates BEGIN
 SELECT CASE WHEN NEW.user_id<>OLD.user_id OR NEW.id<>OLD.id THEN RAISE(ABORT,'workspace_invalid') END;
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM eligible_recipients WHERE id=NEW.recipient AND owner_id<>NEW.user_id) THEN RAISE(ABORT,'recipient_unavailable') END;
END;
CREATE VIEW budget_usage AS SELECT b.*,CAST(COALESCE((SELECT sum(-p.amount) FROM owned_postings p WHERE p.user_id=b.user_id AND p.currency=b.currency AND p.event_type=b.event_type AND p.amount<0 AND p.created_at>=unixepoch('now','start of month') AND p.created_at<unixepoch('now','start of month','+1 month')),0) AS TEXT) AS used_minor FROM personal_budgets b;
