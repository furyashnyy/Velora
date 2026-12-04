-- Binding epochs are NOT subscriptions. No existing customer is opted in.
CREATE TABLE campaign_channel_bindings (
 user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 channel TEXT NOT NULL CHECK(channel IN ('email','telegram')),
 epoch TEXT NOT NULL DEFAULT(lower(hex(randomblob(16)))),
 PRIMARY KEY(user_id,channel)
) STRICT;
CREATE TABLE campaign_channel_consents (
 user_id TEXT NOT NULL, channel TEXT NOT NULL,
 grant_id TEXT NOT NULL UNIQUE, binding_epoch TEXT NOT NULL,
 opted_at INTEGER NOT NULL DEFAULT(unixepoch()),
 PRIMARY KEY(user_id,channel),
 FOREIGN KEY(user_id,channel) REFERENCES campaign_channel_bindings(user_id,channel) ON DELETE CASCADE
) STRICT;
INSERT INTO campaign_channel_bindings(user_id,channel)
 SELECT id,'email' FROM users WHERE email IS NOT NULL AND email_verified=1
 UNION ALL SELECT user_id,'telegram' FROM telegram_links;
CREATE TRIGGER campaign_email_insert AFTER INSERT ON users WHEN NEW.email_verified=1 AND NEW.email IS NOT NULL BEGIN
 INSERT INTO campaign_channel_bindings(user_id,channel) VALUES(NEW.id,'email');
END;
CREATE TRIGGER campaign_email_rebind AFTER UPDATE OF email,email_verified ON users
WHEN OLD.email IS NOT NEW.email OR OLD.email_verified IS NOT NEW.email_verified BEGIN
 DELETE FROM campaign_channel_consents WHERE user_id=OLD.id AND channel='email';
 DELETE FROM campaign_channel_bindings WHERE user_id=OLD.id AND channel='email';
 INSERT INTO campaign_channel_bindings(user_id,channel)
 SELECT NEW.id,'email' WHERE NEW.email_verified=1 AND NEW.email IS NOT NULL;
END;
CREATE TRIGGER campaign_telegram_bind AFTER INSERT ON telegram_links BEGIN
 INSERT INTO campaign_channel_bindings(user_id,channel) VALUES(NEW.user_id,'telegram');
END;
CREATE TRIGGER campaign_telegram_unbind AFTER DELETE ON telegram_links BEGIN
 DELETE FROM campaign_channel_consents WHERE user_id=OLD.user_id AND channel='telegram';
 DELETE FROM campaign_channel_bindings WHERE user_id=OLD.user_id AND channel='telegram';
END;
CREATE TRIGGER campaign_telegram_rebind AFTER UPDATE OF user_id,telegram_id ON telegram_links
WHEN OLD.user_id<>NEW.user_id OR OLD.telegram_id<>NEW.telegram_id BEGIN
 DELETE FROM campaign_channel_consents WHERE user_id=OLD.user_id AND channel='telegram';
 DELETE FROM campaign_channel_bindings WHERE user_id=OLD.user_id AND channel='telegram';
 INSERT INTO campaign_channel_bindings(user_id,channel) VALUES(NEW.user_id,'telegram');
END;
CREATE VIEW current_campaign_grants AS
 SELECT g.user_id,g.channel,g.grant_id FROM campaign_channel_consents g JOIN campaign_channel_bindings b ON b.user_id=g.user_id AND b.channel=g.channel AND b.epoch=g.binding_epoch JOIN users u ON u.id=g.user_id
 WHERE u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
 AND NOT EXISTS(SELECT 1 FROM admin_principals p WHERE p.user_id=u.id)
 AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
 AND ((g.channel='email' AND u.email IS NOT NULL AND u.email_verified=1)
 OR (g.channel='telegram' AND EXISTS(SELECT 1 FROM telegram_links t WHERE t.user_id=u.id)));
ALTER TABLE control_notice_campaigns ADD COLUMN channel TEXT NOT NULL DEFAULT 'internal' CHECK(channel IN ('internal','email','telegram'));
ALTER TABLE control_notice_campaign_recipients ADD COLUMN consent_snapshot TEXT;
ALTER TABLE control_notice_deliveries ADD COLUMN campaign_grant TEXT;
ALTER TABLE control_notice_deliveries ADD COLUMN campaign_skip_reason TEXT CHECK(campaign_skip_reason IN ('consent_or_binding_changed','campaigns_disabled'));
CREATE INDEX control_campaign_delivery_grant ON control_notice_deliveries(campaign_grant) WHERE campaign_grant IS NOT NULL;
CREATE TRIGGER campaign_consent_binding_guard BEFORE INSERT ON campaign_channel_consents WHEN NOT EXISTS(
 SELECT 1 FROM campaign_channel_bindings b WHERE b.user_id=NEW.user_id AND b.channel=NEW.channel AND b.epoch=NEW.binding_epoch
) BEGIN SELECT RAISE(ABORT,'stale campaign binding'); END;
CREATE TRIGGER campaign_consent_immutable BEFORE UPDATE ON campaign_channel_consents BEGIN
 SELECT RAISE(ABORT,'replace campaign consent through opt-out and opt-in');
END;
CREATE TRIGGER campaign_revoked AFTER DELETE ON campaign_channel_consents BEGIN
 UPDATE campaign_channel_bindings SET epoch=lower(hex(randomblob(16))) WHERE user_id=OLD.user_id AND channel=OLD.channel;
 UPDATE control_notice_deliveries SET state='cancelled',campaign_skip_reason='consent_or_binding_changed',updated_at=unixepoch()
 WHERE campaign_grant=OLD.grant_id AND state IN ('queued','retry');
END;
CREATE TRIGGER campaign_channel_immutable BEFORE UPDATE OF channel ON control_notice_campaigns WHEN NEW.channel<>OLD.channel BEGIN
 SELECT RAISE(ABORT,'immutable campaign channel');
END;
CREATE TRIGGER campaign_target_consent BEFORE INSERT ON control_notice_campaign_recipients WHEN
 NOT EXISTS(SELECT 1 FROM control_notice_campaigns c WHERE c.id=NEW.campaign_id AND (
 (c.channel='internal' AND NEW.consent_snapshot IS NULL) OR EXISTS(SELECT 1 FROM current_campaign_grants g WHERE g.channel=c.channel AND g.user_id=NEW.recipient AND g.grant_id=NEW.consent_snapshot))) BEGIN
 SELECT RAISE(ABORT,'campaign consent missing');
END;
CREATE TRIGGER campaign_target_consent_immutable BEFORE UPDATE OF consent_snapshot ON control_notice_campaign_recipients WHEN NEW.consent_snapshot IS NOT OLD.consent_snapshot BEGIN
 SELECT RAISE(ABORT,'immutable campaign consent snapshot');
END;
CREATE TRIGGER campaign_delivery_matches_preview BEFORE INSERT ON control_notice_deliveries WHEN
 (NEW.campaign_grant IS NOT NULL OR EXISTS(SELECT 1 FROM control_notice_campaign_recipients WHERE notice_id=NEW.notice_id))
 AND NOT EXISTS(SELECT 1 FROM control_notice_campaign_recipients r JOIN control_notice_campaigns c ON c.id=r.campaign_id JOIN current_campaign_grants g ON g.user_id=r.recipient AND g.channel=c.channel AND g.grant_id=r.consent_snapshot
 WHERE r.notice_id=NEW.notice_id AND r.status='in_inbox' AND c.state='planned' AND c.channel=NEW.channel AND g.grant_id=NEW.campaign_grant) BEGIN
 SELECT RAISE(ABORT,'campaign delivery requires current pinned consent');
END;
CREATE TRIGGER campaign_delivery_identity_immutable BEFORE UPDATE OF channel,notice_id,campaign_grant ON control_notice_deliveries
WHEN NEW.channel<>OLD.channel OR NEW.notice_id<>OLD.notice_id OR NEW.campaign_grant IS NOT OLD.campaign_grant BEGIN
 SELECT RAISE(ABORT,'immutable notice delivery');
END;
