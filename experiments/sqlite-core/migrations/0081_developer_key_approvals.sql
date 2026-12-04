-- A staff approval authorizes an existing user to exercise their own account MFA.
-- It is never a credential and contains neither the resulting key nor its token hash.
CREATE TABLE developer_key_approvals (
 id TEXT PRIMARY KEY NOT NULL,
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 approved_by TEXT NOT NULL,
 scope TEXT NOT NULL CHECK(scope IN ('accounts:read','history:read')),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','redeemed','revoked','expired')),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 expires_at INTEGER NOT NULL CHECK(expires_at>created_at AND expires_at<=created_at+86400),
 finished_at INTEGER,
 redeemed_key_id TEXT,
 CHECK((status='pending' AND finished_at IS NULL AND redeemed_key_id IS NULL)
    OR (status IN ('expired','revoked') AND finished_at IS NOT NULL AND redeemed_key_id IS NULL)
    OR (status='redeemed' AND finished_at IS NOT NULL AND finished_at<expires_at AND redeemed_key_id IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX developer_pending_approval ON developer_key_approvals(user_id,scope) WHERE status='pending';
CREATE INDEX developer_approvals_owner ON developer_key_approvals(approved_by,created_at DESC);
CREATE INDEX developer_approvals_date ON developer_key_approvals(created_at DESC,id);
-- Revocation due to identity/security changes is irreversible for this grant.
CREATE TRIGGER developer_approval_user_changed
 AFTER UPDATE OF password_hash,telegram_only,email_verified,email,deleted_at,deletion_due_at ON users
 WHEN NEW.password_hash IS NOT OLD.password_hash OR NEW.telegram_only IS NOT OLD.telegram_only
 OR NEW.email_verified IS NOT OLD.email_verified OR NEW.email IS NOT OLD.email
 OR NEW.deleted_at IS NOT OLD.deleted_at OR NEW.deletion_due_at IS NOT OLD.deletion_due_at
 BEGIN
   UPDATE developer_key_approvals SET status='revoked',finished_at=unixepoch()
   WHERE user_id=OLD.id AND status='pending' AND expires_at>unixepoch();
 END;
CREATE TRIGGER developer_approval_factor_removed AFTER DELETE ON mfa_factors BEGIN
 UPDATE developer_key_approvals SET status='revoked',finished_at=unixepoch()
 WHERE user_id=OLD.user_id AND status='pending' AND expires_at>unixepoch();
END;
CREATE TRIGGER developer_approval_factor_changed AFTER UPDATE OF id,sealed ON mfa_factors
 WHEN NEW.id IS NOT OLD.id OR NEW.sealed IS NOT OLD.sealed BEGIN
 UPDATE developer_key_approvals SET status='revoked',finished_at=unixepoch()
 WHERE user_id=OLD.user_id AND status='pending' AND expires_at>unixepoch();
END;
CREATE TRIGGER developer_approval_user_suspended AFTER INSERT ON admin_suspensions BEGIN
 UPDATE developer_key_approvals SET status='revoked',finished_at=unixepoch()
 WHERE user_id=NEW.user_id AND status='pending' AND expires_at>unixepoch();
END;
