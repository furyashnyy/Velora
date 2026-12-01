-- Non-interactive identities for administrative ledger events. The users FK
-- is retained for compatibility with the immutable accounting/event model.
-- These are NOT customer accounts: no registration, grant, deposit, credentials,
-- Telegram link or game role is created. deleted_at is a login-denial sentinel.
CREATE TABLE admin_principals(
 telegram_admin_id INTEGER PRIMARY KEY CHECK(telegram_admin_id>0),
 user_id TEXT NOT NULL UNIQUE REFERENCES users(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TRIGGER admin_principal_insert_guard BEFORE INSERT ON admin_principals BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM users u WHERE u.id=NEW.user_id AND u.username GLOB 'sysadm_*' AND u.password_hash='$argon2id$disabled-system-principal' AND u.deleted_at IS NOT NULL AND u.telegram_only=1 AND u.email IS NULL AND u.email_verified=0)
 OR EXISTS(SELECT 1 FROM accounts WHERE owner_id=NEW.user_id)
 OR EXISTS(SELECT 1 FROM sessions WHERE user_id=NEW.user_id)
 OR EXISTS(SELECT 1 FROM telegram_links WHERE user_id=NEW.user_id)
 OR EXISTS(SELECT 1 FROM mini_sessions WHERE user_id=NEW.user_id)
 OR EXISTS(SELECT 1 FROM developer_keys WHERE user_id=NEW.user_id)
 OR EXISTS(SELECT 1 FROM regulator_members WHERE user_id=NEW.user_id)
 OR EXISTS(SELECT 1 FROM cb_members WHERE user_id=NEW.user_id)
 THEN RAISE(ABORT,'invalid admin principal') END;
END;
CREATE TRIGGER admin_principal_no_update BEFORE UPDATE ON admin_principals BEGIN SELECT RAISE(ABORT,'immutable admin principal'); END;
CREATE TRIGGER admin_principal_no_delete BEFORE DELETE ON admin_principals BEGIN SELECT RAISE(ABORT,'immutable admin principal'); END;
CREATE TRIGGER admin_principal_user_guard BEFORE UPDATE ON users WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=OLD.id) BEGIN SELECT RAISE(ABORT,'immutable admin principal'); END;
CREATE TRIGGER admin_principal_sessions_guard BEFORE INSERT ON sessions WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_mini_sessions_guard BEFORE INSERT ON mini_sessions WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_developer_keys_guard BEFORE INSERT ON developer_keys WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_telegram_links_guard BEFORE INSERT ON telegram_links WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_accounts_guard BEFORE INSERT ON accounts WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.owner_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_regulator_members_guard BEFORE INSERT ON regulator_members WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_cb_members_guard BEFORE INSERT ON cb_members WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
CREATE TRIGGER admin_principal_bank_staff_guard BEFORE INSERT ON bank_staff WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
-- Preserve separation of duties for any current customer link of the Telegram
-- administrator, even though the recorded reviewer now has a technical UUID.
CREATE TRIGGER admin_bank_review_identity_guard BEFORE INSERT ON admin_bank_reviews
WHEN EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=NEW.reviewer)
BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=NEW.reviewer AND p.telegram_admin_id=NEW.telegram_admin_id)
 OR EXISTS(SELECT 1 FROM bank_applications a JOIN telegram_links l ON l.user_id=a.founder WHERE a.id=NEW.application_id AND l.telegram_id=NEW.telegram_admin_id)
 THEN RAISE(ABORT,'bank decision forbidden or final') END;
END;
CREATE TRIGGER admin_balance_identity_guard BEFORE INSERT ON admin_balance_changes
WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.reviewer)
BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.reviewer AND telegram_admin_id=NEW.telegram_admin_id) THEN RAISE(ABORT,'invalid admin principal') END; END;
CREATE TRIGGER admin_card_identity_guard BEFORE INSERT ON admin_card_events
WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.reviewer)
BEGIN SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.reviewer AND telegram_admin_id=NEW.telegram_admin_id) THEN RAISE(ABORT,'invalid admin principal') END; END;

CREATE TRIGGER admin_principal_support_agents_guard BEFORE INSERT ON support_agents WHEN EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.user_id) BEGIN SELECT RAISE(ABORT,'admin principal cannot act as customer'); END;
-- Owner replies are separately identified; they do not impersonate an assigned agent
-- or require adding the global owner to the ordinary support-agent role.
CREATE TABLE admin_support_replies(
 message_id TEXT PRIMARY KEY NOT NULL,
 ticket TEXT NOT NULL REFERENCES support_tickets(id),
 principal TEXT NOT NULL REFERENCES admin_principals(user_id),
 telegram_admin_id INTEGER NOT NULL REFERENCES admin_principals(telegram_admin_id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TRIGGER admin_support_reply_identity BEFORE INSERT ON admin_support_replies BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM admin_principals WHERE user_id=NEW.principal AND telegram_admin_id=NEW.telegram_admin_id)
 THEN RAISE(ABORT,'invalid admin principal') END;
END;
CREATE TRIGGER admin_support_reply_no_update BEFORE UPDATE ON admin_support_replies BEGIN SELECT RAISE(ABORT,'immutable admin reply'); END;
CREATE TRIGGER admin_support_reply_no_delete BEFORE DELETE ON admin_support_replies BEGIN SELECT RAISE(ABORT,'immutable admin reply'); END;
DROP TRIGGER support_message_guard;
CREATE TRIGGER support_message_guard BEFORE INSERT ON support_messages BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=NEW.ticket AND t.status='open' AND (
 (NEW.sender_kind='customer' AND t.owner_id=NEW.sender)
 OR (NEW.sender_kind='agent' AND ((t.agent_id=NEW.sender AND EXISTS(SELECT 1 FROM support_agents WHERE user_id=NEW.sender))
 OR EXISTS(SELECT 1 FROM admin_support_replies a WHERE a.message_id=NEW.id AND a.ticket=t.id AND a.principal=NEW.sender)))))
 THEN RAISE(ABORT,'support_not_found') END;
 SELECT CASE WHEN (SELECT count(*) FROM support_messages WHERE ticket=NEW.ticket)>=200 THEN RAISE(ABORT,'support_limit') END;
END;
