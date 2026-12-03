-- Only opt-in simulator authorizations may have one final amount below the hold.
ALTER TABLE payment_intents ADD COLUMN card_authorization INTEGER NOT NULL DEFAULT 0
 CHECK(card_authorization=0 OR (card_authorization=1 AND verification_only=0 AND authorization_hold_seconds IS NULL));
ALTER TABLE payment_actions ADD COLUMN capture_amount INTEGER CHECK(capture_amount BETWEEN 1 AND 1000000000000);

-- Historical captures have NULL capture_amount and settle the original invoice amount.
CREATE VIEW payment_actuals AS
 SELECT p.id, a.payment_method, CASE WHEN c.id IS NOT NULL THEN COALESCE(c.capture_amount,p.amount) END AS captured_amount,
 CASE WHEN c.id IS NULL OR c.capture_amount IS NULL THEN COALESCE(a.fee_minor,0)
      ELSE (c.capture_amount*COALESCE(a.fee_bps,0)+5000)/10000 END AS fee_minor
 FROM payment_intents p
 LEFT JOIN payment_actions a ON a.payment_id=p.id AND a.action='authorized'
 LEFT JOIN payment_actions c ON c.payment_id=p.id AND c.action='captured';

DROP TRIGGER payment_action_guard;
CREATE TRIGGER payment_action_guard BEFORE INSERT ON payment_actions BEGIN
 SELECT CASE WHEN NEW.action='authorized' AND NEW.created_at<>unixepoch() THEN RAISE(ABORT,'invalid authorization time') END;
 SELECT CASE WHEN (NEW.action<>'captured' AND NEW.capture_amount IS NOT NULL)
   OR (NEW.action='captured' AND NOT EXISTS (
     SELECT 1 FROM payment_intents p WHERE p.id=NEW.payment_id AND
       ((p.card_authorization=1 AND NEW.capture_amount BETWEEN 1 AND p.amount)
         OR (p.card_authorization=0 AND (NEW.capture_amount IS NULL OR NEW.capture_amount=p.amount)))
   )) THEN RAISE(ABORT,'invalid capture amount') END;
 SELECT CASE WHEN NEW.action='created' AND NOT EXISTS(SELECT 1 FROM payment_context p WHERE p.id=NEW.payment_id AND p.status='pending' AND p.last_event IS NULL AND p.merchant_owner=NEW.actor AND NEW.id=p.id) THEN RAISE(ABORT,'invalid creation event') END;
 SELECT CASE WHEN NEW.action='authorized' AND NOT EXISTS(SELECT 1 FROM payment_context p JOIN virtual_cards vc ON vc.id=NEW.card_id JOIN accounts a ON a.id=vc.account_id WHERE p.id=NEW.payment_id AND p.status='pending' AND p.expires_at>unixepoch() AND p.amount=NEW.expected_amount AND vc.owner_id=NEW.actor AND vc.status='active' AND vc.expires_at>unixepoch() AND a.owner_id=NEW.actor AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR') THEN RAISE(ABORT,'payment or card unavailable') END;
 SELECT CASE WHEN NEW.action='authorized' AND (SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind IN ('acquiring','card_issuance') AND status='active')<>2 THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN NEW.action='captured' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='authorized' AND verification_only=0 AND COALESCE(hold_expires_at,expires_at)>unixepoch() AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'capture unavailable') END;
 SELECT CASE WHEN NEW.action='refunded' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='captured' AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'refund unavailable') END;
 SELECT CASE WHEN NEW.action='cancelled' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND (merchant_owner=NEW.actor OR buyer=NEW.actor)) THEN RAISE(ABORT,'cancel unavailable') END;
 SELECT CASE WHEN NEW.action='expired' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND COALESCE(hold_expires_at,expires_at)<=unixepoch()) THEN RAISE(ABORT,'expiry unavailable') END;
END;

DROP TRIGGER payment_update_guard;
CREATE TRIGGER payment_update_guard BEFORE UPDATE ON payment_intents BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.terminal_id<>OLD.terminal_id OR NEW.idem<>OLD.idem OR NEW.amount<>OLD.amount OR NEW.description<>OLD.description OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at OR NEW.authorization_hold_seconds IS NOT OLD.authorization_hold_seconds OR NEW.verification_only<>OLD.verification_only OR NEW.card_authorization<>OLD.card_authorization OR NEW.last_event IS OLD.last_event OR NOT EXISTS(SELECT 1 FROM payment_actions e WHERE e.id=NEW.last_event AND e.payment_id=OLD.id AND NEW.status=CASE WHEN e.action='created' THEN 'pending' ELSE e.action END AND NEW.changed_at=e.created_at AND NEW.hold_expires_at IS CASE WHEN e.action='authorized' THEN CASE WHEN OLD.card_authorization=1 THEN e.created_at+900 ELSE e.created_at+OLD.authorization_hold_seconds END ELSE OLD.hold_expires_at END AND NEW.card_id IS COALESCE(e.card_id,OLD.card_id) AND NEW.buyer IS CASE WHEN e.action='authorized' THEN e.actor ELSE OLD.buyer END AND NEW.hold_account IS CASE WHEN e.action='authorized' THEN e.id ELSE OLD.hold_account END) THEN RAISE(ABORT,'immutable payment or missing event') END;
END;

DROP VIEW payment_settlement_plan;
CREATE VIEW payment_settlement_plan AS
 SELECT e.id,p.id AS payment_id,COALESCE(e.actor,p.buyer) AS actor,
   CASE e.action WHEN 'authorized' THEN 'payment_hold' WHEN 'captured' THEN 'payment_capture'
      WHEN 'refunded' THEN 'payment_refund' ELSE 'payment_release' END AS event_type,
   CASE e.action WHEN 'authorized' THEN (SELECT account_id FROM virtual_cards WHERE id=e.card_id)
      WHEN 'refunded' THEN p.merchant_account ELSE p.hold_account END AS debit,
   CASE e.action WHEN 'authorized' THEN e.id WHEN 'captured' THEN p.merchant_account ELSE p.buyer_account END AS credit,
   CASE e.action WHEN 'captured' THEN a.captured_amount-a.fee_minor
      WHEN 'refunded' THEN a.captured_amount ELSE p.amount END AS amount,
   CASE WHEN e.action='captured' THEN p.amount-a.captured_amount ELSE 0 END AS released,
   p.hold_account AS release_debit,p.buyer_account AS release_credit,
   CASE WHEN e.action IN ('captured','refunded') THEN a.fee_minor ELSE 0 END AS fee,
   CASE e.action WHEN 'captured' THEN p.hold_account ELSE '00000000-0000-4000-8000-000000000005' END AS fee_debit,
   CASE e.action WHEN 'captured' THEN '00000000-0000-4000-8000-000000000005' ELSE p.merchant_account END AS fee_credit
 FROM payment_actions e JOIN payment_context p ON p.id=e.payment_id
 JOIN payment_actuals a ON a.id=p.id
 WHERE (e.action='authorized' AND p.status='pending')
    OR (e.action='captured' AND p.status='authorized')
    OR (e.action='refunded' AND p.status='captured')
    OR (e.action IN ('expired','cancelled') AND p.status='authorized');

DROP TRIGGER network_payment_batch_guard;
CREATE TRIGGER network_payment_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund') BEGIN
 SELECT CASE WHEN NOT EXISTS (
    SELECT 1 FROM payment_settlement_plan p
    WHERE p.id=NEW.id AND p.event_type=NEW.event_type AND p.actor=NEW.actor
      AND json_array_length(NEW.pairs)=1+(p.fee>0)+(p.released>0)
      AND json_extract(NEW.pairs,'$[0].id')=p.id
      AND json_extract(NEW.pairs,'$[0].book')='velora' AND json_extract(NEW.pairs,'$[0].currency')='SIM:VLR'
      AND json_extract(NEW.pairs,'$[0].debit')=p.debit AND json_extract(NEW.pairs,'$[0].credit')=p.credit
      AND json_extract(NEW.pairs,'$[0].amount')=p.amount
      AND (p.fee=0 OR (
        json_extract(NEW.pairs,'$[1].book')='velora' AND json_extract(NEW.pairs,'$[1].currency')='SIM:VLR'
        AND json_extract(NEW.pairs,'$[1].debit')=p.fee_debit AND json_extract(NEW.pairs,'$[1].credit')=p.fee_credit
        AND json_extract(NEW.pairs,'$[1].amount')=p.fee
      ))
      AND (p.released=0 OR (
        json_extract(NEW.pairs,'$['||(1+(p.fee>0))||'].book')='velora'
        AND json_extract(NEW.pairs,'$['||(1+(p.fee>0))||'].currency')='SIM:VLR'
        AND json_extract(NEW.pairs,'$['||(1+(p.fee>0))||'].debit')=p.release_debit
        AND json_extract(NEW.pairs,'$['||(1+(p.fee>0))||'].credit')=p.release_credit
        AND json_extract(NEW.pairs,'$['||(1+(p.fee>0))||'].amount')=p.released
      ))
 ) THEN RAISE(ABORT,'invalid payment settlement') END;
END;

DROP TRIGGER payment_action_apply;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,event_type,actor,
   CASE WHEN released>0 THEN json_insert(base_pairs,'$[#]',
     json_object('id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),
                'book','velora','currency','SIM:VLR','debit',release_debit,'credit',release_credit,'amount',released)) ELSE base_pairs END
 FROM (SELECT *, CASE WHEN fee=0 THEN json_array(json(main_pair)) ELSE
   json_insert(json_array(json(main_pair)), '$[#]',
      json_object('id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),
             'book','velora','currency','SIM:VLR','debit',fee_debit,'credit',fee_credit,'amount',fee)) END AS base_pairs
 FROM (SELECT *,json_object('id',id,'book','velora','currency','SIM:VLR','debit',debit,'credit',credit,'amount',amount) AS main_pair
       FROM payment_settlement_plan WHERE id=NEW.id));
 UPDATE payment_intents SET status=CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END,card_id=COALESCE(NEW.card_id,card_id),buyer=CASE WHEN NEW.action='authorized' THEN NEW.actor ELSE buyer END,hold_account=CASE WHEN NEW.action='authorized' THEN NEW.id ELSE hold_account END,hold_expires_at=CASE WHEN NEW.action='authorized' THEN NEW.created_at+CASE WHEN card_authorization=1 THEN 900 ELSE authorization_hold_seconds END ELSE hold_expires_at END,changed_at=NEW.created_at,last_event=NEW.id WHERE id=NEW.payment_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'payment_'||NEW.action,json_object('payment_id',NEW.payment_id));
END;

DROP VIEW journal;
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),CASE WHEN s.event_type='company_formation' THEN CASE WHEN p.key=0 THEN 'company_fee' ELSE 'company_capital' END WHEN s.event_type='payment_capture' AND p.key>0 AND json_extract(p.value,'$.credit')<>'00000000-0000-4000-8000-000000000005' THEN 'payment_release' WHEN s.event_type='payment_capture' AND p.key=1 THEN 'payment_fee' WHEN s.event_type='payment_refund' AND p.key=1 THEN 'payment_fee_reversal' WHEN s.event_type='fx_trade' AND p.key=2 THEN 'fx_release' ELSE s.event_type END,COALESCE(e.payment_id,cb.purchase,pa.policy,l.operation,dl.distribution,fr.order_id,bl.application,s.id),CASE WHEN e.action='expired' OR ja.action IN ('expire','auto_pay') OR pa.status='expired' THEN NULL ELSE s.actor END,s.created_at FROM settlement_batches s,json_each(s.pairs) p LEFT JOIN payment_actions e ON e.id=s.id LEFT JOIN economy_legs l ON l.id=s.id LEFT JOIN cashback_claims cb ON cb.id=l.operation LEFT JOIN protection_actions pa ON pa.id=l.operation LEFT JOIN job_actions ja ON ja.id=l.operation LEFT JOIN share_distribution_lines dl ON dl.journal_id=s.id LEFT JOIN fx_releases fr ON fr.id=s.id LEFT JOIN bank_journal_links bl ON bl.id=s.id UNION ALL SELECT id,'velora','SIM:VLR',CASE role WHEN 'progression' THEN 'progression_funding' WHEN 'insurance' THEN 'insurance_funding' ELSE 'savings_funding' END,id,NULL,created_at FROM economy_funding UNION ALL SELECT id,book,currency,event_type,correlation,NULL,created_at FROM fx_seed_legs;

DROP TRIGGER pay_webhook_enqueue;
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
