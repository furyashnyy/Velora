-- Schedules are opt-in. Amounts are simulation-only, and never include a
-- different merchant's money or this merchant's reserved capture proceeds.
CREATE TABLE control_payout_schedules (
    merchant_id TEXT PRIMARY KEY NOT NULL REFERENCES merchants(id),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    interval_seconds INTEGER NOT NULL CHECK(interval_seconds BETWEEN 3600 AND 2678400),
    minimum INTEGER NOT NULL CHECK(minimum BETWEEN 1 AND 1000000000000),
    maximum INTEGER NOT NULL CHECK(maximum BETWEEN minimum AND 1000000000000),
    retained INTEGER NOT NULL CHECK(retained BETWEEN 0 AND 1000000000000),
    next_run_at INTEGER NOT NULL,
    changed_by TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    changed_at INTEGER NOT NULL DEFAULT (unixepoch()),
    version INTEGER NOT NULL DEFAULT 1 CHECK(version>0)
) STRICT;
CREATE INDEX control_payout_schedules_due ON control_payout_schedules(next_run_at,merchant_id) WHERE enabled=1;
CREATE TABLE control_payout_runs (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_id TEXT NOT NULL REFERENCES control_payout_schedules(merchant_id),
    due_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL DEFAULT(unixepoch()),
    status TEXT NOT NULL CHECK(status IN ('completed','below_minimum','restricted')),
    amount INTEGER NOT NULL CHECK(amount BETWEEN 0 AND 1000000000000),
    CHECK((status='completed')=(amount>0)),
    UNIQUE(merchant_id,due_at)
) STRICT;
CREATE VIEW control_payout_due_amount AS
    SELECT s.merchant_id,c.founder,s.changed_by,s.minimum,s.next_run_at,s.interval_seconds,
           min(s.maximum,max(0,a.balance-s.retained)) AS amount,d.id AS destination
    FROM control_payout_schedules s
    JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id
    JOIN account_balances a ON a.id=c.account_id
    LEFT JOIN users u ON u.id=c.founder AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
       AND NOT EXISTS(SELECT 1 FROM admin_suspensions x WHERE x.user_id=u.id)
    LEFT JOIN users operator ON operator.id=s.changed_by AND operator.deleted_at IS NULL
       AND operator.deletion_requested_at IS NULL AND NOT EXISTS(SELECT 1 FROM admin_suspensions x WHERE x.user_id=operator.id)
    LEFT JOIN accounts d ON d.kind='deposit' AND d.book='velora' AND d.currency='SIM:VLR'
       AND d.owner_id=u.id AND operator.id IS NOT NULL
    WHERE s.enabled=1 AND s.next_run_at<=unixepoch();
CREATE TRIGGER control_payout_run_guard BEFORE INSERT ON control_payout_runs BEGIN
    SELECT CASE WHEN NOT EXISTS(
      SELECT 1 FROM control_payout_due_amount p WHERE p.merchant_id=NEW.merchant_id AND p.next_run_at=NEW.due_at
        AND NEW.status=CASE WHEN p.destination IS NULL THEN 'restricted'
                            WHEN p.amount<p.minimum THEN 'below_minimum' ELSE 'completed' END
        AND NEW.amount=CASE WHEN p.destination IS NOT NULL AND p.amount>=p.minimum THEN p.amount ELSE 0 END
    ) THEN RAISE(ABORT,'invalid payout schedule run') END;
END;
CREATE TRIGGER control_payout_run_apply AFTER INSERT ON control_payout_runs BEGIN
    INSERT INTO control_payouts(id,merchant_id,actor,idempotency_key,destination_id,amount,reason)
    SELECT NEW.id,p.merchant_id,p.changed_by,'scheduled:'||NEW.id,p.destination,NEW.amount,'Scheduled merchant payout'
    FROM control_payout_due_amount p WHERE p.merchant_id=NEW.merchant_id AND NEW.status='completed';
    UPDATE control_payout_schedules
    SET next_run_at=unixepoch()+interval_seconds WHERE merchant_id=NEW.merchant_id;
END;
CREATE TRIGGER control_payout_run_immutable_u BEFORE UPDATE ON control_payout_runs
BEGIN SELECT RAISE(ABORT,'immutable payout run'); END;
CREATE TRIGGER control_payout_run_immutable_d BEFORE DELETE ON control_payout_runs
BEGIN SELECT RAISE(ABORT,'immutable payout run'); END;
CREATE VIEW control_payout_schedule_overview AS
    SELECT s.merchant_id AS id,c.name AS merchant,s.enabled,s.interval_seconds,
        CAST(s.minimum AS TEXT) AS minimum_minor,CAST(s.maximum AS TEXT) AS maximum_minor,
        CAST(s.retained AS TEXT) AS retained_minor,s.next_run_at,s.changed_by,s.reason,s.changed_at,s.version,
        (SELECT r.status FROM control_payout_runs r
         WHERE r.merchant_id=s.merchant_id ORDER BY r.due_at DESC LIMIT 1) AS last_status
    FROM control_payout_schedules s JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id;

-- Opt-in automatic capture is snapshotted for an ordinary fixed-amount intent.
-- Explicit verification/estimated/custom-hold invoices always remain manual.
CREATE TABLE control_auto_capture_policies (
    merchant_id TEXT PRIMARY KEY NOT NULL REFERENCES merchants(id),
    enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
    changed_by TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    changed_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TABLE control_auto_capture_intents(
    payment_id TEXT PRIMARY KEY NOT NULL REFERENCES payment_intents(id)
) STRICT;
CREATE TRIGGER control_auto_capture_snapshot AFTER INSERT ON payment_intents
WHEN NEW.card_authorization=0 AND NEW.verification_only=0 AND NEW.authorization_hold_seconds IS NULL BEGIN
    INSERT INTO control_auto_capture_intents(payment_id) SELECT NEW.id
    FROM payment_terminals t JOIN control_auto_capture_policies p ON p.merchant_id=t.merchant_id
    WHERE t.id=NEW.terminal_id AND p.enabled=1;
END;
CREATE TRIGGER control_auto_snapshot_no_update BEFORE UPDATE ON control_auto_capture_intents
BEGIN SELECT RAISE(ABORT,'immutable automatic capture snapshot'); END;
CREATE TRIGGER control_auto_snapshot_no_delete BEFORE DELETE ON control_auto_capture_intents
BEGIN SELECT RAISE(ABORT,'immutable automatic capture snapshot'); END;

-- Preserve legacy rows from 0056, but new returns have exactly one payer
-- credit. The source split remains visible inside the settlement batch.
ALTER TABLE control_payment_returns ADD COLUMN single_payer_credit INTEGER NOT NULL DEFAULT 0
    CHECK(single_payer_credit IN (0,1));
DROP VIEW control_payment_return_legs;
CREATE VIEW control_payment_return_legs AS
    WITH r AS (
      SELECT x.*,p.merchant_account,b.id AS buyer_account,b.book AS issuer,
             rt.issuer_asset,rt.issuer_liability,rt.acquirer_asset,rt.acquirer_liability,rt.clearing_book,
             l.account_id AS reserve_account
      FROM control_payment_returns x JOIN payment_context p ON p.id=x.payment_id
      JOIN accounts b ON b.id=p.buyer_account
      JOIN payment_issuer_routes rt ON rt.bank_id=b.book
      LEFT JOIN control_reserves l ON l.payment_id=p.id
    ), legs(id,ord,book,debit,credit,amount) AS (
      SELECT id,-1,'velora',reserve_account,merchant_account,reserve_draw FROM r
        WHERE single_payer_credit=1 AND reserve_draw>0
      UNION ALL SELECT id,0,'velora',merchant_account,CASE issuer WHEN 'velora' THEN buyer_account ELSE acquirer_asset END,
          amount-CASE WHEN single_payer_credit=0 THEN reserve_draw ELSE 0 END
        FROM r WHERE single_payer_credit=1 OR amount>reserve_draw
      UNION ALL SELECT id,1,'velora',reserve_account,CASE issuer WHEN 'velora' THEN buyer_account ELSE acquirer_asset END,
          reserve_draw FROM r WHERE single_payer_credit=0 AND reserve_draw>0
      UNION ALL SELECT id,2,clearing_book,acquirer_liability,issuer_liability,amount FROM r WHERE issuer<>'velora'
      UNION ALL SELECT id,3,issuer,issuer_asset,buyer_account,amount FROM r WHERE issuer<>'velora'
      UNION ALL SELECT id,4,'velora','00000000-0000-4000-8000-000000000005',merchant_account,fee FROM r WHERE fee>0
    )
    SELECT id,row_number() OVER (PARTITION BY id ORDER BY ord)-1 AS leg,book,debit,credit,amount FROM legs;

DROP TRIGGER control_dispute_decision_apply;
CREATE TRIGGER control_dispute_decision_apply AFTER INSERT ON control_dispute_decisions
WHEN NEW.outcome='upheld' BEGIN
    INSERT INTO control_payment_returns(id,payment_id,kind,source,actor,idempotency_key,
        dispute_id,amount,fee,reserve_draw,reason,single_payer_credit)
    SELECT NEW.id,p.id,'chargeback','dispute',NEW.actor,NEW.id,d.id,d.amount,n.fee,
           min(p.reserve_available,d.amount-n.fee),NEW.reason,1
    FROM control_disputes d JOIN control_payment_return_context p ON p.id=d.payment_id
    JOIN (SELECT q.id, (CASE WHEN q.returned+x.amount=q.captured THEN q.captured_fee
             ELSE min(q.captured_fee,((q.returned+x.amount)*q.fee_bps+5000)/10000)
           END)-q.refunded_fee AS fee
          FROM control_disputes x JOIN control_payment_return_context q ON q.id=x.payment_id
          WHERE x.id=NEW.dispute_id) n ON n.id=p.id
    WHERE d.id=NEW.dispute_id;
END;

-- Extend the same signed and leased durable queue rather than creating a
-- different webhooks path. Preserve old event IDs, leases and retry counts.
DROP TRIGGER pay_webhook_enqueue;
DROP INDEX pay_webhook_due;
ALTER TABLE pay_webhook_events RENAME TO pay_webhook_events_legacy;
CREATE TABLE pay_webhook_events (
    enqueue_order INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    terminal_id TEXT NOT NULL,
    version TEXT NOT NULL,
    payload TEXT NOT NULL CHECK(json_valid(payload)),
    created_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK(attempts BETWEEN 0 AND 12),
    next_attempt_at INTEGER NOT NULL DEFAULT(unixepoch()),
    lease_until INTEGER NOT NULL DEFAULT 0,
    delivered_at INTEGER
) STRICT;
INSERT INTO pay_webhook_events(id,terminal_id,version,payload,created_at,attempts,next_attempt_at,lease_until,delivered_at)
 SELECT id,terminal_id,version,payload,created_at,attempts,next_attempt_at,lease_until,delivered_at
 FROM pay_webhook_events_legacy ORDER BY created_at,id;
DROP TABLE pay_webhook_events_legacy;
CREATE INDEX pay_webhook_due ON pay_webhook_events(terminal_id,version,next_attempt_at,created_at,enqueue_order)
 WHERE delivered_at IS NULL AND attempts<12;
CREATE TRIGGER control_webhook_source_guard BEFORE INSERT ON pay_webhook_events BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM payment_actions WHERE id=NEW.id)
             AND NOT EXISTS(SELECT 1 FROM control_payment_returns WHERE id=NEW.id)
             THEN RAISE(ABORT,'unknown payment webhook event') END;
END;
CREATE TRIGGER pay_webhook_enqueue AFTER INSERT ON payment_actions BEGIN
 INSERT INTO pay_checkout_returns(payment_id,return_url)
 SELECT NEW.payment_id,t.return_url FROM payment_intents p
 JOIN pay_webhook_targets t ON t.terminal_id=p.terminal_id
 WHERE p.id=NEW.payment_id AND NEW.action='created' AND t.return_url IS NOT NULL;
 INSERT INTO pay_webhook_events(id,terminal_id,version,payload,created_at)
 SELECT NEW.id,p.terminal_id,t.version,json_object(
 'id',NEW.id,'type','payment.'||NEW.action,'created_at',NEW.created_at,
 'data',json_patch(json_object('id',p.id,'terminal_id',p.terminal_id,'amount_minor',CAST(CASE WHEN NEW.action='captured' THEN COALESCE(NEW.capture_amount,p.amount) WHEN NEW.action='refunded' THEN COALESCE(a.captured_amount,p.amount) ELSE p.amount END AS TEXT),
 'currency','SIM:VLR','status',CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END),
 CASE WHEN p.card_authorization=1 THEN json_object('card_authorization',json('true'),'authorized_ceiling_minor',CAST(p.amount AS TEXT)) ELSE json('{}') END)),NEW.created_at
 FROM payment_intents p JOIN payment_actuals a ON a.id=p.id JOIN pay_webhook_targets t ON t.terminal_id=p.terminal_id
 WHERE p.id=NEW.payment_id AND t.version IS NOT NULL;
END;

CREATE TRIGGER control_return_webhook_enqueue AFTER INSERT ON control_payment_returns BEGIN
 INSERT INTO pay_webhook_events(id,terminal_id,version,payload,created_at)
 SELECT NEW.id,p.terminal_id,t.version,json_object(
     'id',NEW.id,'type',CASE NEW.kind WHEN 'chargeback' THEN 'payment.chargeback'
        ELSE CASE d.fully_refunded WHEN 1 THEN 'payment.refunded' ELSE 'payment.partially_refunded' END END,
     'created_at',NEW.created_at,'data',json_object('id',p.id,'terminal_id',p.terminal_id,
         'amount_minor',CAST(NEW.amount AS TEXT),'returned_amount_minor',CAST(d.returned_minor AS TEXT),
         'currency','SIM:VLR','status',CASE d.fully_refunded WHEN 1 THEN 'refunded' ELSE 'captured' END)),
     NEW.created_at
 FROM payment_intents p JOIN pay_webhook_targets t ON t.terminal_id=p.terminal_id
 JOIN control_payment_return_display d ON d.id=p.id WHERE p.id=NEW.payment_id AND t.version IS NOT NULL;
END;
