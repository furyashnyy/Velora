-- Keep runtime guards and legacy restrictions, without claiming a Telegram
-- identity for the new authenticated administrator. These are control-plane
-- restrictions, not monetary holds and not a change to transaction accounting.
PRAGMA legacy_alter_table=ON;
CREATE TABLE control_suspensions_replacement(
 user_id TEXT PRIMARY KEY NOT NULL REFERENCES users(id),
 telegram_admin_id INTEGER CHECK(telegram_admin_id>0),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 actor_id TEXT REFERENCES users(id),
 CHECK((telegram_admin_id IS NULL)<>(actor_id IS NULL))
) STRICT;
INSERT INTO control_suspensions_replacement(user_id,telegram_admin_id,created_at)
 SELECT user_id,telegram_admin_id,created_at FROM admin_suspensions;
DROP TABLE admin_suspensions;
ALTER TABLE control_suspensions_replacement RENAME TO admin_suspensions;

CREATE TABLE control_card_locks_replacement(
 card_id TEXT PRIMARY KEY NOT NULL REFERENCES virtual_cards(id),
 telegram_admin_id INTEGER CHECK(telegram_admin_id>0),
 reason TEXT NOT NULL CHECK(length(reason) BETWEEN 5 AND 500),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 actor_id TEXT REFERENCES users(id),
 CHECK((telegram_admin_id IS NULL)<>(actor_id IS NULL))
) STRICT;
INSERT INTO control_card_locks_replacement(card_id,telegram_admin_id,reason,created_at)
 SELECT card_id,telegram_admin_id,reason,created_at FROM admin_card_locks;
DROP TABLE admin_card_locks;
ALTER TABLE control_card_locks_replacement RENAME TO admin_card_locks;
PRAGMA legacy_alter_table=OFF;
