-- Version-pinned previews; one supported settings bundle, no arbitrary keys.
CREATE TABLE control_scenarios (
 id TEXT PRIMARY KEY NOT NULL,
 requested_by TEXT NOT NULL REFERENCES users(id),
 profile TEXT NOT NULL CHECK(profile IN ('standard','extra_review','pause_estimated')),
 base_version INTEGER NOT NULL CHECK(base_version BETWEEN 0 AND 999999999),
 before_enabled INTEGER NOT NULL CHECK(before_enabled IN (0,1)),
 before_hold_seconds INTEGER NOT NULL CHECK(before_hold_seconds BETWEEN 60 AND 3600 AND before_hold_seconds%60=0),
 after_enabled INTEGER NOT NULL CHECK(after_enabled IN (0,1)),
 after_hold_seconds INTEGER NOT NULL CHECK(after_hold_seconds BETWEEN 60 AND 3600 AND after_hold_seconds%60=0),
 state TEXT NOT NULL DEFAULT 'planned' CHECK(state IN ('planned','applied','cancelled')),
 applied_version INTEGER,
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 expires_at INTEGER NOT NULL DEFAULT(unixepoch()+3600),
 resolved_at INTEGER,
 CHECK(expires_at=created_at+3600),
 CHECK((state='planned')=(resolved_at IS NULL)),
 CHECK((state='applied')=(applied_version IS NOT NULL)),
 CHECK(applied_version IS NULL OR applied_version=base_version+1),
 CHECK(before_enabled<>after_enabled OR before_hold_seconds<>after_hold_seconds),
 CHECK((profile='standard' AND after_enabled=1 AND after_hold_seconds=900)
    OR (profile='extra_review' AND after_enabled=1 AND after_hold_seconds=1800)
    OR (profile='pause_estimated' AND after_enabled=0 AND after_hold_seconds=before_hold_seconds))
) STRICT;
CREATE INDEX control_scenarios_recent ON control_scenarios(requested_by,created_at DESC);
CREATE TRIGGER control_scenario_guard_update BEFORE UPDATE ON control_scenarios BEGIN
 SELECT CASE WHEN OLD.state<>'planned' OR NEW.state NOT IN ('applied','cancelled') OR NEW.id<>OLD.id
  OR NEW.requested_by<>OLD.requested_by OR NEW.profile<>OLD.profile OR NEW.base_version<>OLD.base_version
  OR NEW.before_enabled<>OLD.before_enabled OR NEW.before_hold_seconds<>OLD.before_hold_seconds
  OR NEW.after_enabled<>OLD.after_enabled OR NEW.after_hold_seconds<>OLD.after_hold_seconds
  OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at
  OR (NEW.state='applied' AND OLD.expires_at<=unixepoch())
  THEN RAISE(ABORT,'invalid scenario transition') END;
 SELECT CASE WHEN NEW.state='applied' AND NOT EXISTS(
  SELECT 1 FROM issuer_authorization_setting_events e JOIN issuer_authorization_settings i ON i.bank_id=e.bank_id AND i.version=e.version
  WHERE e.bank_id='velora' AND e.version=NEW.applied_version AND e.actor=OLD.requested_by
    AND e.enabled=OLD.after_enabled AND e.hold_seconds=OLD.after_hold_seconds
    AND i.enabled=OLD.after_enabled AND i.hold_seconds=OLD.after_hold_seconds
 ) THEN RAISE(ABORT,'missing scenario policy event') END;
END;
CREATE TRIGGER control_scenario_guard_delete BEFORE DELETE ON control_scenarios
BEGIN SELECT RAISE(ABORT,'immutable scenario history'); END;
