-- Merchant reserves and payouts for Velora simulation only. All movement reuses
-- the existing atomic settlement model. A policy change never rewrites old lots.
INSERT INTO settlement_types VALUES ('merchant_rolling_hold'),('merchant_rolling_release'),('merchant_payout');

CREATE TABLE control_reserve_policies (
    merchant_id TEXT PRIMARY KEY NOT NULL REFERENCES merchants(id),
    basis_points INTEGER NOT NULL CHECK(basis_points BETWEEN 0 AND 10000),
    hold_seconds INTEGER NOT NULL CHECK(hold_seconds BETWEEN 60 AND 7776000),
    changed_by TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    changed_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE TABLE control_reserves (
    payment_id TEXT PRIMARY KEY NOT NULL REFERENCES payment_intents(id),
    merchant_id TEXT NOT NULL REFERENCES merchants(id),
    account_id TEXT NOT NULL UNIQUE REFERENCES accounts(id),
    amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
    basis_points INTEGER NOT NULL CHECK(basis_points BETWEEN 1 AND 10000),
    held_at INTEGER NOT NULL,
    release_at INTEGER NOT NULL CHECK(release_at BETWEEN held_at + 60 AND held_at + 7776000)
) STRICT;
CREATE INDEX control_reserves_due ON control_reserves(release_at, payment_id);
CREATE INDEX control_reserves_by_merchant ON control_reserves(merchant_id, payment_id);
CREATE TABLE control_reserve_releases (
    payment_id TEXT PRIMARY KEY NOT NULL REFERENCES control_reserves(payment_id),
    id TEXT NOT NULL UNIQUE,
    cause TEXT NOT NULL CHECK(cause IN ('matured','payment_return')),
    refund_event_id TEXT,
    released_at INTEGER NOT NULL DEFAULT (unixepoch()),
    CHECK((cause='payment_return')=(refund_event_id IS NOT NULL))
) STRICT;

CREATE TRIGGER control_reserve_validate BEFORE INSERT ON control_reserves BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM payment_intents p
        JOIN payment_terminals t ON t.id=p.terminal_id AND t.merchant_id=NEW.merchant_id
        JOIN control_reserve_policies policy ON policy.merchant_id=t.merchant_id
        JOIN payment_actions e ON e.payment_id=p.id AND e.action='captured'
        JOIN settlement_batches s ON s.id=e.id AND s.event_type='payment_capture'
        JOIN payment_actuals v ON v.id=p.id
        JOIN accounts a ON a.id=NEW.account_id AND a.kind='fund'
        WHERE p.id=NEW.payment_id AND a.book='velora' AND a.currency='SIM:VLR'
            AND NOT EXISTS(SELECT 1 FROM postings WHERE account_id=a.id)
            AND NOT EXISTS(SELECT 1 FROM companies WHERE account_id=a.id)
            AND NOT EXISTS(SELECT 1 FROM payment_intents WHERE hold_account=a.id)
            AND NEW.basis_points=policy.basis_points
            AND NEW.held_at=e.created_at
            AND NEW.release_at=NEW.held_at+policy.hold_seconds
            AND NEW.amount=(v.captured_amount-v.fee_minor)*policy.basis_points/10000
    ) THEN RAISE(ABORT,'invalid rolling reserve lot') END;
END;
CREATE TRIGGER control_reserve_apply AFTER INSERT ON control_reserves BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
    SELECT NEW.account_id,'merchant_rolling_hold',p.merchant_owner,
        json_array(json_object('id',NEW.account_id,'book','velora','currency','SIM:VLR',
             'debit',p.merchant_account,'credit',NEW.account_id,'amount',NEW.amount))
    FROM payment_context p WHERE p.id=NEW.payment_id;
END;
CREATE TRIGGER control_reserve_immutable_u BEFORE UPDATE ON control_reserves
BEGIN SELECT RAISE(ABORT,'immutable rolling reserve lot'); END;
CREATE TRIGGER control_reserve_immutable_d BEFORE DELETE ON control_reserves
BEGIN SELECT RAISE(ABORT,'immutable rolling reserve lot'); END;

-- Trigger on the actual capture batch rather than HTTP, so devices, mobile and
-- web share the same rule and the reserve is already funded when capture commits.
CREATE TRIGGER control_reserve_from_capture AFTER INSERT ON settlement_batches
WHEN NEW.event_type='payment_capture' BEGIN
    INSERT INTO accounts(id,book,currency,kind)
    SELECT 'rolling:'||e.payment_id,'velora','SIM:VLR','fund'
    FROM payment_actions e JOIN payment_intents p ON p.id=e.payment_id
    JOIN payment_terminals t ON t.id=p.terminal_id
    JOIN control_reserve_policies r ON r.merchant_id=t.merchant_id
    JOIN payment_actuals v ON v.id=p.id
    WHERE e.id=NEW.id AND (v.captured_amount-v.fee_minor)*r.basis_points/10000>0;
    INSERT INTO control_reserves(payment_id,merchant_id,account_id,amount,basis_points,held_at,release_at)
    SELECT p.id,t.merchant_id,'rolling:'||p.id,(v.captured_amount-v.fee_minor)*r.basis_points/10000,
           r.basis_points,e.created_at,e.created_at+r.hold_seconds
    FROM payment_actions e JOIN payment_intents p ON p.id=e.payment_id
    JOIN payment_terminals t ON t.id=p.terminal_id
    JOIN control_reserve_policies r ON r.merchant_id=t.merchant_id
    JOIN payment_actuals v ON v.id=p.id
    WHERE e.id=NEW.id AND (v.captured_amount-v.fee_minor)*r.basis_points/10000>0;
END;

CREATE TRIGGER control_reserve_release_validate BEFORE INSERT ON control_reserve_releases BEGIN
    SELECT CASE WHEN NEW.released_at<>unixepoch() OR NOT EXISTS(
        SELECT 1 FROM control_reserves r WHERE r.payment_id=NEW.payment_id
          AND ((NEW.cause='matured' AND r.release_at<=unixepoch()) OR
               (NEW.cause='payment_return' AND EXISTS(
                 SELECT 1 FROM payment_actions e
                 JOIN payment_intents p ON p.id=e.payment_id
                 WHERE e.id=NEW.refund_event_id AND e.payment_id=r.payment_id
                   AND e.action='refunded' AND p.status='captured'
                   AND NOT EXISTS(SELECT 1 FROM settlement_batches WHERE id=e.id)
               )))
    ) THEN RAISE(ABORT,'rolling reserve release unavailable') END;
END;
CREATE TRIGGER control_reserve_release_apply AFTER INSERT ON control_reserve_releases BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
    SELECT NEW.id,'merchant_rolling_release',p.merchant_owner,
        json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR',
             'debit',r.account_id,'credit',p.merchant_account,'amount',r.amount))
    FROM control_reserves r JOIN payment_context p ON p.id=r.payment_id
    WHERE r.payment_id=NEW.payment_id;
END;
CREATE TRIGGER control_reserve_release_immutable_u BEFORE UPDATE ON control_reserve_releases
BEGIN SELECT RAISE(ABORT,'immutable rolling reserve release'); END;
CREATE TRIGGER control_reserve_release_immutable_d BEFORE DELETE ON control_reserve_releases
BEGIN SELECT RAISE(ABORT,'immutable rolling reserve release'); END;

-- Release refunded proceeds before the existing refund debits eligible funds.
-- Keep both in the guarded payment action, independent of SQLite trigger order.
DROP TRIGGER payment_action_apply;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
    INSERT INTO control_reserve_releases(payment_id,id,cause,refund_event_id)
    SELECT r.payment_id,'release:'||r.payment_id,'payment_return',e.id
    FROM payment_actions e JOIN control_reserves r ON r.payment_id=e.payment_id
    LEFT JOIN control_reserve_releases x ON x.payment_id=r.payment_id
    WHERE e.id=NEW.id AND NEW.action='refunded' AND e.action='refunded' AND x.payment_id IS NULL;
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT p.id,p.event_type,p.actor,
   (SELECT json_group_array(json_object(
      'id',CASE WHEN l.leg=0 THEN p.id ELSE lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))) END,
      'book',l.book,'currency','SIM:VLR','debit',l.debit,'credit',l.credit,'amount',l.amount))
    FROM (SELECT * FROM payment_settlement_legs WHERE id=p.id ORDER BY leg) l)
 FROM payment_settlement_plan p WHERE p.id=NEW.id;
 UPDATE payment_intents SET status=CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END,card_id=COALESCE(NEW.card_id,card_id),buyer=CASE WHEN NEW.action='authorized' THEN NEW.actor ELSE buyer END,hold_account=CASE WHEN NEW.action='authorized' THEN NEW.id ELSE hold_account END,hold_expires_at=CASE WHEN NEW.action='authorized' THEN NEW.created_at+COALESCE(NEW.issuer_hold_seconds,authorization_hold_seconds) ELSE hold_expires_at END,changed_at=NEW.created_at,last_event=NEW.id WHERE id=NEW.payment_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'payment_'||NEW.action,json_object('payment_id',NEW.payment_id));
END;

CREATE TABLE control_payouts (
    id TEXT PRIMARY KEY NOT NULL,
    merchant_id TEXT NOT NULL REFERENCES merchants(id),
    actor TEXT NOT NULL REFERENCES users(id),
    idempotency_key TEXT NOT NULL,
    destination_id TEXT NOT NULL REFERENCES accounts(id),
    amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE(actor,idempotency_key)
) STRICT;
CREATE INDEX control_payouts_merchant ON control_payouts(merchant_id,created_at DESC,id);
CREATE TRIGGER control_payout_validate BEFORE INSERT ON control_payouts BEGIN
    SELECT CASE WHEN NOT EXISTS (
        SELECT 1 FROM merchants m JOIN companies c ON c.id=m.company_id
        JOIN users u ON u.id=c.founder
        JOIN accounts a ON a.owner_id=u.id AND a.kind='deposit'
          AND a.book='velora' AND a.currency='SIM:VLR'
        WHERE m.id=NEW.merchant_id AND a.id=NEW.destination_id
          AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
          AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
    ) THEN RAISE(ABORT,'invalid merchant payout destination') END;
END;
CREATE TRIGGER control_payout_apply AFTER INSERT ON control_payouts BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
    SELECT NEW.id,'merchant_payout',NEW.actor,
       json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR',
          'debit',c.account_id,'credit',NEW.destination_id,'amount',NEW.amount))
    FROM merchants m JOIN companies c ON c.id=m.company_id WHERE m.id=NEW.merchant_id;
    INSERT INTO outbox(id,event_type,payload)
    VALUES(NEW.id,'merchant_payout',json_object('merchant_id',NEW.merchant_id,'amount_minor',CAST(NEW.amount AS TEXT)));
END;
CREATE TRIGGER control_payout_immutable_u BEFORE UPDATE ON control_payouts
BEGIN SELECT RAISE(ABORT,'immutable merchant payout'); END;
CREATE TRIGGER control_payout_immutable_d BEFORE DELETE ON control_payouts
BEGIN SELECT RAISE(ABORT,'immutable merchant payout'); END;

-- Bind specialized movements to an exact audited event, even if a future
-- caller tries to insert raw settlement batches with these event types.
CREATE VIEW control_merchant_legs AS
    SELECT r.account_id AS id,'merchant_rolling_hold' AS event_type,p.merchant_owner AS actor,
        p.merchant_account AS debit,r.account_id AS credit,r.amount
    FROM control_reserves r JOIN payment_context p ON p.id=r.payment_id
    UNION ALL SELECT x.id,'merchant_rolling_release',p.merchant_owner,r.account_id,p.merchant_account,r.amount
    FROM control_reserve_releases x JOIN control_reserves r ON r.payment_id=x.payment_id
    JOIN payment_context p ON p.id=r.payment_id
    UNION ALL SELECT x.id,'merchant_payout',x.actor,c.account_id,x.destination_id,x.amount
    FROM control_payouts x JOIN merchants m ON m.id=x.merchant_id JOIN companies c ON c.id=m.company_id;

CREATE TRIGGER control_merchant_batch_guard BEFORE INSERT ON settlement_batches
WHEN NEW.event_type IN ('merchant_rolling_hold','merchant_rolling_release','merchant_payout') BEGIN
    SELECT CASE WHEN NOT EXISTS(
       SELECT 1 FROM control_merchant_legs l WHERE l.id=NEW.id AND l.event_type=NEW.event_type
         AND l.actor=NEW.actor AND json_array_length(NEW.pairs)=1
         AND json_extract(NEW.pairs,'$[0].id')=NEW.id
         AND json_extract(NEW.pairs,'$[0].book')='velora'
         AND json_extract(NEW.pairs,'$[0].currency')='SIM:VLR'
         AND json_extract(NEW.pairs,'$[0].debit')=l.debit
         AND json_extract(NEW.pairs,'$[0].credit')=l.credit
         AND json_extract(NEW.pairs,'$[0].amount')=l.amount
    ) THEN RAISE(ABORT,'invalid merchant settlement') END;
END;

CREATE VIEW control_payout_overview AS
    SELECT p.id,p.merchant_id,c.name AS merchant,p.actor,'SIM:VLR' AS currency,
           CAST(p.amount AS TEXT) AS amount_minor,p.created_at,
           CASE WHEN s.id IS NULL THEN 'mismatch' ELSE 'completed' END AS status,p.reason
    FROM control_payouts p JOIN merchants m ON m.id=p.merchant_id
    JOIN companies c ON c.id=m.company_id LEFT JOIN settlement_batches s ON s.id=p.id;
CREATE VIEW control_reserve_overview AS
    SELECT r.payment_id AS id,r.merchant_id,c.name AS merchant,'SIM:VLR' AS currency,
           CAST(r.amount AS TEXT) AS amount_minor,r.basis_points,r.held_at,r.release_at,
           x.released_at,CASE WHEN x.id IS NOT NULL THEN 'released'
             WHEN r.release_at<=unixepoch() THEN 'due' ELSE 'held' END AS status
    FROM control_reserves r JOIN merchants m ON m.id=r.merchant_id
    JOIN companies c ON c.id=m.company_id LEFT JOIN control_reserve_releases x ON x.payment_id=r.payment_id;
CREATE VIEW control_reconciliation AS
    SELECT 'bank:'||id AS id,'bank_reserve' AS kind,id AS subject_id,currency,
           CAST(reserve_minor AS TEXT) AS expected_minor,CAST(cb_liability_minor AS TEXT) AS observed_minor
    FROM bank_reserve_report WHERE reserve_minor<>cb_liability_minor OR reserve_minor<0
    UNION ALL SELECT 'hold:'||p.id,'payment_hold',p.id,'SIM:VLR',
           CAST(CASE WHEN p.status='authorized' THEN p.amount ELSE 0 END AS TEXT),CAST(b.balance AS TEXT)
    FROM payment_intents p JOIN account_balances b ON b.id=p.hold_account
    WHERE b.balance<>CASE WHEN p.status='authorized' THEN p.amount ELSE 0 END
    UNION ALL SELECT 'rolling:'||r.payment_id,'rolling_reserve',r.payment_id,'SIM:VLR',
           CAST(CASE WHEN x.id IS NULL THEN r.amount ELSE 0 END AS TEXT),CAST(b.balance AS TEXT)
    FROM control_reserves r JOIN account_balances b ON b.id=r.account_id
    LEFT JOIN control_reserve_releases x ON x.payment_id=r.payment_id
    WHERE b.balance<>CASE WHEN x.id IS NULL THEN r.amount ELSE 0 END
    UNION ALL SELECT 'movement:'||l.id,l.event_type,l.id,'SIM:VLR',CAST(l.amount AS TEXT),
           CAST(COALESCE(json_extract(s.pairs,'$[0].amount'),0) AS TEXT)
    FROM control_merchant_legs l LEFT JOIN settlement_batches s ON s.id=l.id AND s.event_type=l.event_type
    WHERE l.amount IS NOT json_extract(s.pairs,'$[0].amount')
       OR l.debit IS NOT json_extract(s.pairs,'$[0].debit')
       OR l.credit IS NOT json_extract(s.pairs,'$[0].credit')
    UNION ALL SELECT 'action:'||e.id,'payment_action',e.payment_id,'SIM:VLR',NULL,NULL
    FROM payment_actions e LEFT JOIN settlement_batches s ON s.id=e.id
    WHERE (e.action IN ('authorized','captured','refunded') AND s.id IS NULL)
       OR (e.action IN ('cancelled','expired') AND EXISTS(
           SELECT 1 FROM payment_actions a WHERE a.payment_id=e.payment_id AND a.action='authorized'
       ) AND s.id IS NULL);

