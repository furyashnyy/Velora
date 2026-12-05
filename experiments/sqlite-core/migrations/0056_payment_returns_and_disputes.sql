-- Refunds and resolved disputes use the same exact, journaled money paths.
INSERT INTO settlement_types VALUES ('payment_partial_return'),('payment_chargeback');

CREATE TABLE control_disputes (
    id TEXT PRIMARY KEY NOT NULL,
    payment_id TEXT NOT NULL UNIQUE REFERENCES payment_intents(id),
    opened_by TEXT NOT NULL REFERENCES users(id),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
    opened_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE TABLE control_dispute_evidence (
    id TEXT PRIMARY KEY NOT NULL,
    dispute_id TEXT NOT NULL REFERENCES control_disputes(id),
    actor TEXT NOT NULL REFERENCES users(id),
    evidence TEXT NOT NULL CHECK(length(trim(evidence)) BETWEEN 4 AND 2000),
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX control_dispute_evidence_dispute ON control_dispute_evidence(dispute_id,created_at,id);
CREATE TABLE control_dispute_decisions (
    dispute_id TEXT PRIMARY KEY NOT NULL REFERENCES control_disputes(id),
    id TEXT NOT NULL UNIQUE,
    actor TEXT NOT NULL REFERENCES users(id),
    outcome TEXT NOT NULL CHECK(outcome IN ('upheld','rejected')),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    decided_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE control_payment_returns (
    id TEXT PRIMARY KEY NOT NULL,
    payment_id TEXT NOT NULL REFERENCES payment_intents(id),
    kind TEXT NOT NULL CHECK(kind IN ('refund','chargeback')),
    source TEXT NOT NULL CHECK(source IN ('control','network','dispute')),
    actor TEXT NOT NULL REFERENCES users(id),
    idempotency_key TEXT NOT NULL,
    dispute_id TEXT UNIQUE REFERENCES control_disputes(id),
    amount INTEGER NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
    fee INTEGER NOT NULL CHECK(fee BETWEEN 0 AND amount),
    reserve_draw INTEGER NOT NULL CHECK(reserve_draw BETWEEN 0 AND amount-fee),
    reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 240),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE(source,actor,idempotency_key),
    CHECK((kind='chargeback')=(source='dispute') AND (kind='chargeback')=(dispute_id IS NOT NULL))
) STRICT;
CREATE INDEX control_payment_returns_payment ON control_payment_returns(payment_id);
CREATE INDEX control_payment_returns_draws ON control_payment_returns(payment_id) WHERE reserve_draw>0;

CREATE VIEW control_return_totals AS
  SELECT payment_id, sum(amount) AS returned, sum(fee) AS refunded_fee,
         sum(reserve_draw) AS drawn
  FROM control_payment_returns GROUP BY payment_id;
CREATE VIEW control_payment_return_context AS
    SELECT p.id,p.status,p.buyer,p.merchant_owner,p.merchant_account,p.buyer_account,
        v.captured_amount AS captured,v.fee_minor AS captured_fee,COALESCE(a.fee_bps,0) AS fee_bps,
        COALESCE(t.returned,0) AS returned,COALESCE(t.refunded_fee,0) AS refunded_fee,
        CASE WHEN r.id IS NULL AND l.payment_id IS NOT NULL THEN l.amount-COALESCE(t.drawn,0)
             ELSE 0 END AS reserve_available
    FROM payment_context p JOIN payment_actuals v ON v.id=p.id
    LEFT JOIN payment_actions a ON a.payment_id=p.id AND a.action='authorized'
    LEFT JOIN control_return_totals t ON t.payment_id=p.id
    LEFT JOIN control_reserves l ON l.payment_id=p.id
    LEFT JOIN control_reserve_releases r ON r.payment_id=p.id;

CREATE TRIGGER control_disputes_open BEFORE INSERT ON control_disputes BEGIN
    SELECT CASE WHEN NOT EXISTS(
        SELECT 1 FROM control_payment_return_context p
        WHERE p.id=NEW.payment_id AND p.status='captured' AND NEW.amount<=p.captured-p.returned
    ) THEN RAISE(ABORT,'dispute amount unavailable') END;
END;
CREATE TRIGGER control_dispute_evidence_guard BEFORE INSERT ON control_dispute_evidence BEGIN
    SELECT CASE WHEN EXISTS(SELECT 1 FROM control_dispute_decisions WHERE dispute_id=NEW.dispute_id)
        OR (SELECT count(*) FROM control_dispute_evidence WHERE dispute_id=NEW.dispute_id)>=100
    THEN RAISE(ABORT,'dispute evidence unavailable') END;
END;
CREATE TRIGGER control_dispute_decision_guard BEFORE INSERT ON control_dispute_decisions
WHEN NEW.outcome='upheld' BEGIN
    SELECT CASE WHEN NOT EXISTS(
        SELECT 1 FROM control_disputes d JOIN control_payment_return_context p ON p.id=d.payment_id
        WHERE d.id=NEW.dispute_id AND p.status='captured' AND d.amount<=p.captured-p.returned
    ) THEN RAISE(ABORT,'dispute amount unavailable') END;
END;
CREATE TRIGGER control_disputes_update BEFORE UPDATE ON control_disputes
BEGIN SELECT RAISE(ABORT,'immutable dispute'); END;
CREATE TRIGGER control_disputes_delete BEFORE DELETE ON control_disputes
BEGIN SELECT RAISE(ABORT,'immutable dispute'); END;
CREATE TRIGGER control_dispute_evidence_update BEFORE UPDATE ON control_dispute_evidence
BEGIN SELECT RAISE(ABORT,'immutable dispute evidence'); END;
CREATE TRIGGER control_dispute_evidence_delete BEFORE DELETE ON control_dispute_evidence
BEGIN SELECT RAISE(ABORT,'immutable dispute evidence'); END;
CREATE TRIGGER control_dispute_decision_update BEFORE UPDATE ON control_dispute_decisions
BEGIN SELECT RAISE(ABORT,'immutable dispute decision'); END;
CREATE TRIGGER control_dispute_decision_delete BEFORE DELETE ON control_dispute_decisions
BEGIN SELECT RAISE(ABORT,'immutable dispute decision'); END;

CREATE TRIGGER control_payment_return_guard BEFORE INSERT ON control_payment_returns BEGIN
    SELECT CASE WHEN NOT EXISTS(
        SELECT 1 FROM control_payment_return_context p WHERE p.id=NEW.payment_id
          AND p.status='captured' AND NEW.amount<=p.captured-p.returned
          AND (NEW.source<>'network' OR (p.merchant_owner=NEW.actor AND NEW.amount=p.captured-p.returned))
          AND NEW.fee=(CASE WHEN p.returned+NEW.amount=p.captured THEN p.captured_fee
                 ELSE min(p.captured_fee,((p.returned+NEW.amount)*p.fee_bps+5000)/10000)
                END)-p.refunded_fee
          AND NEW.reserve_draw=min(p.reserve_available,NEW.amount-NEW.fee)
    ) THEN RAISE(ABORT,'return amount unavailable') END;
    SELECT CASE WHEN NEW.kind='chargeback' AND NOT EXISTS(
        SELECT 1 FROM control_disputes d JOIN control_dispute_decisions c ON c.dispute_id=d.id
        WHERE c.id=NEW.id AND c.outcome='upheld' AND c.actor=NEW.actor
          AND d.id=NEW.dispute_id AND d.payment_id=NEW.payment_id AND d.amount=NEW.amount
    ) THEN RAISE(ABORT,'unapproved chargeback') END;
END;
CREATE TRIGGER control_payment_return_update BEFORE UPDATE ON control_payment_returns
BEGIN SELECT RAISE(ABORT,'immutable payment return'); END;
CREATE TRIGGER control_payment_return_delete BEFORE DELETE ON control_payment_returns
BEGIN SELECT RAISE(ABORT,'immutable payment return'); END;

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
      SELECT id,0,'velora',merchant_account,CASE issuer WHEN 'velora' THEN buyer_account ELSE acquirer_asset END,
          amount-reserve_draw FROM r WHERE amount>reserve_draw
      UNION ALL SELECT id,1,'velora',reserve_account,CASE issuer WHEN 'velora' THEN buyer_account ELSE acquirer_asset END,
          reserve_draw FROM r WHERE reserve_draw>0
      UNION ALL SELECT id,2,clearing_book,acquirer_liability,issuer_liability,amount FROM r WHERE issuer<>'velora'
      UNION ALL SELECT id,3,issuer,issuer_asset,buyer_account,amount FROM r WHERE issuer<>'velora'
      UNION ALL SELECT id,4,'velora','00000000-0000-4000-8000-000000000005',merchant_account,fee FROM r WHERE fee>0
    )
    SELECT id,row_number() OVER (PARTITION BY id ORDER BY ord)-1 AS leg,book,debit,credit,amount FROM legs;

CREATE TRIGGER control_payment_return_batch_guard BEFORE INSERT ON settlement_batches
WHEN NEW.event_type IN ('payment_partial_return','payment_chargeback') BEGIN
    SELECT CASE WHEN NOT EXISTS(
        SELECT 1 FROM control_payment_returns r WHERE r.id=NEW.id AND r.actor=NEW.actor
          AND NEW.event_type=CASE r.kind WHEN 'refund' THEN 'payment_partial_return' ELSE 'payment_chargeback' END
          AND json_array_length(NEW.pairs)=(SELECT count(*) FROM control_payment_return_legs WHERE id=r.id)
          AND NOT EXISTS (
            SELECT 1 FROM control_payment_return_legs l WHERE l.id=r.id AND NOT EXISTS(
              SELECT 1 FROM json_each(NEW.pairs) j WHERE j.key=l.leg
                AND (l.leg<>0 OR json_extract(j.value,'$.id')=r.id)
                AND json_extract(j.value,'$.book')=l.book
                AND json_extract(j.value,'$.currency')='SIM:VLR'
                AND json_extract(j.value,'$.debit')=l.debit
                AND json_extract(j.value,'$.credit')=l.credit
                AND json_extract(j.value,'$.amount')=l.amount
            )
          )
    ) THEN RAISE(ABORT,'invalid return settlement') END;
END;
CREATE TRIGGER control_payment_return_apply AFTER INSERT ON control_payment_returns BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
    VALUES(NEW.id,CASE NEW.kind WHEN 'refund' THEN 'payment_partial_return' ELSE 'payment_chargeback' END,NEW.actor,
      (SELECT json_group_array(json_object(
        'id',CASE WHEN leg=0 THEN NEW.id ELSE lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))) END,
        'book',book,'currency','SIM:VLR','debit',debit,'credit',credit,'amount',amount))
       FROM (SELECT * FROM control_payment_return_legs WHERE id=NEW.id ORDER BY leg)));
    INSERT INTO outbox(id,event_type,payload)
    VALUES(NEW.id,CASE NEW.kind WHEN 'refund' THEN 'payment_partial_return' ELSE 'payment_chargeback' END,
      json_object('payment_id',NEW.payment_id,'amount_minor',CAST(NEW.amount AS TEXT)));
END;
CREATE TRIGGER control_dispute_decision_apply AFTER INSERT ON control_dispute_decisions
WHEN NEW.outcome='upheld' BEGIN
    INSERT INTO control_payment_returns(id,payment_id,kind,source,actor,idempotency_key,dispute_id,amount,fee,reserve_draw,reason)
    SELECT NEW.id,p.id,'chargeback','dispute',NEW.actor,NEW.id,d.id,d.amount,n.fee,
           min(p.reserve_available,d.amount-n.fee),NEW.reason
    FROM control_disputes d JOIN control_payment_return_context p ON p.id=d.payment_id
    JOIN (SELECT q.id, (CASE WHEN q.returned+x.amount=q.captured THEN q.captured_fee
             ELSE min(q.captured_fee,((q.returned+x.amount)*q.fee_bps+5000)/10000)
           END)-q.refunded_fee AS fee
          FROM control_disputes x JOIN control_payment_return_context q ON q.id=x.payment_id
          WHERE x.id=NEW.dispute_id) n ON n.id=p.id
    WHERE d.id=NEW.dispute_id;
END;

-- Preserve the existing all-at-once endpoint when no part has been returned.
-- After the first partial return, its HTTP wrapper uses the remaining amount.
CREATE TRIGGER control_payment_legacy_refund_guard BEFORE INSERT ON payment_actions
WHEN NEW.action='refunded' AND EXISTS(SELECT 1 FROM control_payment_returns WHERE payment_id=NEW.payment_id)
BEGIN SELECT RAISE(ABORT,'use remaining refund amount'); END;

-- Consumer may only use the payment's own reserve; other payments' reserves
-- remain locked. At maturity release only the remaining, unconsumed principal.
DROP TRIGGER control_reserve_release_apply;
CREATE TRIGGER control_reserve_release_apply AFTER INSERT ON control_reserve_releases BEGIN
    INSERT INTO settlement_batches(id,event_type,actor,pairs)
    SELECT NEW.id,'merchant_rolling_release',p.merchant_owner,
        json_array(json_object('id',NEW.id,'book','velora','currency','SIM:VLR',
             'debit',r.account_id,'credit',p.merchant_account,'amount',r.amount-COALESCE(t.drawn,0)))
    FROM control_reserves r JOIN payment_context p ON p.id=r.payment_id
    LEFT JOIN control_return_totals t ON t.payment_id=r.payment_id
    WHERE r.payment_id=NEW.payment_id AND r.amount>COALESCE(t.drawn,0);
END;

CREATE VIEW control_refund_overview AS
    SELECT r.id,r.payment_id,p.merchant,r.kind,'SIM:VLR' AS currency,
           CAST(r.amount AS TEXT) AS amount_minor,CAST(r.fee AS TEXT) AS fee_minor,
           CAST(r.reserve_draw AS TEXT) AS reserve_draw_minor,
           r.actor,r.reason,r.created_at,CASE WHEN s.id IS NULL THEN 'mismatch' ELSE 'completed' END AS status
    FROM control_payment_returns r JOIN payment_context p ON p.id=r.payment_id
    LEFT JOIN settlement_batches s ON s.id=r.id
    UNION ALL SELECT e.id,p.id,p.merchant,'refund','SIM:VLR',CAST(v.captured_amount AS TEXT),
           CAST(v.fee_minor AS TEXT),CAST(COALESCE(l.amount,0) AS TEXT),
           e.actor,NULL,e.created_at,CASE WHEN s.id IS NULL THEN 'mismatch' ELSE 'completed' END
    FROM payment_actions e JOIN payment_context p ON p.id=e.payment_id
    JOIN payment_actuals v ON v.id=p.id LEFT JOIN control_reserve_releases x ON x.refund_event_id=e.id
    LEFT JOIN control_reserves l ON l.payment_id=x.payment_id LEFT JOIN settlement_batches s ON s.id=e.id
    WHERE e.action='refunded';
CREATE VIEW control_dispute_overview AS
    SELECT d.id,d.payment_id,p.merchant,p.buyer AS buyer_id,'SIM:VLR' AS currency,
       CAST(d.amount AS TEXT) AS amount_minor,d.opened_by,d.opened_at,d.reason,
       COALESCE(c.outcome,'open') AS status,c.decided_at,c.actor AS decided_by,c.reason AS decision_reason,
       (SELECT count(*) FROM control_dispute_evidence e WHERE e.dispute_id=d.id) AS evidence_count
    FROM control_disputes d JOIN payment_context p ON p.id=d.payment_id
    LEFT JOIN control_dispute_decisions c ON c.dispute_id=d.id;


DROP VIEW control_merchant_legs;
CREATE VIEW control_merchant_legs AS SELECT r.account_id AS id,'merchant_rolling_hold' AS event_type,p.merchant_owner AS actor,
        p.merchant_account AS debit,r.account_id AS credit,r.amount
    FROM control_reserves r JOIN payment_context p ON p.id=r.payment_id
    UNION ALL SELECT x.id,'merchant_rolling_release',p.merchant_owner,r.account_id,p.merchant_account,r.amount-COALESCE(t.drawn,0)
    FROM control_reserve_releases x JOIN control_reserves r ON r.payment_id=x.payment_id
    JOIN payment_context p ON p.id=r.payment_id LEFT JOIN control_return_totals t ON t.payment_id=r.payment_id
    WHERE r.amount>COALESCE(t.drawn,0)
    UNION ALL SELECT x.id,'merchant_payout',x.actor,c.account_id,x.destination_id,x.amount
    FROM control_payouts x JOIN merchants m ON m.id=x.merchant_id JOIN companies c ON c.id=m.company_id;

DROP VIEW control_reconciliation;
CREATE VIEW control_reconciliation AS SELECT 'bank:'||id AS id,'bank_reserve' AS kind,id AS subject_id,currency,
           CAST(reserve_minor AS TEXT) AS expected_minor,CAST(cb_liability_minor AS TEXT) AS observed_minor
    FROM bank_reserve_report WHERE reserve_minor<>cb_liability_minor OR reserve_minor<0
    UNION ALL SELECT 'hold:'||p.id,'payment_hold',p.id,'SIM:VLR',
           CAST(CASE WHEN p.status='authorized' THEN p.amount ELSE 0 END AS TEXT),CAST(b.balance AS TEXT)
    FROM payment_intents p JOIN account_balances b ON b.id=p.hold_account
    WHERE b.balance<>CASE WHEN p.status='authorized' THEN p.amount ELSE 0 END
    UNION ALL SELECT 'rolling:'||r.payment_id,'rolling_reserve',r.payment_id,'SIM:VLR',
           CAST(CASE WHEN x.id IS NULL THEN r.amount-COALESCE(t.drawn,0) ELSE 0 END AS TEXT),CAST(b.balance AS TEXT)
    FROM control_reserves r JOIN account_balances b ON b.id=r.account_id
    LEFT JOIN control_reserve_releases x ON x.payment_id=r.payment_id
    LEFT JOIN control_return_totals t ON t.payment_id=r.payment_id
    WHERE b.balance<>CASE WHEN x.id IS NULL THEN r.amount-COALESCE(t.drawn,0) ELSE 0 END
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
       ) AND s.id IS NULL)
    UNION ALL SELECT 'return:'||r.id,'payment_return',r.payment_id,'SIM:VLR',
           CAST(r.amount AS TEXT),NULL
    FROM control_payment_returns r LEFT JOIN settlement_batches s ON s.id=r.id
    WHERE s.id IS NULL OR EXISTS(
      SELECT 1 FROM control_payment_return_legs l WHERE l.id=r.id AND NOT EXISTS(
        SELECT 1 FROM json_each(s.pairs) j WHERE j.key=l.leg
          AND json_extract(j.value,'$.book')=l.book
          AND json_extract(j.value,'$.debit')=l.debit
          AND json_extract(j.value,'$.credit')=l.credit
          AND json_extract(j.value,'$.amount')=l.amount
      )
    );


CREATE VIEW control_payment_return_display AS
    SELECT p.id,CASE WHEN p.status='refunded' THEN a.captured_amount
                     ELSE COALESCE(t.returned,0) END AS returned_minor,
           p.status='refunded' OR (a.captured_amount IS NOT NULL AND COALESCE(t.returned,0)=a.captured_amount)
             AS fully_refunded
    FROM payment_intents p JOIN payment_actuals a ON a.id=p.id
    LEFT JOIN control_return_totals t ON t.payment_id=p.id;
