-- Owner-authorised renewal of *future*, already paid acquiring subscriptions.
-- No default authorisations, including for previously accepted subscriptions.
CREATE TABLE subscription_renewal_mandates (
 id TEXT PRIMARY KEY NOT NULL, subscription_id TEXT NOT NULL REFERENCES tariff_subscriptions,
 owner_id TEXT NOT NULL REFERENCES users, plan_id TEXT NOT NULL REFERENCES tariff_subscription_plans,
 version INTEGER NOT NULL, amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 period_days INTEGER NOT NULL CHECK(period_days BETWEEN 7 AND 366),
 first_due INTEGER NOT NULL, max_count INTEGER NOT NULL CHECK(max_count BETWEEN 1 AND 12),
 expires_at INTEGER NOT NULL CHECK(expires_at=first_due+(max_count-1)*period_days*86400+86400),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK(first_due>created_at AND expires_at<=created_at+367*86400)
) STRICT;
CREATE INDEX subscription_renewal_history ON subscription_renewal_mandates(subscription_id,created_at DESC);
CREATE TABLE subscription_renewal_active (
 subscription_id TEXT PRIMARY KEY NOT NULL REFERENCES tariff_subscriptions,
 mandate_id TEXT NOT NULL UNIQUE REFERENCES subscription_renewal_mandates,
 due_at INTEGER NOT NULL, remaining INTEGER NOT NULL CHECK(remaining BETWEEN 1 AND 12)
) STRICT;
CREATE INDEX subscription_renewal_due ON subscription_renewal_active(due_at,mandate_id);
CREATE TABLE subscription_renewal_ends (
 mandate_id TEXT PRIMARY KEY NOT NULL REFERENCES subscription_renewal_mandates,
 status TEXT NOT NULL CHECK(status IN ('revoked','cancelled','completed','expired','insufficient_funds','unavailable','failed')),
 actor_id TEXT REFERENCES users, request_id TEXT UNIQUE,
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK((status='revoked')=(actor_id IS NOT NULL) AND (actor_id IS NULL)=(request_id IS NULL))
) STRICT;
-- The mutable queue is only a projection of immutable consent, payment and stop events.
CREATE TRIGGER renewal_active_insert BEFORE INSERT ON subscription_renewal_active BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM subscription_renewal_mandates g WHERE g.id=NEW.mandate_id
  AND g.subscription_id=NEW.subscription_id AND NEW.due_at=g.first_due AND NEW.remaining=g.max_count
  AND NOT EXISTS(SELECT 1 FROM subscription_renewal_ends e WHERE e.mandate_id=g.id))
 THEN RAISE(ABORT,'invalid renewal queue change') END;
END;
CREATE TRIGGER renewal_active_update BEFORE UPDATE ON subscription_renewal_active BEGIN
 SELECT CASE WHEN NEW.subscription_id<>OLD.subscription_id OR NEW.mandate_id<>OLD.mandate_id OR NEW.remaining<>OLD.remaining-1
 OR NOT EXISTS(SELECT 1 FROM tariff_subscription_charges x WHERE x.subscription_id=OLD.subscription_id
 AND x.due_at=OLD.due_at AND x.paid_until=NEW.due_at AND x.paid_until>OLD.due_at)
 THEN RAISE(ABORT,'invalid renewal queue change') END;
END;
CREATE TRIGGER renewal_active_delete BEFORE DELETE ON subscription_renewal_active WHEN NOT EXISTS(
 SELECT 1 FROM subscription_renewal_ends e WHERE e.mandate_id=OLD.mandate_id
) BEGIN SELECT RAISE(ABORT,'invalid renewal queue change'); END;
CREATE TRIGGER renewal_grant_guard BEFORE INSERT ON subscription_renewal_mandates BEGIN
 SELECT CASE WHEN NEW.created_at<>unixepoch() OR NOT EXISTS(
  SELECT 1 FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id
  JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id JOIN users u ON u.id=c.founder
  WHERE s.id=NEW.subscription_id AND s.status='accepted' AND s.paid_until=NEW.first_due
   AND s.due_at=NEW.first_due AND NEW.first_due>unixepoch() AND s.accepted_by=NEW.owner_id
   AND c.founder=NEW.owner_id AND p.id=NEW.plan_id AND p.version=NEW.version
   AND p.amount_minor=NEW.amount_minor AND p.period_days=NEW.period_days
   AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
   AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)
   AND NOT EXISTS(SELECT 1 FROM control_merchant_restrictions r WHERE r.merchant_id=m.id)
 ) THEN RAISE(ABORT,'invalid renewal mandate') END;
END;
CREATE TRIGGER renewal_grant_apply AFTER INSERT ON subscription_renewal_mandates BEGIN
 INSERT INTO subscription_renewal_active VALUES(NEW.subscription_id,NEW.id,NEW.first_due,NEW.max_count);
END;
CREATE TRIGGER renewal_end_guard BEFORE INSERT ON subscription_renewal_ends BEGIN
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM subscription_renewal_active a JOIN subscription_renewal_mandates g ON g.id=a.mandate_id
  WHERE a.mandate_id=NEW.mandate_id AND (NEW.status<>'revoked' OR g.owner_id=NEW.actor_id)
 ) THEN RAISE(ABORT,'inactive renewal mandate') END;
END;
CREATE TRIGGER renewal_end_apply AFTER INSERT ON subscription_renewal_ends BEGIN
 DELETE FROM subscription_renewal_active WHERE mandate_id=NEW.mandate_id;
END;
CREATE TRIGGER renewal_no_grant_update BEFORE UPDATE ON subscription_renewal_mandates BEGIN SELECT RAISE(ABORT,'immutable renewal consent'); END;
CREATE TRIGGER renewal_no_grant_delete BEFORE DELETE ON subscription_renewal_mandates BEGIN SELECT RAISE(ABORT,'immutable renewal consent'); END;
CREATE TRIGGER renewal_no_end_update BEFORE UPDATE ON subscription_renewal_ends BEGIN SELECT RAISE(ABORT,'immutable renewal end'); END;
CREATE TRIGGER renewal_no_end_delete BEFORE DELETE ON subscription_renewal_ends BEGIN SELECT RAISE(ABORT,'immutable renewal end'); END;
CREATE TRIGGER renewal_cancel_subscription AFTER UPDATE OF status ON tariff_subscriptions WHEN NEW.status='cancelled' BEGIN
 INSERT INTO subscription_renewal_ends(mandate_id,status)
 SELECT mandate_id,'cancelled' FROM subscription_renewal_active WHERE subscription_id=NEW.id;
END;

-- Automated versus operator source is visible and irrevocably linked to the exact consent.
-- The old charge/settlement triggers perform the actual accounting, checks and fee update.
CREATE TRIGGER renewal_charge_guard BEFORE INSERT ON tariff_subscription_charges WHEN NEW.idempotency_key GLOB 'renewal:*' BEGIN
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM subscription_renewal_active a JOIN subscription_renewal_mandates g ON g.id=a.mandate_id
  JOIN tariff_subscriptions s ON s.id=g.subscription_id
  WHERE a.subscription_id=NEW.subscription_id AND g.subscription_id=NEW.subscription_id AND a.due_at=NEW.due_at
    AND s.status='accepted' AND s.due_at=a.due_at AND s.paid_until=s.due_at AND s.plan_id=g.plan_id
    AND NEW.amount_minor=g.amount_minor AND NEW.actor_id=g.owner_id AND NEW.paid_until=NEW.paid_from+g.period_days*86400
    AND a.remaining BETWEEN 1 AND g.max_count AND NEW.due_at>=g.first_due AND NEW.due_at<=unixepoch()
    AND unixepoch()<min(a.due_at+86400,g.expires_at)
    AND NEW.idempotency_key='renewal:'||g.id||':'||a.due_at
 ) THEN RAISE(ABORT,'inactive renewal mandate') END;
END;
-- A successful operator payment for the same occurrence also consumes a period.
-- UNIQUE(subscription_id,due_at) in the shared charge table supplies the race barrier.
CREATE TRIGGER renewal_charge_advance AFTER INSERT ON tariff_subscription_charges BEGIN
 INSERT INTO subscription_renewal_ends(mandate_id,status)
 SELECT a.mandate_id, CASE WHEN NEW.paid_from>=min(g.expires_at,a.due_at+86400) THEN 'expired' ELSE 'completed' END
 FROM subscription_renewal_active a JOIN subscription_renewal_mandates g ON g.id=a.mandate_id
 WHERE a.subscription_id=NEW.subscription_id AND a.due_at=NEW.due_at
 AND (a.remaining=1 OR NEW.paid_from>=min(g.expires_at,a.due_at+86400) OR NEW.paid_until>=g.expires_at);
 UPDATE subscription_renewal_active SET remaining=remaining-1,due_at=NEW.paid_until
 WHERE subscription_id=NEW.subscription_id AND due_at=NEW.due_at;
END;
CREATE VIEW subscription_renewal_latest AS
 SELECT g.*,a.remaining,a.due_at AS next_due,
 coalesce(e.status,CASE WHEN unixepoch()>=min(a.due_at+86400,g.expires_at) THEN 'expired' ELSE 'active' END) AS status
 FROM subscription_renewal_mandates g LEFT JOIN subscription_renewal_active a ON a.mandate_id=g.id
 LEFT JOIN subscription_renewal_ends e ON e.mandate_id=g.id
 WHERE g.id=(SELECT x.id FROM subscription_renewal_mandates x WHERE x.subscription_id=g.subscription_id
 ORDER BY x.created_at DESC,x.rowid DESC LIMIT 1);
