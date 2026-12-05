-- The Fast Pay registry is a restriction on existing synthetic VelCard routes,
-- never a mechanism to create a route or opt an inactive issuer in.
CREATE TABLE control_fast_pay_bank_policy (
    bank_id TEXT PRIMARY KEY NOT NULL REFERENCES institutions(id),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    version INTEGER NOT NULL CHECK(version>=1),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    actor TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240)
) STRICT;
CREATE VIEW control_fast_pay_participants AS
    SELECT i.id,i.name AS bank,i.currency,
      d.institution_id IS NOT NULL AND d.status='active' AS licensed,
      r.bank_id IS NOT NULL AS route_available,
      COALESCE(p.enabled,1) AS policy_enabled,
      (d.institution_id IS NOT NULL AND d.status='active'
       AND r.bank_id IS NOT NULL AND COALESCE(p.enabled,1)=1
       AND EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora'
                   AND kind='acquiring' AND status='active')) AS eligible,
      CASE WHEN d.institution_id IS NULL OR d.status<>'active' THEN 'license_unavailable'
           WHEN r.bank_id IS NULL THEN 'route_unavailable'
           WHEN COALESCE(p.enabled,1)=0 THEN 'disabled'
           WHEN NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora'
                  AND kind='acquiring' AND status='active') THEN 'acquiring_unavailable'
           ELSE 'active' END AS status,
      COALESCE(p.version,0) AS version,p.updated_at,p.reason
    FROM institutions i
    LEFT JOIN institution_licenses d ON d.institution_id=i.id AND d.kind='deposit'
    LEFT JOIN payment_issuer_routes r ON r.bank_id=i.id
    LEFT JOIN control_fast_pay_bank_policy p ON p.bank_id=i.id
    WHERE i.kind='commercial_bank' AND i.currency='SIM:VLR';
CREATE TRIGGER control_fast_pay_policy_insert BEFORE INSERT ON control_fast_pay_bank_policy BEGIN
  SELECT CASE WHEN NEW.version<>1 OR NOT EXISTS(
    SELECT 1 FROM control_fast_pay_participants WHERE id=NEW.bank_id
  ) THEN RAISE(ABORT,'invalid Fast Pay policy') END;
END;
CREATE TRIGGER control_fast_pay_policy_update BEFORE UPDATE ON control_fast_pay_bank_policy BEGIN
  SELECT CASE WHEN OLD.bank_id<>NEW.bank_id OR NEW.version<>OLD.version+1
    THEN RAISE(ABORT,'invalid Fast Pay policy version') END;
END;
CREATE TRIGGER control_fast_pay_policy_delete BEFORE DELETE ON control_fast_pay_bank_policy
BEGIN SELECT RAISE(ABORT,'disable or reenable Fast Pay participation explicitly'); END;

-- Honor existing capture/reversal obligations. Only new Fast Pay authorization
-- is gated; ordinary card checkout continues to use its original eligibility.
CREATE TRIGGER control_fast_pay_route_guard BEFORE INSERT ON payment_actions
WHEN NEW.action='authorized' AND NEW.payment_method='fast_pay' BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM payment_eligible_cards c JOIN control_fast_pay_participants p ON p.id=c.book
    WHERE c.id=NEW.card_id AND p.eligible=1
  ) THEN RAISE(ABORT,'fast pay route unavailable') END;
END;
