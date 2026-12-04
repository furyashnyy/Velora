-- Purpose-specific sessions minted only by validated Mini App launch and fresh MFA.
-- These hashes can never authenticate to the bank, Mini banking, or developer APIs.
CREATE TABLE control_mini_sessions (
 token_hash BLOB PRIMARY KEY NOT NULL CHECK(length(token_hash)=32),
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 telegram_id INTEGER NOT NULL CHECK(telegram_id>0),
 factor_id TEXT NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 expires_at INTEGER NOT NULL CHECK(expires_at>created_at AND expires_at<=created_at+300)
) STRICT;
CREATE INDEX control_mini_sessions_user ON control_mini_sessions(user_id,expires_at);
CREATE TABLE control_mini_proofs (
 proof_hash BLOB PRIMARY KEY NOT NULL CHECK(length(proof_hash)=32),
 expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX control_mini_proofs_expiry ON control_mini_proofs(expires_at);
DELETE FROM control_stepups;

CREATE TRIGGER control_mini_user_changed AFTER UPDATE OF password_hash,telegram_only,email_verified,email,deleted_at,deletion_due_at ON users
WHEN OLD.password_hash IS NOT NEW.password_hash OR OLD.telegram_only IS NOT NEW.telegram_only
 OR OLD.email_verified IS NOT NEW.email_verified OR OLD.email IS NOT NEW.email
 OR OLD.deleted_at IS NOT NEW.deleted_at OR OLD.deletion_due_at IS NOT NEW.deletion_due_at
BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.id;
END;
CREATE TRIGGER control_mini_link_removed AFTER DELETE ON telegram_links BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_link_changed AFTER UPDATE OF user_id,telegram_id ON telegram_links
WHEN OLD.telegram_id IS NOT NEW.telegram_id OR OLD.user_id IS NOT NEW.user_id BEGIN
 DELETE FROM control_mini_sessions WHERE user_id IN (OLD.user_id,NEW.user_id);
END;
CREATE TRIGGER control_mini_consent_removed AFTER DELETE ON mini_consents BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_factor_removed AFTER DELETE ON mfa_factors BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_factor_changed AFTER UPDATE OF id,sealed ON mfa_factors
WHEN OLD.id IS NOT NEW.id OR OLD.sealed IS NOT NEW.sealed BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_role_changed AFTER UPDATE OF role ON control_memberships
WHEN OLD.role IS NOT NEW.role BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_role_removed AFTER DELETE ON control_memberships BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_grant_added AFTER INSERT ON control_grants BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=NEW.user_id;
END;
CREATE TRIGGER control_mini_grant_removed AFTER DELETE ON control_grants BEGIN
 DELETE FROM control_mini_sessions WHERE user_id=OLD.user_id;
END;
CREATE TRIGGER control_mini_grant_updated AFTER UPDATE ON control_grants BEGIN
 DELETE FROM control_mini_sessions WHERE user_id IN (OLD.user_id,NEW.user_id);
END;
