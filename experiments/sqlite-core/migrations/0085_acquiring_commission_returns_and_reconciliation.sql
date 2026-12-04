-- Explicitly recoup funded commission before the existing customer refund
-- or chargeback leg. Transaction order must not rely on precedence between
-- SQLite triggers of the same kind.

DROP TRIGGER payment_action_apply;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
    INSERT INTO control_reserve_releases(payment_id,id,cause,refund_event_id)
    SELECT r.payment_id,'release:'||r.payment_id,'payment_return',e.id
    FROM payment_actions e JOIN control_reserves r ON r.payment_id=e.payment_id
    LEFT JOIN control_reserve_releases x ON x.payment_id=r.payment_id
    WHERE e.id=NEW.id AND NEW.action='refunded' AND e.action='refunded' AND x.payment_id IS NULL;
    INSERT INTO control_commission_returns(return_id,payment_id,actor,fee,cumulative_fee,issuer_return,operations_return)
    SELECT return_id,payment_id,actor,fee,cumulative_fee,issuer_return,operations_return
    FROM control_commission_return_plan WHERE NEW.action='refunded' AND return_id=NEW.id;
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

DROP TRIGGER control_payment_return_apply;
CREATE TRIGGER control_payment_return_apply AFTER INSERT ON control_payment_returns BEGIN
    INSERT INTO control_commission_returns(return_id,payment_id,actor,fee,cumulative_fee,issuer_return,operations_return)
    SELECT return_id,payment_id,actor,fee,cumulative_fee,issuer_return,operations_return
    FROM control_commission_return_plan WHERE return_id=NEW.id;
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

CREATE TRIGGER control_commission_reversal_guard BEFORE INSERT ON settlement_batches
WHEN NEW.event_type IN ('payment_refund','payment_partial_return','payment_chargeback')
AND (EXISTS(SELECT 1 FROM payment_actions a JOIN control_commission_snapshots s ON s.payment_id=a.payment_id WHERE a.id=NEW.id AND a.action='refunded')
  OR EXISTS(SELECT 1 FROM control_payment_returns a JOIN control_commission_snapshots s ON s.payment_id=a.payment_id WHERE a.id=NEW.id))
AND NOT EXISTS(SELECT 1 FROM control_commission_returns r WHERE r.return_id=NEW.id)
BEGIN SELECT RAISE(ABORT,'commission recoupment record missing'); END;

CREATE VIEW control_commission_allocation_overview AS
    WITH amounts AS (
      SELECT p.*,v.captured_amount AS amount_minor,s.merchant_id,s.policy_version,c.name AS merchant,i.name AS issuer,
          COALESCE(a.amount,0) AS issuer_minor,COALESCE(o.amount,0) AS operations_minor,
          COALESCE((SELECT max(r.cumulative_fee) FROM control_commission_returns r WHERE r.payment_id=p.payment_id),0) AS returned_fee,
          COALESCE((SELECT sum(r.issuer_return) FROM control_commission_returns r WHERE r.payment_id=p.payment_id),0) AS issuer_returned,
          COALESCE((SELECT sum(r.operations_return) FROM control_commission_returns r WHERE r.payment_id=p.payment_id),0) AS operations_returned
      FROM control_commission_capture_amounts p JOIN control_commission_snapshots s ON s.payment_id=p.payment_id
      JOIN payment_actuals v ON v.id=p.payment_id
      JOIN merchants m ON m.id=s.merchant_id JOIN companies c ON c.id=m.company_id JOIN institutions i ON i.id=p.issuer_bank
      LEFT JOIN control_commission_lots a ON a.payment_id=p.payment_id AND a.beneficiary='issuer'
      LEFT JOIN control_commission_lots o ON o.payment_id=p.payment_id AND o.beneficiary='operations'
    )
    SELECT payment_id AS id,merchant_id,merchant,issuer_bank,issuer,policy_version,issuer_bps,operations_bps,
       'SIM:VLR' AS currency,CAST(amount_minor AS TEXT) AS captured_amount_minor,
       CAST(fee_minor AS TEXT) AS captured_fee_minor,CAST(issuer_minor AS TEXT) AS issuer_fee_minor,
       CAST(operations_minor AS TEXT) AS operations_fee_minor,
       CAST(fee_minor-issuer_minor-operations_minor AS TEXT) AS platform_fee_minor,
       CAST(returned_fee AS TEXT) AS returned_fee_minor,
       CAST(issuer_minor-issuer_returned AS TEXT) AS issuer_reserved_minor,
       CAST(operations_minor-operations_returned AS TEXT) AS operations_reserved_minor,
       CAST(fee_minor-issuer_minor-operations_minor-(returned_fee-issuer_returned-operations_returned) AS TEXT) AS platform_net_minor,
       CASE WHEN fee_minor=0 THEN 'no_fee' WHEN returned_fee=fee_minor THEN 'returned'
         WHEN returned_fee>0 THEN 'partially_returned' ELSE 'allocated' END AS status
    FROM amounts;

CREATE VIEW control_commission_reconciliation AS
    SELECT 'commission-lot:'||p.fund_id AS id,'commission_lot' AS kind,p.payment_id AS subject_id,'SIM:VLR' AS currency,
       CAST(p.amount AS TEXT) AS expected_minor,CAST(COALESCE(l.amount,0) AS TEXT) AS observed_minor
    FROM control_commission_capture_plan p LEFT JOIN control_commission_lots l ON l.fund_id=p.fund_id
    WHERE l.amount IS NOT p.amount
    UNION ALL SELECT 'commission-fund:'||l.fund_id,'commission_allocation',l.payment_id,'SIM:VLR',
       CAST(l.amount AS TEXT),CAST(COALESCE(json_extract(b.pairs,'$[0].amount'),0) AS TEXT)
    FROM control_commission_lots l LEFT JOIN settlement_batches b ON b.id=l.fund_id AND b.event_type='acquiring_fee_allocation'
    WHERE l.amount IS NOT json_extract(b.pairs,'$[0].amount')
       OR l.fund_id IS NOT json_extract(b.pairs,'$[0].credit')
       OR '00000000-0000-4000-8000-000000000005' IS NOT json_extract(b.pairs,'$[0].debit')
    UNION ALL SELECT 'commission-balance:'||x.fund_id,'commission_reserve',x.payment_id,'SIM:VLR',
       CAST(x.expected AS TEXT),CAST(x.balance AS TEXT)
    FROM (
       SELECT l.*,b.balance,l.amount-COALESCE((SELECT sum(CASE l.beneficiary WHEN 'issuer' THEN r.issuer_return ELSE r.operations_return END)
             FROM control_commission_returns r WHERE r.payment_id=l.payment_id),0) AS expected
       FROM control_commission_lots l JOIN account_balances b ON b.id=l.fund_id
    ) x WHERE x.expected<>x.balance
    UNION ALL SELECT 'commission-reversal:'||r.return_id,'commission_recoupment',r.payment_id,'SIM:VLR',
       CAST(r.issuer_return+r.operations_return AS TEXT),
       CAST(COALESCE((SELECT sum(json_extract(j.value,'$.amount')) FROM json_each(b.pairs) j),0) AS TEXT)
    FROM control_commission_returns r LEFT JOIN settlement_batches b
       ON b.id='commission-recoup:'||r.return_id AND b.event_type='acquiring_fee_recoup'
    WHERE r.issuer_return+r.operations_return>0 AND (b.id IS NULL OR EXISTS(
      SELECT 1 FROM control_commission_recoup_legs l WHERE l.return_id=r.return_id AND NOT EXISTS(
        SELECT 1 FROM json_each(b.pairs) j WHERE j.key=l.leg
          AND json_extract(j.value,'$.debit')=l.fund_id
          AND json_extract(j.value,'$.credit')='00000000-0000-4000-8000-000000000005'
          AND json_extract(j.value,'$.amount')=l.amount
      )
    ))
    UNION ALL SELECT 'commission-missing-return:'||e.id,'commission_recoupment',e.payment_id,'SIM:VLR',NULL,NULL
    FROM (
       SELECT id,payment_id FROM payment_actions WHERE action='refunded'
       UNION ALL SELECT id,payment_id FROM control_payment_returns
    ) e JOIN control_commission_snapshots a ON a.payment_id=e.payment_id
    JOIN settlement_batches b ON b.id=e.id LEFT JOIN control_commission_returns r ON r.return_id=e.id
    WHERE r.return_id IS NULL;
