-- Reversible administrative access restriction, independent of account deletion.
-- No balance or journal mutations. Existing and future authentication tokens are covered.
CREATE TABLE admin_suspensions (
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TABLE admin_user_events (
 seq INTEGER PRIMARY KEY,
 telegram_admin_id INTEGER NOT NULL CHECK(telegram_admin_id>0),
 user_id TEXT NOT NULL REFERENCES users(id),
 action TEXT NOT NULL CHECK(action IN ('suspend','unsuspend','revoke_sessions','revoke_mini','revoke_keys','revoke_all')),
 sessions INTEGER NOT NULL DEFAULT 0,
 mini_sessions INTEGER NOT NULL DEFAULT 0,
 api_keys INTEGER NOT NULL DEFAULT 0,
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX admin_user_events_time ON admin_user_events(created_at DESC,seq DESC);
CREATE TRIGGER suspended_web_guard BEFORE INSERT ON sessions
WHEN EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=NEW.user_id)
BEGIN SELECT RAISE(ABORT,'admin_suspended'); END;
CREATE TRIGGER suspended_mini_guard BEFORE INSERT ON mini_sessions
WHEN EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=NEW.user_id)
BEGIN SELECT RAISE(ABORT,'admin_suspended'); END;
CREATE TRIGGER suspended_key_guard BEFORE INSERT ON developer_keys
WHEN EXISTS(SELECT 1 FROM admin_suspensions WHERE user_id=NEW.user_id)
BEGIN SELECT RAISE(ABORT,'admin_suspended'); END;
CREATE TRIGGER suspended_oidc_guard BEFORE INSERT ON telegram_oidc_grants
WHEN EXISTS(SELECT 1 FROM telegram_links l JOIN admin_suspensions a ON a.user_id=l.user_id WHERE l.telegram_id=NEW.telegram_id)
BEGIN SELECT RAISE(ABORT,'admin_suspended'); END;

-- Do not upgrade any legacy read-only owner credentials to write access.
DELETE FROM owner_sessions;
