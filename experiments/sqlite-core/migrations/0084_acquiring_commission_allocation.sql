-- Configured shares are percentages of a captured acquiring fee, never of the
-- priced invoice. Beneficiaries are resolved for the actual synthetic issuer
-- and for platform operations. Reversible lots cannot be spent as wallets.
INSERT INTO settlement_types VALUES ('acquiring_fee_allocation'),('acquiring_fee_recoup');
CREATE TABLE control_commission_policy_versions(
    merchant_id TEXT NOT NULL REFERENCES merchants(id),
    version INTEGER NOT NULL CHECK(version>=1),
    issuer_bps INTEGER NOT NULL CHECK(issuer_bps BETWEEN 0 AND 10000),
    operations_bps INTEGER NOT NULL CHECK(operations_bps BETWEEN 0 AND 10000),
    actor TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (merchant_id,version),
    CHECK(issuer_bps+operations_bps<=10000)
) STRICT;
CREATE TRIGGER control_commission_policy_version BEFORE INSERT ON control_commission_policy_versions BEGIN
  SELECT CASE WHEN NEW.version<>COALESCE((SELECT max(v.version) FROM control_commission_policy_versions v
         WHERE v.merchant_id=NEW.merchant_id),0)+1 THEN RAISE(ABORT,'commission allocation policy version changed') END;
END;

CREATE TABLE control_commission_snapshots(
    payment_id TEXT PRIMARY KEY NOT NULL REFERENCES payment_intents(id),
    authorization_id TEXT NOT NULL UNIQUE REFERENCES payment_actions(id),
    merchant_id TEXT NOT NULL,
    policy_version INTEGER NOT NULL,
    issuer_bank TEXT NOT NULL REFERENCES institutions(id),
    FOREIGN KEY(merchant_id,policy_version) REFERENCES control_commission_policy_versions(merchant_id,version)
) STRICT;
CREATE VIEW control_commission_allocation_policies AS
  SELECT m.id,c.name AS merchant,COALESCE(p.version,0) AS version,
      COALESCE(p.issuer_bps,0) AS issuer_bps,COALESCE(p.operations_bps,0) AS operations_bps,
      p.actor,p.reason,p.created_at,
      'SIM:VLR' AS currency
  FROM merchants m JOIN companies c ON c.id=m.company_id
  LEFT JOIN control_commission_policy_versions p ON p.merchant_id=m.id
    AND p.version=(SELECT max(x.version) FROM control_commission_policy_versions x WHERE x.merchant_id=m.id);
CREATE VIEW control_commission_auth_context AS
    SELECT e.id AS authorization_id,e.payment_id,m.id AS merchant_id,v.version AS policy_version,c.book AS issuer_bank
    FROM payment_actions e JOIN payment_intents p ON p.id=e.payment_id
    JOIN payment_terminals t ON t.id=p.terminal_id JOIN merchants m ON m.id=t.merchant_id
    JOIN control_commission_allocation_policies v ON v.id=m.id
    JOIN virtual_cards vc ON vc.id=e.card_id JOIN accounts c ON c.id=vc.account_id
    WHERE e.action='authorized' AND v.version>0 AND v.issuer_bps+v.operations_bps>0;
CREATE TRIGGER control_commission_snapshot_guard BEFORE INSERT ON control_commission_snapshots BEGIN
  SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_commission_auth_context x
    WHERE x.authorization_id=NEW.authorization_id AND x.payment_id=NEW.payment_id
      AND x.merchant_id=NEW.merchant_id AND x.policy_version=NEW.policy_version AND x.issuer_bank=NEW.issuer_bank)
  THEN RAISE(ABORT,'invalid commission allocation snapshot') END;
END;
CREATE TRIGGER control_commission_capture_snapshot AFTER INSERT ON payment_actions WHEN NEW.action='authorized' BEGIN
  INSERT INTO control_commission_snapshots(payment_id,authorization_id,merchant_id,policy_version,issuer_bank)
  SELECT payment_id,authorization_id,merchant_id,policy_version,issuer_bank
  FROM control_commission_auth_context WHERE authorization_id=NEW.id;
END;

CREATE TABLE control_commission_lots(
    payment_id TEXT NOT NULL REFERENCES control_commission_snapshots(payment_id),
    beneficiary TEXT NOT NULL CHECK(beneficiary IN ('issuer','operations')),
    fund_id TEXT NOT NULL UNIQUE REFERENCES accounts(id),
    capture_id TEXT NOT NULL REFERENCES payment_actions(id),
    amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY(payment_id,beneficiary)
) STRICT;
CREATE VIEW control_commission_capture_amounts AS
    SELECT s.payment_id,s.issuer_bank,v.issuer_bps,v.operations_bps,p.fee_minor,
        p.fee_minor*v.issuer_bps/10000 AS issuer_fee
    FROM control_commission_snapshots s JOIN control_commission_policy_versions v
      ON v.merchant_id=s.merchant_id AND v.version=s.policy_version
    JOIN payment_actuals p ON p.id=s.payment_id AND p.captured_amount IS NOT NULL;
CREATE VIEW control_commission_capture_plan AS
    WITH amounts AS (
      SELECT p.payment_id,e.id AS capture_id,e.actor,p.issuer_fee,
        CASE WHEN p.issuer_bps=10000 THEN 0
            ELSE (p.fee_minor-p.issuer_fee)*p.operations_bps/(10000-p.issuer_bps) END AS operations_fee
      FROM control_commission_capture_amounts p
      JOIN payment_actions e ON e.payment_id=p.payment_id AND e.action='captured'
      JOIN settlement_batches s ON s.id=e.id AND s.event_type='payment_capture'
      WHERE p.fee_minor>0 AND EXISTS(
         SELECT 1 FROM json_each(s.pairs) m
         WHERE json_extract(m.value,'$.credit')='00000000-0000-4000-8000-000000000005'
           AND json_extract(m.value,'$.amount')=p.fee_minor
      )
    )
    SELECT payment_id,capture_id,actor,'issuer' AS beneficiary,'commission-i:'||payment_id AS fund_id,issuer_fee AS amount
       FROM amounts WHERE issuer_fee>0
    UNION ALL SELECT payment_id,capture_id,actor,'operations','commission-o:'||payment_id,operations_fee
       FROM amounts WHERE operations_fee>0;
CREATE TRIGGER control_commission_lot_guard BEFORE INSERT ON control_commission_lots BEGIN
    SELECT CASE WHEN NOT EXISTS(
      SELECT 1 FROM control_commission_capture_plan p JOIN accounts a ON a.id=p.fund_id
      WHERE p.payment_id=NEW.payment_id AND p.capture_id=NEW.capture_id AND p.beneficiary=NEW.beneficiary
        AND p.fund_id=NEW.fund_id AND p.amount=NEW.amount AND a.book='velora' AND a.currency='SIM:VLR'
        AND a.kind='fund' AND NOT EXISTS(SELECT 1 FROM postings WHERE account_id=a.id)
    ) THEN RAISE(ABORT,'invalid commission allocation lot') END;
END;
CREATE TRIGGER control_commission_from_capture AFTER INSERT ON settlement_batches WHEN NEW.event_type='payment_capture' BEGIN
    INSERT INTO accounts(id,book,currency,kind)
        SELECT fund_id,'velora','SIM:VLR','fund' FROM control_commission_capture_plan WHERE capture_id=NEW.id;
    INSERT INTO control_commission_lots(payment_id,beneficiary,fund_id,capture_id,amount)
        SELECT payment_id,beneficiary,fund_id,capture_id,amount FROM control_commission_capture_plan WHERE capture_id=NEW.id;
END;
CREATE TRIGGER control_commission_lot_apply AFTER INSERT ON control_commission_lots BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
        SELECT NEW.fund_id,'acquiring_fee_allocation',e.actor,
            json_array(json_object('id',NEW.fund_id,'book','velora','currency','SIM:VLR',
               'debit','00000000-0000-4000-8000-000000000005','credit',NEW.fund_id,'amount',NEW.amount))
        FROM payment_actions e WHERE e.id=NEW.capture_id;
END;

-- Each accepted refund keeps its computed cumulative recoupment immutable.
-- Nested rounding operates on basis points and bounds intermediate products;
-- each source's cumulative target and incremental debits stay nonnegative.
CREATE TABLE control_commission_returns (
    return_id TEXT PRIMARY KEY NOT NULL,
    payment_id TEXT NOT NULL REFERENCES control_commission_snapshots(payment_id),
    actor TEXT NOT NULL REFERENCES users(id),
    fee INTEGER NOT NULL CHECK(fee BETWEEN 0 AND 1000000000000),
    cumulative_fee INTEGER NOT NULL CHECK(cumulative_fee BETWEEN fee AND 1000000000000),
    issuer_return INTEGER NOT NULL CHECK(issuer_return BETWEEN 0 AND fee),
    operations_return INTEGER NOT NULL CHECK(operations_return BETWEEN 0 AND fee),
    created_at INTEGER NOT NULL DEFAULT(unixepoch()),
    CHECK(issuer_return+operations_return<=fee)
) STRICT;
CREATE INDEX control_commission_returns_payment ON control_commission_returns(payment_id);
CREATE VIEW control_commission_return_plan AS
    WITH request AS (
      SELECT r.id,r.payment_id,r.actor,r.fee
      FROM control_payment_returns r
      WHERE NOT EXISTS(SELECT 1 FROM settlement_batches b WHERE b.id=r.id)
      UNION ALL SELECT e.id,e.payment_id,e.actor,v.fee_minor
      FROM payment_actions e JOIN payment_actuals v ON v.id=e.payment_id
      WHERE e.action='refunded' AND NOT EXISTS(SELECT 1 FROM settlement_batches b WHERE b.id=e.id)
    ), snapshots AS (
      SELECT q.*,p.fee_minor,p.issuer_bps,p.operations_bps,
       COALESCE((SELECT max(cumulative_fee) FROM control_commission_returns r WHERE r.payment_id=q.payment_id),0) AS prior_fee
      FROM request q JOIN control_commission_capture_amounts p ON p.payment_id=q.payment_id
      WHERE NOT EXISTS(SELECT 1 FROM control_commission_returns r WHERE r.return_id=q.id)
    ), issuer AS (
      SELECT *,prior_fee+fee AS cumulative_fee,(prior_fee+fee)*issuer_bps/10000 AS expected_issuer,
        prior_fee*issuer_bps/10000 AS prior_issuer
      FROM snapshots WHERE prior_fee+fee<=fee_minor
    ), routes AS (
      SELECT *,CASE WHEN issuer_bps=10000 THEN 0 ELSE
        (cumulative_fee-expected_issuer)*operations_bps/(10000-issuer_bps) END AS expected_operations,
        CASE WHEN issuer_bps=10000 THEN 0 ELSE
        (prior_fee-prior_issuer)*operations_bps/(10000-issuer_bps) END AS prior_operations
      FROM issuer
    )
    SELECT id AS return_id,payment_id,actor,fee,cumulative_fee,expected_issuer-prior_issuer AS issuer_return,
          expected_operations-prior_operations AS operations_return
    FROM routes;
CREATE TRIGGER control_commission_return_guard BEFORE INSERT ON control_commission_returns BEGIN
    SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_commission_return_plan r
      WHERE r.return_id=NEW.return_id AND r.payment_id=NEW.payment_id AND r.actor=NEW.actor AND r.fee=NEW.fee
        AND r.cumulative_fee=NEW.cumulative_fee AND r.issuer_return=NEW.issuer_return AND r.operations_return=NEW.operations_return)
      THEN RAISE(ABORT,'invalid commission return plan') END;
END;
CREATE VIEW control_commission_recoup_legs AS
    WITH all_legs AS (
      SELECT r.return_id,r.payment_id,r.actor,l.fund_id,'issuer' AS beneficiary,r.issuer_return AS amount
      FROM control_commission_returns r JOIN control_commission_lots l ON l.payment_id=r.payment_id AND l.beneficiary='issuer'
      WHERE r.issuer_return>0
      UNION ALL SELECT r.return_id,r.payment_id,r.actor,l.fund_id,'operations',r.operations_return
      FROM control_commission_returns r JOIN control_commission_lots l ON l.payment_id=r.payment_id AND l.beneficiary='operations'
      WHERE r.operations_return>0
    )
    SELECT *,row_number() OVER (PARTITION BY return_id ORDER BY beneficiary)-1 AS leg
    FROM all_legs;
CREATE TRIGGER control_commission_recoup_apply AFTER INSERT ON control_commission_returns
WHEN NEW.issuer_return+NEW.operations_return>0 BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
    VALUES('commission-recoup:'||NEW.return_id,'acquiring_fee_recoup',NEW.actor,
      (SELECT json_group_array(json_object(
       'id','commission-recoup:'||NEW.return_id||':'||beneficiary,'book','velora','currency','SIM:VLR',
       'debit',fund_id,'credit','00000000-0000-4000-8000-000000000005','amount',amount))
       FROM (SELECT * FROM control_commission_recoup_legs WHERE return_id=NEW.return_id ORDER BY leg)));
END;

CREATE TRIGGER control_commission_lots_forbid_ledger_pairs BEFORE INSERT ON ledger_pairs
WHEN EXISTS(SELECT 1 FROM control_commission_lots WHERE fund_id IN (NEW.debit,NEW.credit))
BEGIN SELECT RAISE(ABORT,'restricted signed commission lot'); END;
CREATE TRIGGER control_commission_lots_forbid_batch BEFORE INSERT ON settlement_batches
WHEN NEW.event_type NOT IN ('acquiring_fee_allocation','acquiring_fee_recoup') AND EXISTS(
 SELECT 1 FROM json_each(NEW.pairs) j JOIN control_commission_lots l
    ON l.fund_id IN (json_extract(j.value,'$.debit'),json_extract(j.value,'$.credit')))
BEGIN SELECT RAISE(ABORT,'restricted signed commission lot'); END;
CREATE TRIGGER control_commission_allocation_batch_guard BEFORE INSERT ON settlement_batches
WHEN NEW.event_type='acquiring_fee_allocation' BEGIN
  SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_commission_lots l JOIN payment_actions e ON e.id=l.capture_id
    WHERE l.fund_id=NEW.id AND e.actor=NEW.actor AND json_array_length(NEW.pairs)=1
      AND json_extract(NEW.pairs,'$[0].id')=l.fund_id
      AND json_extract(NEW.pairs,'$[0].book')='velora' AND json_extract(NEW.pairs,'$[0].currency')='SIM:VLR'
      AND json_extract(NEW.pairs,'$[0].debit')='00000000-0000-4000-8000-000000000005'
      AND json_extract(NEW.pairs,'$[0].credit')=l.fund_id AND json_extract(NEW.pairs,'$[0].amount')=l.amount
  ) THEN RAISE(ABORT,'invalid commission allocation settlement') END;
END;
CREATE TRIGGER control_commission_recoup_batch_guard BEFORE INSERT ON settlement_batches
WHEN NEW.event_type='acquiring_fee_recoup' BEGIN
  SELECT CASE WHEN NOT EXISTS(
    SELECT 1 FROM control_commission_returns r WHERE NEW.id='commission-recoup:'||r.return_id AND NEW.actor=r.actor
      AND json_array_length(NEW.pairs)=(r.issuer_return>0)+(r.operations_return>0)
      AND json_array_length(NEW.pairs)=(SELECT count(*) FROM control_commission_recoup_legs l WHERE l.return_id=r.return_id)
      AND NOT EXISTS(SELECT 1 FROM control_commission_recoup_legs l WHERE l.return_id=r.return_id AND NOT EXISTS(
        SELECT 1 FROM json_each(NEW.pairs) j WHERE j.key=l.leg
          AND json_extract(j.value,'$.id')='commission-recoup:'||r.return_id||':'||l.beneficiary
          AND json_extract(j.value,'$.book')='velora' AND json_extract(j.value,'$.currency')='SIM:VLR'
          AND json_extract(j.value,'$.debit')=l.fund_id
          AND json_extract(j.value,'$.credit')='00000000-0000-4000-8000-000000000005'
          AND json_extract(j.value,'$.amount')=l.amount
      ))
  ) THEN RAISE(ABORT,'invalid commission recoupment settlement') END;
END;

CREATE TRIGGER control_commission_policy_versions_no_update BEFORE UPDATE ON control_commission_policy_versions
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_policy_versions_no_delete BEFORE DELETE ON control_commission_policy_versions
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_snapshots_no_update BEFORE UPDATE ON control_commission_snapshots
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_snapshots_no_delete BEFORE DELETE ON control_commission_snapshots
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_lots_no_update BEFORE UPDATE ON control_commission_lots
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_lots_no_delete BEFORE DELETE ON control_commission_lots
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_returns_no_update BEFORE UPDATE ON control_commission_returns
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;

CREATE TRIGGER control_commission_returns_no_delete BEFORE DELETE ON control_commission_returns
BEGIN SELECT RAISE(ABORT,'immutable commission allocation'); END;
