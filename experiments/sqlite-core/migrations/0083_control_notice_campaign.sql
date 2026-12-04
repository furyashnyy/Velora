-- Small, explicitly selected campaigns for the internal bank inbox only.
CREATE TABLE control_notice_campaigns (
 id TEXT PRIMARY KEY NOT NULL,
 template_id TEXT NOT NULL REFERENCES control_notice_templates(id),
 template_version INTEGER NOT NULL CHECK(template_version>=1),
 title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 100),
 body TEXT NOT NULL CHECK(length(body) BETWEEN 3 AND 1200),
 requested_by TEXT NOT NULL REFERENCES users(id),
 expected_count INTEGER NOT NULL CHECK(expected_count BETWEEN 1 AND 20),
 state TEXT NOT NULL DEFAULT 'planned' CHECK(state IN ('planned','published','cancelled')),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 expires_at INTEGER NOT NULL DEFAULT(unixepoch()+3600),
 resolved_at INTEGER,
 CHECK(expires_at=created_at+3600),
 CHECK((state='planned')=(resolved_at IS NULL))
) STRICT;
CREATE INDEX control_notice_campaign_owner ON control_notice_campaigns(requested_by,created_at DESC);
CREATE INDEX control_notice_campaign_published ON control_notice_campaigns(resolved_at) WHERE state='published';
CREATE TABLE control_notice_campaign_recipients (
 campaign_id TEXT NOT NULL REFERENCES control_notice_campaigns(id),
 recipient TEXT NOT NULL REFERENCES users(id),
 login_preview TEXT NOT NULL CHECK(length(login_preview) BETWEEN 3 AND 32),
 ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 20),
 status TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','in_inbox','unavailable','recipient_limit')),
 notice_id TEXT UNIQUE REFERENCES control_inbox_notices(id),
 PRIMARY KEY(campaign_id,recipient),
 UNIQUE(campaign_id,ordinal),
 CHECK((status='in_inbox')=(notice_id IS NOT NULL))
) STRICT;
CREATE TRIGGER control_notice_campaign_transition BEFORE UPDATE ON control_notice_campaigns BEGIN
 SELECT CASE WHEN OLD.state<>'planned' OR NEW.state NOT IN ('published','cancelled') OR NEW.id<>OLD.id
  OR NEW.requested_by<>OLD.requested_by OR NEW.template_id<>OLD.template_id OR NEW.template_version<>OLD.template_version
  OR NEW.title<>OLD.title OR NEW.body<>OLD.body OR NEW.expected_count<>OLD.expected_count OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at
  OR (NEW.state='published' AND (
      OLD.expires_at<=unixepoch()
      OR OLD.expected_count<>(SELECT count(*) FROM control_notice_campaign_recipients t WHERE t.campaign_id=OLD.id)
      OR EXISTS(SELECT 1 FROM control_notice_campaign_recipients t WHERE t.campaign_id=OLD.id AND t.status='pending')
  ))
 THEN RAISE(ABORT,'invalid notice campaign transition') END;
END;
CREATE TRIGGER control_notice_campaign_no_delete BEFORE DELETE ON control_notice_campaigns
BEGIN SELECT RAISE(ABORT,'immutable notice campaign'); END;
CREATE TRIGGER control_notice_campaign_recipient_guard BEFORE INSERT ON control_notice_campaign_recipients
WHEN NEW.status<>'pending' OR NOT EXISTS(
 SELECT 1 FROM control_notice_campaigns c WHERE c.id=NEW.campaign_id AND c.state='planned' AND c.expires_at>unixepoch()
  AND NEW.ordinal<=c.expected_count AND c.expected_count>(SELECT count(*) FROM control_notice_campaign_recipients r WHERE r.campaign_id=c.id)
)
BEGIN SELECT RAISE(ABORT,'invalid notice campaign recipient'); END;
CREATE TRIGGER control_notice_campaign_result_guard BEFORE UPDATE ON control_notice_campaign_recipients BEGIN
 SELECT CASE WHEN OLD.status<>'pending' OR NEW.status='pending' OR NEW.campaign_id<>OLD.campaign_id OR NEW.recipient<>OLD.recipient
   OR NEW.login_preview<>OLD.login_preview OR NEW.ordinal<>OLD.ordinal OR NOT EXISTS(
      SELECT 1 FROM control_notice_campaigns c WHERE c.id=OLD.campaign_id AND c.state='planned' AND c.expires_at>unixepoch()
   ) OR (NEW.status='in_inbox' AND NOT EXISTS(
      SELECT 1 FROM control_inbox_notices n JOIN control_notice_campaigns c ON c.id=OLD.campaign_id
      WHERE n.id=NEW.notice_id AND n.recipient=OLD.recipient AND n.template_id=c.template_id
        AND n.template_version=c.template_version AND n.title=c.title AND n.body=c.body AND n.authored_by=c.requested_by
   ))
 THEN RAISE(ABORT,'invalid notice campaign result') END;
END;
CREATE TRIGGER control_notice_campaign_recipient_no_delete BEFORE DELETE ON control_notice_campaign_recipients
BEGIN SELECT RAISE(ABORT,'immutable notice campaign recipient'); END;
