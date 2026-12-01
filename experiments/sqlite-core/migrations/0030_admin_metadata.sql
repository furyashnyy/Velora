-- Administrator changes to mutable account/bank metadata. Never alter the ledger.
CREATE TABLE admin_edit_events (
 seq INTEGER PRIMARY KEY,
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 target_kind TEXT NOT NULL CHECK(target_kind IN ('user','bank')),
 target_id TEXT NOT NULL,
 target_label TEXT NOT NULL,
 action TEXT NOT NULL CHECK(action IN ('edit_user','edit_bank','edit_staff','edit_product','edit_policy','edit_license')),
 fields TEXT NOT NULL CHECK(json_valid(fields)),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX admin_edit_events_time ON admin_edit_events(created_at DESC,seq DESC);
CREATE TRIGGER admin_edit_events_no_update BEFORE UPDATE ON admin_edit_events BEGIN SELECT RAISE(ABORT,'immutable admin audit'); END;
CREATE TRIGGER admin_edit_events_no_delete BEFORE DELETE ON admin_edit_events BEGIN SELECT RAISE(ABORT,'immutable admin audit'); END;

-- A changed login address must be verified without issuing a new session.
CREATE TABLE admin_email_reverify (
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),
 email TEXT NOT NULL
) STRICT;
CREATE TRIGGER admin_email_reverify_cleanup AFTER UPDATE OF email_verified ON users WHEN NEW.email_verified=1
BEGIN DELETE FROM admin_email_reverify WHERE user_id=NEW.id; END;
CREATE TRIGGER admin_email_reverify_purge AFTER UPDATE OF deleted_at ON users WHEN NEW.deleted_at IS NOT NULL
BEGIN DELETE FROM admin_email_reverify WHERE user_id=NEW.id; END;
