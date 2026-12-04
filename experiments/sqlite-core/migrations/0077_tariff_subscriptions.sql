-- Acquiring subscriptions are inactive by default. A published offer is never
-- payment authority: the actual company owner must separately accept it.
INSERT INTO settlement_types VALUES ('tariff_subscription_charge');
INSERT INTO accounts(id,book,currency,kind)
 VALUES ('8c111b8d-4fdc-4c75-8cfe-0c28eadabce4','velora','SIM:VLR','fund');

CREATE TABLE tariff_subscription_plans (
 id TEXT PRIMARY KEY NOT NULL,
 family TEXT NOT NULL CHECK(length(family) BETWEEN 1 AND 48 AND family NOT GLOB '*[^a-z0-9-]*'),
 version INTEGER NOT NULL CHECK(version BETWEEN 1 AND 1000000000),
 title TEXT NOT NULL CHECK(length(title) BETWEEN 3 AND 96),
 amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 period_days INTEGER NOT NULL CHECK(period_days BETWEEN 7 AND 366),
 card_bps INTEGER NOT NULL CHECK(card_bps BETWEEN 200 AND 400),
 actor_id TEXT NOT NULL REFERENCES users(id),
 retired INTEGER NOT NULL DEFAULT 0 CHECK(retired IN (0,1)),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 UNIQUE(family,version)
) STRICT;
CREATE TRIGGER tariff_subscription_plan_insert BEFORE INSERT ON tariff_subscription_plans BEGIN
 SELECT CASE WHEN NEW.retired<>0 OR NEW.version<>COALESCE((SELECT max(version)+1 FROM tariff_subscription_plans p WHERE p.family=NEW.family),1)
 THEN RAISE(ABORT,'invalid subscription plan version') END;
END;
CREATE TRIGGER tariff_subscription_plan_immutable BEFORE UPDATE ON tariff_subscription_plans BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.family<>OLD.family OR NEW.version<>OLD.version OR NEW.title<>OLD.title
 OR NEW.amount_minor<>OLD.amount_minor OR NEW.period_days<>OLD.period_days OR NEW.card_bps<>OLD.card_bps
 OR NEW.actor_id<>OLD.actor_id OR NEW.created_at<>OLD.created_at OR OLD.retired<>0 OR NEW.retired<>1
 THEN RAISE(ABORT,'immutable subscription plan terms') END;
END;
CREATE TRIGGER tariff_subscription_plan_no_delete BEFORE DELETE ON tariff_subscription_plans BEGIN
 SELECT RAISE(ABORT,'immutable subscription plan terms');
END;

CREATE TABLE tariff_subscriptions (
 id TEXT PRIMARY KEY NOT NULL,
 merchant_id TEXT NOT NULL REFERENCES merchants(id),
 plan_id TEXT NOT NULL REFERENCES tariff_subscription_plans(id),
 offered_by TEXT NOT NULL REFERENCES users(id),
 offered_at INTEGER NOT NULL DEFAULT(unixepoch()),
 status TEXT NOT NULL DEFAULT 'offered' CHECK(status IN ('offered','accepted','declined','cancelled','withdrawn')),
 accepted_by TEXT REFERENCES users(id),
 accepted_at INTEGER,
 due_at INTEGER,
 paid_until INTEGER,
 CHECK((accepted_by IS NULL)=(accepted_at IS NULL)),
 CHECK((accepted_at IS NULL)=(due_at IS NULL)),
 CHECK(status<>'accepted' OR accepted_by IS NOT NULL),
 CHECK(paid_until IS NULL OR paid_until=due_at)
) STRICT;
CREATE INDEX tariff_subscriptions_merchant ON tariff_subscriptions(merchant_id,offered_at DESC,id);
CREATE UNIQUE INDEX tariff_subscription_active ON tariff_subscriptions(merchant_id) WHERE status='accepted';
CREATE UNIQUE INDEX tariff_subscription_offer ON tariff_subscriptions(merchant_id,plan_id) WHERE status='offered';
CREATE TRIGGER tariff_subscription_offer_guard BEFORE INSERT ON tariff_subscriptions BEGIN
 SELECT CASE WHEN NEW.status<>'offered' OR NEW.accepted_by IS NOT NULL OR NEW.paid_until IS NOT NULL OR NOT EXISTS(
  SELECT 1 FROM tariff_subscription_plans p JOIN merchants m ON m.id=NEW.merchant_id
  JOIN companies c ON c.id=m.company_id JOIN users u ON u.id=c.founder
  WHERE p.id=NEW.plan_id AND p.retired=0 AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
 ) THEN RAISE(ABORT,'invalid subscription offer') END;
END;
CREATE TRIGGER tariff_subscription_no_delete BEFORE DELETE ON tariff_subscriptions BEGIN
 SELECT RAISE(ABORT,'immutable subscription offer');
END;

CREATE TABLE tariff_subscription_decisions (
 id TEXT PRIMARY KEY NOT NULL,
 subscription_id TEXT NOT NULL REFERENCES tariff_subscriptions(id),
 actor_id TEXT NOT NULL REFERENCES users(id),
 idempotency_key TEXT NOT NULL,
 operation TEXT NOT NULL CHECK(operation IN ('accept','decline','cancel','withdraw')),
 plan_version INTEGER NOT NULL,
 confirmed INTEGER NOT NULL CHECK(confirmed IN (0,1)),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 UNIQUE(actor_id,idempotency_key),
 UNIQUE(subscription_id,operation)
) STRICT;
CREATE TRIGGER tariff_subscription_decision_guard BEFORE INSERT ON tariff_subscription_decisions BEGIN
 SELECT CASE WHEN NOT EXISTS (
   SELECT 1 FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id
   JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id JOIN users u ON u.id=c.founder
   WHERE s.id=NEW.subscription_id AND NEW.plan_version=p.version AND NEW.created_at=unixepoch() AND (
    (NEW.operation='withdraw' AND s.status='offered' AND NEW.confirmed=0)
    OR (c.founder=NEW.actor_id AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL AND NOT EXISTS(
      SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id) AND (
      (NEW.operation='accept' AND NEW.confirmed=1 AND p.retired=0 AND s.status='offered' AND NOT EXISTS(
        SELECT 1 FROM tariff_subscriptions prior WHERE prior.merchant_id=s.merchant_id AND prior.status='accepted'))
      OR (NEW.operation='decline' AND NEW.confirmed=0 AND s.status='offered')
      OR (NEW.operation='cancel' AND NEW.confirmed=0 AND s.status='accepted' AND s.accepted_by=u.id)
    ))
   )
 ) THEN RAISE(ABORT,'invalid subscription decision') END;
END;

CREATE TRIGGER tariff_subscription_decision_apply AFTER INSERT ON tariff_subscription_decisions BEGIN
 UPDATE tariff_subscriptions SET
   status=CASE NEW.operation WHEN 'accept' THEN 'accepted' WHEN 'cancel' THEN 'cancelled'
             WHEN 'decline' THEN 'declined' ELSE 'withdrawn' END,
   accepted_by=CASE NEW.operation WHEN 'accept' THEN NEW.actor_id ELSE accepted_by END,
   accepted_at=CASE NEW.operation WHEN 'accept' THEN NEW.created_at ELSE accepted_at END,
   due_at=CASE NEW.operation WHEN 'accept' THEN NEW.created_at ELSE due_at END
 WHERE id=NEW.subscription_id;
END;
CREATE TRIGGER tariff_subscription_decision_no_update BEFORE UPDATE ON tariff_subscription_decisions BEGIN
 SELECT RAISE(ABORT,'immutable subscription decision');
END;
CREATE TRIGGER tariff_subscription_decision_no_delete BEFORE DELETE ON tariff_subscription_decisions BEGIN
 SELECT RAISE(ABORT,'immutable subscription decision');
END;

CREATE TABLE tariff_subscription_charges (
 id TEXT PRIMARY KEY NOT NULL,
 subscription_id TEXT NOT NULL REFERENCES tariff_subscriptions(id),
 actor_id TEXT NOT NULL REFERENCES users(id),
 idempotency_key TEXT NOT NULL,
 due_at INTEGER NOT NULL,
 amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 paid_from INTEGER NOT NULL DEFAULT(unixepoch()),
 paid_until INTEGER NOT NULL CHECK(paid_until>paid_from),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 UNIQUE(subscription_id,due_at),
 UNIQUE(actor_id,idempotency_key)
) STRICT;
CREATE INDEX tariff_subscription_charges_subscription ON tariff_subscription_charges(subscription_id,paid_from DESC,id);
CREATE TRIGGER tariff_subscription_charge_guard BEFORE INSERT ON tariff_subscription_charges BEGIN
 SELECT CASE WHEN NOT EXISTS (
   SELECT 1 FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id
   JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id
   JOIN users u ON u.id=c.founder
   JOIN tariff_subscription_decisions d ON d.subscription_id=s.id AND d.operation='accept'
   WHERE s.id=NEW.subscription_id AND s.status='accepted' AND s.accepted_by=c.founder AND d.actor_id=u.id
    AND d.confirmed=1 AND d.plan_version=p.version AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
    AND NOT EXISTS(SELECT 1 FROM admin_suspensions a WHERE a.user_id=u.id)
    AND NOT EXISTS(SELECT 1 FROM control_merchant_restrictions r WHERE r.merchant_id=s.merchant_id)
    AND NEW.due_at=s.due_at AND s.due_at<=unixepoch() AND NEW.amount_minor=p.amount_minor
    AND NEW.paid_from=unixepoch() AND NEW.paid_until=NEW.paid_from+p.period_days*86400
 ) THEN RAISE(ABORT,'subscription installment unavailable') END;
END;
CREATE TRIGGER tariff_subscription_charge_settlement BEFORE INSERT ON settlement_batches WHEN NEW.event_type='tariff_subscription_charge' BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM tariff_subscription_charges x JOIN tariff_subscriptions s ON s.id=x.subscription_id
  JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id
  WHERE x.id=NEW.id AND x.actor_id=NEW.actor AND json_array_length(NEW.pairs)=1
   AND json_extract(NEW.pairs,'$[0].id')=x.id AND json_extract(NEW.pairs,'$[0].book')='velora'
   AND json_extract(NEW.pairs,'$[0].currency')='SIM:VLR' AND json_extract(NEW.pairs,'$[0].debit')=c.account_id
   AND json_extract(NEW.pairs,'$[0].credit')='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4'
   AND json_extract(NEW.pairs,'$[0].amount')=x.amount_minor
 ) THEN RAISE(ABORT,'invalid subscription settlement') END;
END;
CREATE TRIGGER tariff_subscription_charge_apply AFTER INSERT ON tariff_subscription_charges BEGIN
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT NEW.id,'tariff_subscription_charge',NEW.actor_id,json_array(json_object(
  'id',NEW.id,'book','velora','currency','SIM:VLR','debit',c.account_id,
  'credit','8c111b8d-4fdc-4c75-8cfe-0c28eadabce4','amount',NEW.amount_minor
 )) FROM tariff_subscriptions s JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id
 WHERE s.id=NEW.subscription_id;
 UPDATE tariff_subscriptions SET paid_until=NEW.paid_until,due_at=NEW.paid_until WHERE id=NEW.subscription_id;
END;
CREATE TRIGGER tariff_subscription_charge_no_update BEFORE UPDATE ON tariff_subscription_charges BEGIN
 SELECT RAISE(ABORT,'immutable subscription charge');
END;
CREATE TRIGGER tariff_subscription_charge_no_delete BEFORE DELETE ON tariff_subscription_charges BEGIN
 SELECT RAISE(ABORT,'immutable subscription charge');
END;

-- The only legal state changes follow a consent/withdraw event or a settled installment.
CREATE TRIGGER tariff_subscription_state_guard BEFORE UPDATE ON tariff_subscriptions BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.merchant_id<>OLD.merchant_id OR NEW.plan_id<>OLD.plan_id
 OR NEW.offered_by<>OLD.offered_by OR NEW.offered_at<>OLD.offered_at OR NOT (
  (OLD.status='offered' AND NEW.status='accepted' AND NEW.paid_until IS NULL AND NEW.due_at=NEW.accepted_at AND EXISTS(
    SELECT 1 FROM tariff_subscription_decisions d WHERE d.subscription_id=NEW.id AND d.operation='accept'
      AND d.actor_id=NEW.accepted_by AND d.created_at=NEW.accepted_at))
  OR (OLD.status='offered' AND NEW.status IN ('declined','withdrawn') AND NEW.accepted_by IS NULL AND NEW.paid_until IS NULL
    AND EXISTS(SELECT 1 FROM tariff_subscription_decisions d WHERE d.subscription_id=NEW.id
               AND d.operation=CASE NEW.status WHEN 'declined' THEN 'decline' ELSE 'withdraw' END))
  OR (OLD.status='accepted' AND NEW.status='cancelled' AND NEW.accepted_by IS OLD.accepted_by AND NEW.accepted_at IS OLD.accepted_at
    AND NEW.due_at IS OLD.due_at AND NEW.paid_until IS OLD.paid_until
    AND EXISTS(SELECT 1 FROM tariff_subscription_decisions d WHERE d.subscription_id=NEW.id AND d.operation='cancel'))
  OR (OLD.status='accepted' AND NEW.status='accepted' AND NEW.accepted_by IS OLD.accepted_by AND NEW.accepted_at IS OLD.accepted_at
    AND NEW.due_at=NEW.paid_until AND EXISTS(SELECT 1 FROM tariff_subscription_charges c JOIN settlement_batches b ON b.id=c.id
      WHERE c.subscription_id=NEW.id AND c.due_at=OLD.due_at AND c.paid_until=NEW.paid_until))
 ) THEN RAISE(ABORT,'invalid subscription state') END;
END;

CREATE VIEW tariff_subscription_paid_rates AS
 SELECT s.merchant_id,p.card_bps FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id
 JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id
 WHERE s.status='accepted' AND s.accepted_by=c.founder AND s.paid_until>unixepoch();

DROP VIEW payment_tariff_rates;
CREATE VIEW payment_tariff_rates AS
 WITH effective AS (
   SELECT p.id,p.amount,COALESCE(s.card_bps,m.card_bps,d.card_bps) AS card_bps,COALESCE(m.qr_free_minor,d.qr_free_minor) AS qr_free_minor,
    COALESCE(m.qr_one_minor,d.qr_one_minor) AS qr_one_minor,COALESCE(m.qr_two_minor,d.qr_two_minor) AS qr_two_minor
   FROM payment_intents p JOIN payment_terminals t ON t.id=p.terminal_id
   JOIN payment_tariffs d ON d.currency='SIM:VLR'
   LEFT JOIN control_merchant_payment_tariffs m ON m.merchant_id=t.merchant_id AND m.enabled=1
   LEFT JOIN tariff_subscription_paid_rates s ON s.merchant_id=t.merchant_id
 )
 SELECT id,card_bps,
  CASE WHEN amount<=qr_free_minor THEN 0 WHEN amount<=qr_one_minor THEN 100 WHEN amount<=qr_two_minor THEN 200 ELSE 500 END AS fast_bps
 FROM effective;

CREATE VIEW control_tariff_subscriptions_resource AS
 SELECT id,'plan' AS kind,title,
 CASE retired WHEN 1 THEN 'retired' ELSE 'published' END AS status,NULL AS merchant,NULL AS merchant_id,
 family,version,'SIM:VLR' AS currency,CAST(amount_minor AS TEXT) AS amount_minor,period_days,card_bps,created_at,
 NULL AS due_at,NULL AS paid_until,NULL AS accepted_at,NULL AS plan_id
 FROM tariff_subscription_plans
 UNION ALL
 SELECT s.id,'subscription',p.title,s.status,c.name,m.id,p.family,p.version,'SIM:VLR',
 CAST(p.amount_minor AS TEXT),p.period_days,p.card_bps,s.offered_at,s.due_at,s.paid_until,s.accepted_at,p.id
 FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id
 JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id;

-- Revenue for this product remains distinct from the acquiring commission
-- treasury that is used for refunds of payments.
CREATE TRIGGER tariff_subscription_other_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type<>'tariff_subscription_charge' BEGIN
 SELECT CASE WHEN EXISTS (SELECT 1 FROM json_each(NEW.pairs) l
    WHERE json_extract(l.value,'$.debit')='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4' OR
          json_extract(l.value,'$.credit')='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4')
 THEN RAISE(ABORT,'isolated subscription revenue') END;
END;
CREATE TRIGGER tariff_subscription_other_pair_guard BEFORE INSERT ON ledger_pairs BEGIN
 SELECT CASE WHEN NEW.debit='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4' OR NEW.credit='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4'
 THEN RAISE(ABORT,'isolated subscription revenue') END;
END;
