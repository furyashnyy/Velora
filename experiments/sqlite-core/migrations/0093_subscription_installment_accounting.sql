-- Separate refundable tariff installments from ordinary acquiring commissions.
INSERT INTO settlement_types VALUES ('tariff_subscription_allocation'),('tariff_subscription_refund');

CREATE TABLE subscription_installment_policies (
 plan_id TEXT NOT NULL REFERENCES tariff_subscription_plans(id),
 version INTEGER NOT NULL CHECK(version BETWEEN 1 AND 1000000000),
 operations_bps INTEGER NOT NULL CHECK(operations_bps BETWEEN 0 AND 10000),
 actor_id TEXT NOT NULL REFERENCES users(id),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 PRIMARY KEY(plan_id,version)
) STRICT;
CREATE TRIGGER subscription_installment_policy_guard BEFORE INSERT ON subscription_installment_policies BEGIN
 SELECT CASE WHEN NEW.created_at<>unixepoch() OR NOT EXISTS(
  SELECT 1 FROM tariff_subscription_plans p WHERE p.id=NEW.plan_id AND p.retired=0 AND
  NEW.version=coalesce((SELECT max(v.version) FROM subscription_installment_policies v WHERE v.plan_id=p.id),0)+1
 ) THEN RAISE(ABORT,'installment_policy_changed') END;
END;

CREATE TABLE subscription_installment_allocations (
 charge_id TEXT PRIMARY KEY NOT NULL REFERENCES tariff_subscription_charges(id),
 plan_id TEXT NOT NULL,
 policy_version INTEGER NOT NULL,
 FOREIGN KEY(plan_id,policy_version) REFERENCES subscription_installment_policies(plan_id,version)
) STRICT;
CREATE VIEW subscription_installment_terms AS
 SELECT a.charge_id,a.policy_version AS version,p.operations_bps,x.amount_minor,
   x.amount_minor*p.operations_bps/10000 AS operations_minor,
   x.amount_minor-x.amount_minor*p.operations_bps/10000 AS platform_minor
 FROM subscription_installment_allocations a
 JOIN subscription_installment_policies p ON p.plan_id=a.plan_id AND p.version=a.policy_version
 JOIN tariff_subscription_charges x ON x.id=a.charge_id;
CREATE TRIGGER subscription_installment_allocation_guard BEFORE INSERT ON subscription_installment_allocations BEGIN
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM tariff_subscription_charges x JOIN tariff_subscriptions s ON s.id=x.subscription_id
  WHERE x.id=NEW.charge_id AND s.plan_id=NEW.plan_id
   AND NOT EXISTS(SELECT 1 FROM settlement_batches b WHERE b.id=x.id)
   AND NEW.policy_version=(SELECT max(p.version) FROM subscription_installment_policies p WHERE p.plan_id=s.plan_id)
 ) THEN RAISE(ABORT,'invalid_installment_allocation') END;
END;

CREATE TABLE subscription_installment_refunds (
 id TEXT PRIMARY KEY NOT NULL, charge_id TEXT NOT NULL REFERENCES tariff_subscription_charges(id),
 actor_id TEXT NOT NULL REFERENCES users(id), request_id TEXT NOT NULL,
 amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 cumulative_minor INTEGER NOT NULL CHECK(cumulative_minor BETWEEN amount_minor AND 1000000000000),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 UNIQUE(actor_id,request_id), UNIQUE(charge_id,cumulative_minor)
) STRICT;
CREATE INDEX subscription_installment_refunds_charge ON subscription_installment_refunds(charge_id,created_at DESC,id);
CREATE TRIGGER subscription_installment_refund_guard BEFORE INSERT ON subscription_installment_refunds BEGIN
 SELECT CASE WHEN NEW.created_at<>unixepoch() OR NOT EXISTS(
  SELECT 1 FROM tariff_subscription_charges x JOIN settlement_batches b ON b.id=x.id AND b.event_type='tariff_subscription_charge'
  WHERE x.id=NEW.charge_id AND NEW.cumulative_minor<=x.amount_minor AND NEW.cumulative_minor=NEW.amount_minor+
   coalesce((SELECT max(r.cumulative_minor) FROM subscription_installment_refunds r WHERE r.charge_id=NEW.charge_id),0)
 ) THEN RAISE(ABORT,'installment_refund_exceeds_available') END;
 -- Unsnapshotted historic/unconfigured charges share an otherwise closed fund.
 -- In the event of legacy data drift never use another installment's backing.
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM subscription_installment_allocations a WHERE a.charge_id=NEW.charge_id)
 AND (SELECT b.balance FROM account_balances b WHERE b.id='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4') <
     (SELECT coalesce(sum(x.amount_minor-coalesce((SELECT max(r.cumulative_minor) FROM subscription_installment_refunds r WHERE r.charge_id=x.id),0)),0)
      FROM tariff_subscription_charges x WHERE NOT EXISTS(SELECT 1 FROM subscription_installment_allocations a WHERE a.charge_id=x.id))
 THEN RAISE(ABORT,'insufficient_installment_funds') END;
END;

-- Each configured installment has its own ring-fenced platform/operations lots. These
-- accounts are never spendable as ordinary wallets or the operating expense budget.
-- A full return returns the original fee exactly. Cumulative basis-point rounding
-- makes arbitrary partial refunds converge to the same split (bounded i64 products).
CREATE VIEW subscription_installment_settlement_legs AS
 WITH alloc AS (
  SELECT t.*,x.actor_id FROM subscription_installment_terms t JOIN tariff_subscription_charges x ON x.id=t.charge_id
 ), refunded AS (
  SELECT r.*,json_extract(b.pairs,'$[0].debit') AS payer_account,
       CASE WHEN t.charge_id IS NULL THEN 0 ELSE 1 END AS isolated,
       (r.cumulative_minor*coalesce(t.operations_bps,0)/10000)
       -((r.cumulative_minor-r.amount_minor)*coalesce(t.operations_bps,0)/10000) AS operations_minor
  FROM subscription_installment_refunds r JOIN settlement_batches b ON b.id=r.charge_id AND b.event_type='tariff_subscription_charge'
  LEFT JOIN subscription_installment_terms t ON t.charge_id=r.charge_id
 ), plans AS (
  SELECT 'subscription-allocation:'||charge_id AS id,'tariff_subscription_allocation' AS event_type,actor_id,
   'platform' AS leg,'8c111b8d-4fdc-4c75-8cfe-0c28eadabce4' AS debit,'subscription-platform:'||charge_id AS credit,platform_minor AS amount
  FROM alloc WHERE platform_minor>0
  UNION ALL
  SELECT 'subscription-allocation:'||charge_id,'tariff_subscription_allocation',actor_id,
   'operations','8c111b8d-4fdc-4c75-8cfe-0c28eadabce4','subscription-operations:'||charge_id,operations_minor
  FROM alloc WHERE operations_minor>0
  UNION ALL
  SELECT id,'tariff_subscription_refund',actor_id,'platform',
   CASE isolated WHEN 1 THEN 'subscription-platform:'||charge_id ELSE '8c111b8d-4fdc-4c75-8cfe-0c28eadabce4' END,
   payer_account,amount_minor-operations_minor
  FROM refunded WHERE amount_minor>operations_minor
  UNION ALL
  SELECT id,'tariff_subscription_refund',actor_id,'operations','subscription-operations:'||charge_id,payer_account,operations_minor
  FROM refunded WHERE operations_minor>0
 )
 SELECT *,json_object('id',id||':'||leg,'book','velora','currency','SIM:VLR','debit',debit,'credit',credit,'amount',amount) AS pair
 FROM plans;
CREATE VIEW subscription_installment_settlement_plan AS
 SELECT id,event_type,actor_id,json_group_array(json(pair) ORDER BY leg) AS pairs
 FROM subscription_installment_settlement_legs GROUP BY id,event_type,actor_id;

DROP TRIGGER tariff_subscription_other_batch_guard;
CREATE TRIGGER tariff_subscription_other_batch_guard BEFORE INSERT ON settlement_batches BEGIN
 SELECT CASE WHEN NEW.event_type NOT IN ('tariff_subscription_charge','tariff_subscription_allocation','tariff_subscription_refund')
   AND EXISTS(SELECT 1 FROM json_each(NEW.pairs) l WHERE
    json_extract(l.value,'$.debit')='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4' OR
    json_extract(l.value,'$.credit')='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4')
 THEN RAISE(ABORT,'isolated subscription revenue') END;
 SELECT CASE WHEN NEW.event_type NOT IN ('tariff_subscription_allocation','tariff_subscription_refund')
   AND EXISTS(SELECT 1 FROM json_each(NEW.pairs) l WHERE
    json_extract(l.value,'$.debit') GLOB 'subscription-platform:*' OR json_extract(l.value,'$.credit') GLOB 'subscription-platform:*' OR
    json_extract(l.value,'$.debit') GLOB 'subscription-operations:*' OR json_extract(l.value,'$.credit') GLOB 'subscription-operations:*')
 THEN RAISE(ABORT,'restricted installment allocation') END;
END;
CREATE TRIGGER subscription_installment_other_pair BEFORE INSERT ON ledger_pairs WHEN
 NEW.debit GLOB 'subscription-platform:*' OR NEW.credit GLOB 'subscription-platform:*' OR
 NEW.debit GLOB 'subscription-operations:*' OR NEW.credit GLOB 'subscription-operations:*'
 BEGIN SELECT RAISE(ABORT,'restricted installment allocation'); END;
CREATE TRIGGER subscription_installment_settlement_guard BEFORE INSERT ON settlement_batches
WHEN NEW.event_type IN ('tariff_subscription_allocation','tariff_subscription_refund') BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM subscription_installment_settlement_plan p
  WHERE p.id=NEW.id AND p.event_type=NEW.event_type AND p.actor_id=NEW.actor AND p.pairs=NEW.pairs)
 THEN RAISE(ABORT,'invalid_installment_settlement') END;
END;

-- Freeze policy before the original journal is written; an already settled
-- charge can never be assigned a later policy. Fund the lots after that journal.
CREATE TRIGGER subscription_installment_snapshot BEFORE INSERT ON settlement_batches WHEN NEW.event_type='tariff_subscription_charge' BEGIN
 INSERT INTO subscription_installment_allocations(charge_id,plan_id,policy_version)
 SELECT x.id,s.plan_id,max(p.version) FROM tariff_subscription_charges x
  JOIN tariff_subscriptions s ON s.id=x.subscription_id
  JOIN subscription_installment_policies p ON p.plan_id=s.plan_id
 WHERE x.id=NEW.id GROUP BY x.id,s.plan_id;
END;
CREATE TRIGGER subscription_installment_post_allocation AFTER INSERT ON settlement_batches
WHEN NEW.event_type='tariff_subscription_charge' AND EXISTS(SELECT 1 FROM subscription_installment_allocations a WHERE a.charge_id=NEW.id)
BEGIN
 INSERT INTO accounts(id,book,currency,kind)
 SELECT 'subscription-platform:'||charge_id,'velora','SIM:VLR','fund' FROM subscription_installment_terms
 WHERE charge_id=NEW.id AND platform_minor>0
 UNION ALL SELECT 'subscription-operations:'||charge_id,'velora','SIM:VLR','fund' FROM subscription_installment_terms
 WHERE charge_id=NEW.id AND operations_minor>0;
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,event_type,actor_id,pairs FROM subscription_installment_settlement_plan
 WHERE id='subscription-allocation:'||NEW.id AND event_type='tariff_subscription_allocation';
 SELECT CASE WHEN NOT EXISTS(
  SELECT 1 FROM settlement_batches b WHERE b.id='subscription-allocation:'||NEW.id AND b.event_type='tariff_subscription_allocation'
 ) THEN RAISE(ABORT,'invalid_installment_settlement') END;
END;
CREATE TRIGGER subscription_installment_post_refund AFTER INSERT ON subscription_installment_refunds BEGIN
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,event_type,actor_id,pairs FROM subscription_installment_settlement_plan
 WHERE id=NEW.id AND event_type='tariff_subscription_refund';
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM settlement_batches b WHERE b.id=NEW.id AND b.event_type='tariff_subscription_refund')
 THEN RAISE(ABORT,'invalid_installment_settlement') END;
END;

CREATE TRIGGER subscription_installment_policy_no_update BEFORE UPDATE ON subscription_installment_policies BEGIN SELECT RAISE(ABORT,'immutable installment policy'); END;
CREATE TRIGGER subscription_installment_policy_no_delete BEFORE DELETE ON subscription_installment_policies BEGIN SELECT RAISE(ABORT,'immutable installment policy'); END;
CREATE TRIGGER subscription_installment_allocation_no_update BEFORE UPDATE ON subscription_installment_allocations BEGIN SELECT RAISE(ABORT,'immutable installment allocation'); END;
CREATE TRIGGER subscription_installment_allocation_no_delete BEFORE DELETE ON subscription_installment_allocations BEGIN SELECT RAISE(ABORT,'immutable installment allocation'); END;
CREATE TRIGGER subscription_installment_refund_no_update BEFORE UPDATE ON subscription_installment_refunds BEGIN SELECT RAISE(ABORT,'immutable installment refund'); END;
CREATE TRIGGER subscription_installment_refund_no_delete BEFORE DELETE ON subscription_installment_refunds BEGIN SELECT RAISE(ABORT,'immutable installment refund'); END;

CREATE VIEW subscription_installment_overview AS
 WITH charges AS (
  SELECT x.*,coalesce((SELECT max(r.cumulative_minor) FROM subscription_installment_refunds r WHERE r.charge_id=x.id),0) AS refunded
  FROM tariff_subscription_charges x
 )
 SELECT x.*,t.version,t.operations_bps,t.platform_minor,t.operations_minor,
    x.amount_minor-x.refunded AS refundable,
    t.operations_minor-x.refunded*t.operations_bps/10000 AS operations_remaining_minor,
    t.platform_minor-(x.refunded-x.refunded*t.operations_bps/10000) AS platform_remaining_minor
 FROM charges x LEFT JOIN subscription_installment_terms t ON t.charge_id=x.id;

DROP INDEX control_report_settlements;
CREATE INDEX control_report_settlements ON settlement_batches(created_at,id)
 WHERE event_type IN ('payment_capture','payment_refund','payment_partial_return','payment_chargeback',
 'merchant_fee','terminal_fee','tariff_subscription_charge','company_formation','bank_application_fee','share_listing_fee',
 'acquiring_fee_allocation','acquiring_fee_recoup','operating_expense_paid','tariff_subscription_allocation','tariff_subscription_refund');
