-- Only immutable in-bank notices are eligible for trusted external channels.
-- The queue stores user foreign keys through the notice, not addresses or Telegram IDs.
CREATE TABLE control_notice_deliveries (
 id TEXT PRIMARY KEY NOT NULL,
 notice_id TEXT NOT NULL REFERENCES control_inbox_notices(id),
 channel TEXT NOT NULL CHECK(channel IN ('email','telegram')),
 state TEXT NOT NULL DEFAULT 'queued' CHECK(state IN ('queued','sending','retry','submitted','rejected','unconfirmed','cancelled')),
 attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 4),
 next_attempt_at INTEGER NOT NULL DEFAULT(unixepoch()),
 lease_until INTEGER,
 result_class TEXT CHECK(result_class IN ('accepted','provider_retry','provider_rejected','transport_unknown','lease_expired','contact_changed','expired')),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 updated_at INTEGER NOT NULL DEFAULT(unixepoch()),
 UNIQUE(notice_id,channel),
 CHECK((state='sending')=(lease_until IS NOT NULL)),
 CHECK(state NOT IN ('submitted','rejected','unconfirmed') OR attempts>0)
) STRICT;
CREATE INDEX control_notice_delivery_due ON control_notice_deliveries(channel,next_attempt_at,id) WHERE state IN ('queued','retry');
CREATE INDEX control_notice_delivery_lease ON control_notice_deliveries(lease_until) WHERE state='sending';
CREATE INDEX control_notice_delivery_throttle ON control_notice_deliveries(channel,created_at);
CREATE TABLE control_notice_attempts (
 delivery_id TEXT NOT NULL REFERENCES control_notice_deliveries(id),
 attempt INTEGER NOT NULL CHECK(attempt BETWEEN 1 AND 4),
 started_at INTEGER NOT NULL DEFAULT(unixepoch()),
 finished_at INTEGER,
 result_class TEXT CHECK(result_class IN ('accepted','provider_retry','provider_rejected','transport_unknown','lease_expired')),
 CHECK((finished_at IS NULL)=(result_class IS NULL)),
 PRIMARY KEY (delivery_id,attempt)
) STRICT;
CREATE TRIGGER control_notice_attempts_immutable BEFORE UPDATE ON control_notice_attempts
WHEN OLD.finished_at IS NOT NULL OR NEW.delivery_id<>OLD.delivery_id OR NEW.attempt<>OLD.attempt OR NEW.started_at<>OLD.started_at
BEGIN SELECT RAISE(ABORT,'immutable delivery attempt'); END;
CREATE TRIGGER control_notice_attempts_no_delete BEFORE DELETE ON control_notice_attempts
BEGIN SELECT RAISE(ABORT,'immutable delivery attempt'); END;
CREATE TRIGGER control_notice_email_change AFTER UPDATE OF email,email_verified ON users
WHEN OLD.email IS NOT NEW.email OR NEW.email_verified=0
BEGIN
 UPDATE control_notice_deliveries SET state='cancelled',result_class='contact_changed',updated_at=unixepoch()
 WHERE channel='email' AND state IN ('queued','retry') AND notice_id IN (SELECT id FROM control_inbox_notices WHERE recipient=NEW.id);
END;
CREATE TRIGGER control_notice_telegram_change AFTER DELETE ON telegram_links BEGIN
 UPDATE control_notice_deliveries SET state='cancelled',result_class='contact_changed',updated_at=unixepoch()
 WHERE channel='telegram' AND state IN ('queued','retry') AND notice_id IN (SELECT id FROM control_inbox_notices WHERE recipient=OLD.user_id);
END;
CREATE TRIGGER control_notice_telegram_changed_id AFTER UPDATE OF telegram_id ON telegram_links WHEN NEW.telegram_id<>OLD.telegram_id BEGIN
 UPDATE control_notice_deliveries SET state='cancelled',result_class='contact_changed',updated_at=unixepoch()
 WHERE channel='telegram' AND state IN ('queued','retry') AND notice_id IN (SELECT id FROM control_inbox_notices WHERE recipient=NEW.user_id);
END;
