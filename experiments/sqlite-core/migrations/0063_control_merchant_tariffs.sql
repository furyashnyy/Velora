-- A merchant may override the virtual checkout tariff. Existing payment_actions
-- retain the immutable fee captured at authorization; no repricing at capture.
CREATE TABLE control_merchant_payment_tariffs (
 merchant_id TEXT PRIMARY KEY NOT NULL REFERENCES merchants(id),
 qr_free_minor INTEGER NOT NULL,
 qr_one_minor INTEGER NOT NULL,
 qr_two_minor INTEGER NOT NULL,
 card_bps INTEGER NOT NULL CHECK(card_bps BETWEEN 200 AND 400),
 version INTEGER NOT NULL DEFAULT 1 CHECK(version BETWEEN 1 AND 1000000000),
 enabled INTEGER NOT NULL DEFAULT 1 CHECK(enabled IN (0,1)),
 CHECK(qr_free_minor>=0 AND qr_free_minor<qr_one_minor AND qr_one_minor<qr_two_minor AND qr_two_minor<=1000000000000)
) STRICT;
CREATE TRIGGER control_merchant_tariff_no_delete BEFORE DELETE ON control_merchant_payment_tariffs BEGIN
 SELECT RAISE(ABORT,'disable merchant tariff instead');
END;
CREATE TRIGGER control_merchant_tariff_version BEFORE UPDATE ON control_merchant_payment_tariffs BEGIN
 SELECT CASE WHEN NEW.merchant_id<>OLD.merchant_id OR NEW.version<>OLD.version+1 THEN RAISE(ABORT,'tariff_changed') END;
END;

DROP VIEW payment_tariff_rates;
CREATE VIEW payment_tariff_rates AS
 WITH effective AS (
   SELECT p.id,p.amount,COALESCE(m.card_bps,d.card_bps) AS card_bps,COALESCE(m.qr_free_minor,d.qr_free_minor) AS qr_free_minor,
    COALESCE(m.qr_one_minor,d.qr_one_minor) AS qr_one_minor,COALESCE(m.qr_two_minor,d.qr_two_minor) AS qr_two_minor
   FROM payment_intents p JOIN payment_terminals t ON t.id=p.terminal_id
   JOIN payment_tariffs d ON d.currency='SIM:VLR'
   LEFT JOIN control_merchant_payment_tariffs m ON m.merchant_id=t.merchant_id AND m.enabled=1
 )
 SELECT id,card_bps,
  CASE WHEN amount<=qr_free_minor THEN 0 WHEN amount<=qr_one_minor THEN 100 WHEN amount<=qr_two_minor THEN 200 ELSE 500 END AS fast_bps
 FROM effective;

DROP VIEW control_risk_tariffs_resource;
CREATE VIEW control_risk_tariffs_resource AS
 SELECT currency AS id,currency,'currency_default' AS scope,NULL AS merchant,NULL AS merchant_id,
 CAST(qr_free_minor AS TEXT) AS qr_free_minor,CAST(qr_one_minor AS TEXT) AS qr_one_minor,
 CAST(qr_two_minor AS TEXT) AS qr_two_minor,card_bps,version,currency='SIM:VLR' AS used_by_checkout
 FROM payment_tariffs
 UNION ALL
 SELECT 'merchant:'||m.merchant_id,'SIM:VLR','merchant',c.name,m.merchant_id,
 CAST(m.qr_free_minor AS TEXT),CAST(m.qr_one_minor AS TEXT),CAST(m.qr_two_minor AS TEXT),m.card_bps,m.version,m.enabled
 FROM control_merchant_payment_tariffs m JOIN merchants r ON r.id=m.merchant_id JOIN companies c ON c.id=r.company_id;
