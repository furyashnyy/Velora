-- Merchant-paid fees; buyer holds and refunds remain at the full invoice amount.
-- This tariff table is keyed by simulation currency. Only VLR checkout is enabled.
CREATE TABLE payment_tariffs (
 currency TEXT PRIMARY KEY NOT NULL REFERENCES currencies(code),
 qr_free_minor INTEGER NOT NULL,
 qr_one_minor INTEGER NOT NULL,
 qr_two_minor INTEGER NOT NULL,
 card_bps INTEGER NOT NULL CHECK(card_bps BETWEEN 200 AND 400),
 version INTEGER NOT NULL DEFAULT 1 CHECK(version BETWEEN 1 AND 1000000000),
 CHECK(qr_free_minor>=0 AND qr_free_minor<qr_one_minor AND qr_one_minor<qr_two_minor AND qr_two_minor<=1000000000000)
) STRICT;
INSERT INTO payment_tariffs(currency,qr_free_minor,qr_one_minor,qr_two_minor,card_bps) VALUES
 ('SIM:VLR',10000000,100000000,1000000000,200),
 ('SIM:NVA',5000000,50000000,500000000,200),
 ('SIM:ELN',2000000,20000000,200000000,200);
-- NVA/ELN are editable starting templates using the initial FX midpoints (2/5 VLR).
CREATE TRIGGER payment_tariff_no_delete BEFORE DELETE ON payment_tariffs BEGIN SELECT RAISE(ABORT,'tariff cannot be deleted'); END;
CREATE TABLE payment_tariff_audit (
 id TEXT PRIMARY KEY NOT NULL,
 owner_telegram_id INTEGER NOT NULL CHECK(owner_telegram_id>0),
 currency TEXT NOT NULL REFERENCES currencies(code),
 before_json TEXT CHECK(before_json IS NULL OR json_valid(before_json)),
 after_json TEXT NOT NULL CHECK(json_valid(after_json)),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TRIGGER payment_tariff_audit_no_update BEFORE UPDATE ON payment_tariff_audit BEGIN SELECT RAISE(ABORT,'immutable tariff audit'); END;
CREATE TRIGGER payment_tariff_audit_no_delete BEFORE DELETE ON payment_tariff_audit BEGIN SELECT RAISE(ABORT,'immutable tariff audit'); END;
ALTER TABLE payment_actions ADD COLUMN payment_method TEXT CHECK(payment_method IN ('card','fast_pay'));
ALTER TABLE payment_actions ADD COLUMN fee_bps INTEGER CHECK(fee_bps BETWEEN 0 AND 500);
ALTER TABLE payment_actions ADD COLUMN fee_minor INTEGER NOT NULL DEFAULT 0 CHECK(fee_minor>=0);
-- Old authorizations have NULL method/rate and zero fee; old rows are not rewritten.
CREATE VIEW payment_tariff_rates AS
 SELECT p.id,t.card_bps,
 CASE WHEN p.amount<=t.qr_free_minor THEN 0 WHEN p.amount<=t.qr_one_minor THEN 100 WHEN p.amount<=t.qr_two_minor THEN 200 ELSE 500 END AS fast_bps
 FROM payment_intents p JOIN payment_tariffs t ON t.currency='SIM:VLR';
CREATE TRIGGER payment_authorization_tariff_guard BEFORE INSERT ON payment_actions BEGIN
 SELECT CASE WHEN NEW.action='authorized' AND NOT EXISTS (
   SELECT 1 FROM payment_tariff_rates r JOIN payment_intents p ON p.id=r.id
   WHERE r.id=NEW.payment_id AND NEW.payment_method IS NOT NULL
    AND NEW.fee_bps=CASE NEW.payment_method WHEN 'card' THEN r.card_bps ELSE r.fast_bps END
    AND NEW.fee_minor=(p.amount*NEW.fee_bps+5000)/10000
   ) THEN RAISE(ABORT,'tariff_changed') END;
 SELECT CASE WHEN NEW.action<>'authorized' AND (NEW.payment_method IS NOT NULL OR NEW.fee_bps IS NOT NULL OR NEW.fee_minor<>0)
   THEN RAISE(ABORT,'unexpected fee on payment action') END;
END;

-- Priced captures take the fee from the hold. Refunds credit the original fee
-- back to the seller in the same batch used to return the full buyer amount.
CREATE VIEW payment_settlement_plan AS
 SELECT e.id,p.id AS payment_id,COALESCE(e.actor,p.buyer) AS actor,
   CASE e.action WHEN 'authorized' THEN 'payment_hold' WHEN 'captured' THEN 'payment_capture'
      WHEN 'refunded' THEN 'payment_refund' ELSE 'payment_release' END AS event_type,
   CASE e.action WHEN 'authorized' THEN (SELECT account_id FROM virtual_cards WHERE id=e.card_id)
      WHEN 'refunded' THEN p.merchant_account ELSE p.hold_account END AS debit,
   CASE e.action WHEN 'authorized' THEN e.id WHEN 'captured' THEN p.merchant_account ELSE p.buyer_account END AS credit,
   p.amount-CASE WHEN e.action='captured' THEN COALESCE(f.fee_minor,0) ELSE 0 END AS amount,
   CASE WHEN e.action IN ('captured','refunded') THEN COALESCE(f.fee_minor,0) ELSE 0 END AS fee,
   CASE e.action WHEN 'captured' THEN p.hold_account ELSE '00000000-0000-4000-8000-000000000005' END AS fee_debit,
   CASE e.action WHEN 'captured' THEN '00000000-0000-4000-8000-000000000005' ELSE p.merchant_account END AS fee_credit
 FROM payment_actions e JOIN payment_context p ON p.id=e.payment_id
 LEFT JOIN payment_actions f ON f.payment_id=p.id AND f.action='authorized'
 WHERE (e.action='authorized' AND p.status='pending')
    OR (e.action='captured' AND p.status='authorized')
    OR (e.action='refunded' AND p.status='captured')
    OR (e.action IN ('expired','cancelled') AND p.status='authorized');

DROP TRIGGER network_payment_batch_guard;
CREATE TRIGGER network_payment_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund') BEGIN
 SELECT CASE WHEN NOT EXISTS (
    SELECT 1 FROM payment_settlement_plan p
    WHERE p.id=NEW.id AND p.event_type=NEW.event_type AND p.actor=NEW.actor
      AND json_array_length(NEW.pairs)=CASE WHEN p.fee>0 THEN 2 ELSE 1 END
      AND json_extract(NEW.pairs,'$[0].id')=p.id
      AND json_extract(NEW.pairs,'$[0].book')='velora' AND json_extract(NEW.pairs,'$[0].currency')='SIM:VLR'
      AND json_extract(NEW.pairs,'$[0].debit')=p.debit AND json_extract(NEW.pairs,'$[0].credit')=p.credit
      AND json_extract(NEW.pairs,'$[0].amount')=p.amount
      AND (p.fee=0 OR (
        json_extract(NEW.pairs,'$[1].book')='velora' AND json_extract(NEW.pairs,'$[1].currency')='SIM:VLR'
        AND json_extract(NEW.pairs,'$[1].debit')=p.fee_debit AND json_extract(NEW.pairs,'$[1].credit')=p.fee_credit
        AND json_extract(NEW.pairs,'$[1].amount')=p.fee
      ))
 ) THEN RAISE(ABORT,'invalid payment settlement') END;
END;

DROP TRIGGER payment_action_apply;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,event_type,actor,
   CASE WHEN fee=0 THEN json_array(json(main_pair)) ELSE
   json_insert(json_array(json(main_pair)), '$[#]',
      json_object('id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),
             'book','velora','currency','SIM:VLR','debit',fee_debit,'credit',fee_credit,'amount',fee)) END
 FROM (SELECT *,json_object('id',id,'book','velora','currency','SIM:VLR','debit',debit,'credit',credit,'amount',amount) AS main_pair
       FROM payment_settlement_plan WHERE id=NEW.id);
 UPDATE payment_intents SET status=CASE WHEN NEW.action='created' THEN 'pending' ELSE NEW.action END,card_id=COALESCE(NEW.card_id,card_id),buyer=CASE WHEN NEW.action='authorized' THEN NEW.actor ELSE buyer END,hold_account=CASE WHEN NEW.action='authorized' THEN NEW.id ELSE hold_account END,changed_at=NEW.created_at,last_event=NEW.id WHERE id=NEW.payment_id;
 INSERT INTO outbox(id,event_type,payload) VALUES(NEW.id,'payment_'||NEW.action,json_object('payment_id',NEW.payment_id));
END;

DROP VIEW journal;
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),CASE WHEN s.event_type='company_formation' THEN CASE WHEN p.key=0 THEN 'company_fee' ELSE 'company_capital' END WHEN s.event_type='payment_capture' AND p.key=1 THEN 'payment_fee' WHEN s.event_type='payment_refund' AND p.key=1 THEN 'payment_fee_reversal' WHEN s.event_type='fx_trade' AND p.key=2 THEN 'fx_release' ELSE s.event_type END,COALESCE(e.payment_id,cb.purchase,pa.policy,l.operation,dl.distribution,fr.order_id,bl.application,s.id),CASE WHEN e.action='expired' OR ja.action IN ('expire','auto_pay') OR pa.status='expired' THEN NULL ELSE s.actor END,s.created_at FROM settlement_batches s,json_each(s.pairs) p LEFT JOIN payment_actions e ON e.id=s.id LEFT JOIN economy_legs l ON l.id=s.id LEFT JOIN cashback_claims cb ON cb.id=l.operation LEFT JOIN protection_actions pa ON pa.id=l.operation LEFT JOIN job_actions ja ON ja.id=l.operation LEFT JOIN share_distribution_lines dl ON dl.journal_id=s.id LEFT JOIN fx_releases fr ON fr.id=s.id LEFT JOIN bank_journal_links bl ON bl.id=s.id UNION ALL SELECT id,'velora','SIM:VLR',CASE role WHEN 'progression' THEN 'progression_funding' WHEN 'insurance' THEN 'insurance_funding' ELSE 'savings_funding' END,id,NULL,created_at FROM economy_funding UNION ALL SELECT id,book,currency,event_type,correlation,NULL,created_at FROM fx_seed_legs;
