-- Cross-issuer SIM:VLR settlements use the same linked reserve accounts as RTGS.
-- Eligible inputs are simulated VelCards only. Existing domestic batches stay unchanged.
ALTER TABLE payment_actions ADD COLUMN issuer_hold_seconds INTEGER CHECK(issuer_hold_seconds BETWEEN 60 AND 3600 AND issuer_hold_seconds%60=0);

CREATE VIEW payment_issuer_routes AS
 SELECT issuer.bank_id,issuer.asset_id AS issuer_asset,issuer.liability_id AS issuer_liability,
   acquirer.asset_id AS acquirer_asset,acquirer.liability_id AS acquirer_liability,il.book AS clearing_book
 FROM bank_reserve_accounts issuer JOIN accounts il ON il.id=issuer.liability_id
 JOIN bank_reserve_accounts acquirer ON acquirer.bank_id='velora'
 JOIN accounts al ON al.id=acquirer.liability_id AND al.book=il.book
 WHERE il.currency='SIM:VLR' AND al.currency='SIM:VLR';

CREATE VIEW payment_eligible_cards AS
 SELECT vc.id,vc.owner_id,a.id AS account_id,a.book
 FROM virtual_cards vc JOIN accounts a ON a.id=vc.account_id AND a.owner_id=vc.owner_id
 JOIN institution_licenses d ON d.institution_id=a.book AND d.kind='deposit' AND d.status='active'
 JOIN users u ON u.id=vc.owner_id
 JOIN payment_issuer_routes r ON r.bank_id=a.book
 WHERE vc.status='active' AND vc.expires_at>unixepoch() AND vc.network='velora'
   AND vc.currency='SIM:VLR' AND a.currency='SIM:VLR' AND a.kind='deposit'
   AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
   AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=vc.owner_id)
   AND NOT EXISTS(SELECT 1 FROM admin_card_locks l WHERE l.card_id=vc.id);

-- Settlements other than the closing action may not spend reserve backing a
-- live interbank hold. Authorization/cancel/capture operate in one statement.
CREATE VIEW payment_external_holds AS
 SELECT p.id,p.amount
 FROM payment_intents p JOIN virtual_cards vc ON vc.id=p.card_id
 JOIN accounts a ON a.id=vc.account_id
 WHERE p.status='authorized' AND a.book<>'velora';
CREATE INDEX payment_active_hold_idx ON payment_intents(status,card_id) WHERE status='authorized';

CREATE TRIGGER payment_external_reserve_floor AFTER INSERT ON settlement_batches
 WHEN EXISTS(SELECT 1 FROM json_each(NEW.pairs) j JOIN bank_reserve_accounts r ON r.bank_id='velora'
  WHERE json_extract(j.value,'$.debit')=r.liability_id OR json_extract(j.value,'$.credit')=r.asset_id)
 BEGIN
 SELECT CASE WHEN (SELECT l.balance FROM bank_reserve_accounts r JOIN account_balances l ON l.id=r.liability_id WHERE r.bank_id='velora') <
   COALESCE((SELECT sum(h.amount) FROM payment_external_holds h WHERE NOT EXISTS(
      SELECT 1 FROM payment_actions e WHERE e.id=NEW.id AND e.payment_id=h.id
        AND ((e.action='captured' AND NEW.event_type='payment_capture') OR (e.action IN ('cancelled','expired') AND NEW.event_type='payment_release'))
   )),0)
 THEN RAISE(ABORT,'reserve reconciliation failed') END;
END;

CREATE TRIGGER payment_external_pair_reserve_floor AFTER INSERT ON ledger_pairs
 WHEN EXISTS(SELECT 1 FROM bank_reserve_accounts r WHERE r.bank_id='velora' AND (NEW.debit=r.liability_id OR NEW.credit=r.asset_id))
 BEGIN
 SELECT CASE WHEN (SELECT l.balance FROM bank_reserve_accounts r JOIN account_balances l ON l.id=r.liability_id WHERE r.bank_id='velora') <
   COALESCE((SELECT sum(h.amount) FROM payment_external_holds h),0)
 THEN RAISE(ABORT,'reserve reconciliation failed') END;
END;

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
 SELECT CASE WHEN NEW.action='authorized' AND NOT EXISTS(
   SELECT 1 FROM payment_intents p JOIN payment_eligible_cards c ON c.id=NEW.card_id
   LEFT JOIN issuer_authorization_settings i ON i.bank_id=c.book
   WHERE p.id=NEW.payment_id AND p.status='pending' AND p.expires_at>unixepoch()
     AND p.amount=NEW.expected_amount AND c.owner_id=NEW.actor
     AND ((p.card_authorization=0 AND NEW.issuer_hold_seconds IS NULL)
       OR (p.card_authorization=1 AND COALESCE(i.enabled,1)=1 AND NEW.issuer_hold_seconds=COALESCE(i.hold_seconds,900)))
 ) THEN RAISE(ABORT,'payment or card unavailable') END;
 SELECT CASE WHEN NEW.action<>'authorized' AND NEW.issuer_hold_seconds IS NOT NULL THEN RAISE(ABORT,'invalid issuer authorization snapshot') END;
 SELECT CASE WHEN NEW.action='authorized' AND (SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind IN ('acquiring','card_issuance') AND status='active')<>2 THEN RAISE(ABORT,'license_unavailable') END;
 SELECT CASE WHEN NEW.action='captured' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='authorized' AND verification_only=0 AND COALESCE(hold_expires_at,expires_at)>unixepoch() AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'capture unavailable') END;
 SELECT CASE WHEN NEW.action='refunded' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status='captured' AND merchant_owner=NEW.actor) THEN RAISE(ABORT,'refund unavailable') END;
 SELECT CASE WHEN NEW.action='cancelled' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND (merchant_owner=NEW.actor OR buyer=NEW.actor)) THEN RAISE(ABORT,'cancel unavailable') END;
 SELECT CASE WHEN NEW.action='expired' AND NOT EXISTS(SELECT 1 FROM payment_context WHERE id=NEW.payment_id AND status IN ('pending','authorized') AND COALESCE(hold_expires_at,expires_at)<=unixepoch()) THEN RAISE(ABORT,'expiry unavailable') END;
END;

DROP TRIGGER payment_update_guard;
CREATE TRIGGER payment_update_guard BEFORE UPDATE ON payment_intents BEGIN
 SELECT CASE WHEN NEW.id<>OLD.id OR NEW.terminal_id<>OLD.terminal_id OR NEW.idem<>OLD.idem OR NEW.amount<>OLD.amount OR NEW.description<>OLD.description OR NEW.created_at<>OLD.created_at OR NEW.expires_at<>OLD.expires_at OR NEW.authorization_hold_seconds IS NOT OLD.authorization_hold_seconds OR NEW.verification_only<>OLD.verification_only OR NEW.card_authorization<>OLD.card_authorization OR NEW.last_event IS OLD.last_event OR NOT EXISTS(SELECT 1 FROM payment_actions e WHERE e.id=NEW.last_event AND e.payment_id=OLD.id AND NEW.status=CASE WHEN e.action='created' THEN 'pending' ELSE e.action END AND NEW.changed_at=e.created_at AND NEW.hold_expires_at IS CASE WHEN e.action='authorized' THEN e.created_at+COALESCE(e.issuer_hold_seconds,OLD.authorization_hold_seconds) ELSE OLD.hold_expires_at END AND NEW.card_id IS COALESCE(e.card_id,OLD.card_id) AND NEW.buyer IS CASE WHEN e.action='authorized' THEN e.actor ELSE OLD.buyer END AND NEW.hold_account IS CASE WHEN e.action='authorized' THEN e.id ELSE OLD.hold_account END) THEN RAISE(ABORT,'immutable payment or missing event') END;
END;

-- Normalized expected legs: every one is checked by ordinal, currency, book,
-- amount and exact debit/credit before accepting a payment settlement batch.
DROP VIEW payment_settlement_plan;
CREATE VIEW payment_settlement_plan AS
 SELECT e.id,p.id AS payment_id,COALESCE(e.actor,p.buyer) AS actor,e.action,p.amount,
   CASE e.action WHEN 'authorized' THEN 'payment_hold' WHEN 'captured' THEN 'payment_capture'
      WHEN 'refunded' THEN 'payment_refund' ELSE 'payment_release' END AS event_type,
   c.book AS issuer,c.id AS buyer_account,
   p.merchant_account,CASE WHEN e.action='authorized' THEN e.id ELSE p.hold_account END AS hold_account,
   CASE WHEN e.action IN ('captured','refunded') THEN a.fee_minor ELSE 0 END AS fee,
   a.captured_amount AS captured,
   CASE e.action WHEN 'captured' THEN p.amount-a.captured_amount WHEN 'refunded' THEN a.captured_amount
       WHEN 'cancelled' THEN p.amount WHEN 'expired' THEN p.amount ELSE 0 END AS release_amount,
   r.issuer_asset,r.issuer_liability,r.acquirer_asset,r.acquirer_liability,r.clearing_book
 FROM payment_actions e JOIN payment_context p ON p.id=e.payment_id
 JOIN payment_actuals a ON a.id=p.id
 JOIN virtual_cards vc ON vc.id=COALESCE(e.card_id,p.card_id)
 JOIN accounts c ON c.id=vc.account_id
 JOIN payment_issuer_routes r ON r.bank_id=c.book
 WHERE (e.action='authorized' AND p.status='pending')
    OR (e.action='captured' AND p.status='authorized')
    OR (e.action='refunded' AND p.status='captured')
    OR (e.action IN ('expired','cancelled') AND p.status='authorized');

CREATE VIEW payment_settlement_legs AS
 WITH legs(id,ord,book,debit,credit,amount) AS (
   SELECT id,0,issuer,buyer_account,CASE WHEN issuer='velora' THEN hold_account ELSE issuer_asset END,amount
     FROM payment_settlement_plan WHERE action='authorized'
   UNION ALL SELECT id,1,clearing_book,issuer_liability,acquirer_liability,amount
     FROM payment_settlement_plan WHERE action='authorized' AND issuer<>'velora'
   UNION ALL SELECT id,2,'velora',acquirer_asset,hold_account,amount
     FROM payment_settlement_plan WHERE action='authorized' AND issuer<>'velora'
   UNION ALL SELECT id,0,'velora',hold_account,merchant_account,captured-fee
     FROM payment_settlement_plan WHERE action='captured'
   UNION ALL SELECT id,1,'velora',hold_account,'00000000-0000-4000-8000-000000000005',fee
     FROM payment_settlement_plan WHERE action='captured' AND fee>0
   UNION ALL SELECT id,2,'velora',CASE WHEN action='refunded' THEN merchant_account ELSE hold_account END,
       CASE WHEN issuer='velora' THEN buyer_account ELSE acquirer_asset END,release_amount
     FROM payment_settlement_plan WHERE release_amount>0
   UNION ALL SELECT id,3,clearing_book,acquirer_liability,issuer_liability,release_amount
     FROM payment_settlement_plan WHERE issuer<>'velora' AND release_amount>0
   UNION ALL SELECT id,4,issuer,issuer_asset,buyer_account,release_amount
     FROM payment_settlement_plan WHERE issuer<>'velora' AND release_amount>0
   UNION ALL SELECT id,5,'velora','00000000-0000-4000-8000-000000000005',merchant_account,fee
     FROM payment_settlement_plan WHERE action='refunded' AND fee>0
 )
 SELECT id,row_number() OVER (PARTITION BY id ORDER BY ord)-1 AS leg,book,debit,credit,amount FROM legs;

DROP TRIGGER network_payment_batch_guard;
CREATE TRIGGER network_payment_batch_guard BEFORE INSERT ON settlement_batches
 WHEN NEW.event_type IN ('payment_hold','payment_capture','payment_release','payment_refund')
 BEGIN
 SELECT CASE WHEN NOT EXISTS (
   SELECT 1 FROM payment_settlement_plan p WHERE p.id=NEW.id AND p.event_type=NEW.event_type AND p.actor=NEW.actor
    AND json_array_length(NEW.pairs)=(SELECT count(*) FROM payment_settlement_legs l WHERE l.id=p.id)
    AND NOT EXISTS (
      SELECT 1 FROM payment_settlement_legs l WHERE l.id=p.id AND NOT EXISTS (
        SELECT 1 FROM json_each(NEW.pairs) j WHERE j.key=l.leg
          AND (l.leg<>0 OR json_extract(j.value,'$.id')=p.id)
          AND json_extract(j.value,'$.book')=l.book AND json_extract(j.value,'$.currency')='SIM:VLR'
          AND json_extract(j.value,'$.debit')=l.debit AND json_extract(j.value,'$.credit')=l.credit
          AND json_extract(j.value,'$.amount')=l.amount
      )
    )
 ) THEN RAISE(ABORT,'invalid payment settlement') END;
END;

DROP TRIGGER payment_action_apply;
CREATE TRIGGER payment_action_apply AFTER INSERT ON payment_actions BEGIN
 INSERT INTO accounts(id,book,currency,kind) SELECT NEW.id,'velora','SIM:VLR','fund' WHERE NEW.action='authorized';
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

DROP VIEW journal;
CREATE VIEW journal AS SELECT id,book,currency,event_type,correlation,actor,created_at FROM ledger_pairs UNION ALL SELECT json_extract(p.value,'$.id'),json_extract(p.value,'$.book'),json_extract(p.value,'$.currency'),CASE WHEN s.event_type='company_formation' THEN CASE WHEN p.key=0 THEN 'company_fee' ELSE 'company_capital' END WHEN s.event_type='payment_capture' AND p.key>0 AND json_extract(p.value,'$.credit')<>'00000000-0000-4000-8000-000000000005' THEN 'payment_release' WHEN s.event_type='payment_capture' AND p.key=1 THEN 'payment_fee' WHEN s.event_type='payment_refund' AND json_extract(p.value,'$.debit')='00000000-0000-4000-8000-000000000005' THEN 'payment_fee_reversal' WHEN s.event_type='fx_trade' AND p.key=2 THEN 'fx_release' ELSE s.event_type END,COALESCE(e.payment_id,cb.purchase,pa.policy,l.operation,dl.distribution,fr.order_id,bl.application,s.id),CASE WHEN e.action='expired' OR ja.action IN ('expire','auto_pay') OR pa.status='expired' THEN NULL ELSE s.actor END,s.created_at FROM settlement_batches s,json_each(s.pairs) p LEFT JOIN payment_actions e ON e.id=s.id LEFT JOIN economy_legs l ON l.id=s.id LEFT JOIN cashback_claims cb ON cb.id=l.operation LEFT JOIN protection_actions pa ON pa.id=l.operation LEFT JOIN job_actions ja ON ja.id=l.operation LEFT JOIN share_distribution_lines dl ON dl.journal_id=s.id LEFT JOIN fx_releases fr ON fr.id=s.id LEFT JOIN bank_journal_links bl ON bl.id=s.id UNION ALL SELECT id,'velora','SIM:VLR',CASE role WHEN 'progression' THEN 'progression_funding' WHEN 'insurance' THEN 'insurance_funding' ELSE 'savings_funding' END,id,NULL,created_at FROM economy_funding UNION ALL SELECT id,book,currency,event_type,correlation,NULL,created_at FROM fx_seed_legs;
