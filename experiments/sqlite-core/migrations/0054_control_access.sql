-- Isolated authorization for the replacement operator console; no role backfill.
CREATE TABLE control_memberships (
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 role TEXT NOT NULL CHECK(role IN ('owner','operator','auditor')),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE control_grants (
 user_id TEXT NOT NULL REFERENCES control_memberships(user_id) ON DELETE CASCADE,
 permission TEXT NOT NULL CHECK(length(permission) BETWEEN 3 AND 96
  AND permission NOT GLOB '*[^a-z0-9._-]*'
  AND length(permission)-length(replace(permission,'.',''))=1),
 PRIMARY KEY(user_id, permission)
) STRICT;

CREATE TABLE control_bootstrap (
 singleton INTEGER PRIMARY KEY CHECK(singleton=1),
 owner_user_id TEXT NOT NULL,
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE control_stepups (
 token_hash BLOB PRIMARY KEY NOT NULL REFERENCES sessions(token_hash) ON DELETE CASCADE,
 factor_id TEXT NOT NULL,
 expires_at INTEGER NOT NULL
) STRICT;

CREATE TRIGGER control_password_changed AFTER UPDATE OF password_hash,telegram_only,email_verified,deleted_at,deletion_due_at ON users
WHEN OLD.password_hash IS NOT NEW.password_hash OR OLD.telegram_only IS NOT NEW.telegram_only
 OR OLD.email_verified IS NOT NEW.email_verified OR OLD.deleted_at IS NOT NEW.deleted_at
 OR OLD.deletion_due_at IS NOT NEW.deletion_due_at
BEGIN
 DELETE FROM control_stepups WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=NEW.id);
END;
CREATE TRIGGER control_factor_replaced AFTER DELETE ON mfa_factors BEGIN
 DELETE FROM control_stepups WHERE factor_id=OLD.id;
END;
CREATE TRIGGER control_role_changed AFTER UPDATE OF role ON control_memberships
WHEN OLD.role IS NOT NEW.role BEGIN
 DELETE FROM control_stepups WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=OLD.user_id);
END;
CREATE TRIGGER control_role_revoked AFTER DELETE ON control_memberships BEGIN
 DELETE FROM control_stepups WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=OLD.user_id);
END;
CREATE TRIGGER control_grant_created AFTER INSERT ON control_grants BEGIN
 DELETE FROM control_stepups WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=NEW.user_id);
END;
CREATE TRIGGER control_grant_removed AFTER DELETE ON control_grants BEGIN
 DELETE FROM control_stepups WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=OLD.user_id);
END;
CREATE TRIGGER control_grant_updated AFTER UPDATE ON control_grants BEGIN
 DELETE FROM control_stepups WHERE token_hash IN (
  SELECT token_hash FROM sessions WHERE user_id IN (OLD.user_id,NEW.user_id)
 );
END;

-- Intentionally no foreign keys: actor/target snapshots outlive account deletion.
-- No append by clients; application events use the same transaction as the change.
CREATE TABLE control_audit (
 id TEXT PRIMARY KEY NOT NULL,
 actor_user_id TEXT NOT NULL,
 actor_label TEXT NOT NULL,
 actor_role TEXT NOT NULL CHECK(actor_role IN ('owner','operator','auditor')),
 action TEXT NOT NULL CHECK(length(action) BETWEEN 3 AND 96),
 target_kind TEXT NOT NULL CHECK(length(target_kind) BETWEEN 1 AND 64),
 target_id TEXT NOT NULL CHECK(length(target_id) BETWEEN 1 AND 128),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 3 AND 500),
 from_state TEXT CHECK(length(from_state)<=8192),
 to_state TEXT CHECK(length(to_state)<=8192),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX control_audit_time ON control_audit(created_at DESC,id DESC);
CREATE INDEX control_audit_target ON control_audit(target_kind,target_id,created_at DESC);
CREATE TRIGGER control_audit_no_update BEFORE UPDATE ON control_audit BEGIN
 SELECT RAISE(ABORT,'control_audit_append_only');
END;
CREATE TRIGGER control_audit_no_delete BEFORE DELETE ON control_audit BEGIN
 SELECT RAISE(ABORT,'control_audit_append_only');
END;
CREATE TRIGGER control_audit_no_replace BEFORE INSERT ON control_audit
WHEN EXISTS(SELECT 1 FROM control_audit WHERE id=NEW.id) BEGIN
 SELECT RAISE(ABORT,'control_audit_append_only');
END;

CREATE TRIGGER control_factor_updated AFTER UPDATE OF id,sealed ON mfa_factors
WHEN OLD.id IS NOT NEW.id OR OLD.sealed IS NOT NEW.sealed BEGIN
 DELETE FROM control_stepups WHERE factor_id=OLD.id;
END;
