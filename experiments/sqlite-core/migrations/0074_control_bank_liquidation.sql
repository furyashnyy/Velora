-- An orderly wind-down, not a balance override. Never delete bank, accounts,
-- reserve mappings, cards, payments, old settlement or original application.
INSERT INTO settlement_types VALUES('bank_liquidation');
CREATE TABLE control_bank_liquidation_requests(
 id TEXT PRIMARY KEY NOT NULL,
 bank_id TEXT NOT NULL REFERENCES institutions(id),
 requester TEXT NOT NULL REFERENCES users(id),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 5 AND 500),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX control_bank_liquidation_queue ON control_bank_liquidation_requests(bank_id,created_at);
CREATE TABLE control_bank_liquidation_decisions(
 request_id TEXT PRIMARY KEY NOT NULL REFERENCES control_bank_liquidation_requests(id),
 reviewer TEXT NOT NULL REFERENCES users(id),
 decision TEXT NOT NULL CHECK(decision IN ('approve','reject')),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 5 AND 500),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE TABLE control_liquidated_banks(
 bank_id TEXT PRIMARY KEY NOT NULL REFERENCES institutions(id),
 request_id TEXT NOT NULL UNIQUE REFERENCES control_bank_liquidation_decisions(request_id),
 settlement_id TEXT NOT NULL UNIQUE REFERENCES settlement_batches(id),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK(request_id=settlement_id)
) STRICT;

CREATE VIEW control_bank_liquidation_positions AS
 SELECT i.id AS bank_id,a.founder,a.source,a.capital,a.collateral,a.collateral_account,
   r.asset_id,r.liability_id,r.equity_id,li.book AS cb,old.asset_id AS receiving_asset,old.liability_id AS receiving_liability
 FROM institutions i JOIN bank_applications a ON a.institution_id=i.id AND a.status='active'
 JOIN bank_reserve_accounts r ON r.bank_id=i.id
 JOIN account_balances asset ON asset.id=r.asset_id AND asset.book=i.id AND asset.currency='SIM:VLR' AND asset.balance=-a.capital
 JOIN account_balances li ON li.id=r.liability_id AND li.currency='SIM:VLR' AND li.balance=a.capital
 JOIN account_balances equity ON equity.id=r.equity_id AND equity.book=i.id AND equity.currency='SIM:VLR' AND equity.balance=a.capital
 JOIN bank_reserve_accounts old ON old.bank_id='velora'
 JOIN accounts ol ON ol.id=old.liability_id AND ol.book=li.book AND ol.currency=li.currency
 JOIN accounts oa ON oa.id=old.asset_id AND oa.book='velora' AND oa.currency=li.currency
 JOIN account_balances col ON col.id=a.collateral_account AND col.book='velora'
     AND col.currency='SIM:VLR' AND col.kind='fund' AND col.balance=a.collateral
 JOIN accounts dep ON dep.id=a.source AND dep.book='velora' AND dep.currency='SIM:VLR'
     AND dep.kind='deposit' AND dep.owner_id=a.founder
 JOIN users u ON u.id=a.founder AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
 JOIN institution_licenses d ON d.institution_id=i.id AND d.kind='deposit' AND d.status IN ('active','suspended')
 JOIN institution_licenses v ON v.institution_id='velora' AND v.kind='deposit' AND v.status='active'
 WHERE i.kind='commercial_bank' AND i.id!='velora' AND i.currency='SIM:VLR'
   AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
   AND NOT EXISTS(SELECT 1 FROM control_liquidated_banks b WHERE b.bank_id=i.id)
   AND NOT EXISTS(SELECT 1 FROM account_balances s WHERE s.book=i.id
          AND s.id NOT IN (r.asset_id,r.equity_id) AND s.balance<>0)
   AND NOT EXISTS(SELECT 1 FROM account_balances s WHERE s.id=a.capital_account AND s.balance<>0)
   AND NOT EXISTS(SELECT 1 FROM virtual_cards c JOIN accounts x ON x.id=c.account_id
          WHERE x.book=i.id AND c.status<>'closed' AND c.expires_at>unixepoch())
   AND NOT EXISTS(SELECT 1 FROM payment_intents p JOIN virtual_cards c ON c.id=p.card_id
          JOIN accounts x ON x.id=c.account_id LEFT JOIN control_payment_return_display returned ON returned.id=p.id
          WHERE x.book=i.id AND (p.status='authorized' OR (p.status='captured' AND COALESCE(returned.fully_refunded,0)=0)
            OR EXISTS(SELECT 1 FROM control_disputes s LEFT JOIN control_dispute_decisions sd ON sd.dispute_id=s.id
                WHERE s.payment_id=p.id AND sd.dispute_id IS NULL)))
   AND NOT EXISTS(SELECT 1 FROM fx_orders o JOIN accounts x ON x.id IN (o.source,o.destination,o.hold)
          WHERE x.book=i.id AND o.status='open')
   AND NOT EXISTS(SELECT 1 FROM control_adjustment_active_reserves h JOIN accounts x ON x.id=h.source_id
          WHERE x.book=i.id OR x.id IN (r.liability_id,a.collateral_account))
   AND NOT EXISTS(SELECT 1 FROM control_adjustment_proposals p
          JOIN accounts x ON x.id IN (p.source_id,p.target_id)
          LEFT JOIN control_adjustment_outcomes o ON o.proposal_id=p.id
          WHERE o.id IS NULL AND (x.book=i.id OR x.id IN (r.liability_id,a.collateral_account)))
   -- Merchant settlement/scheduled payout currently use only Velora accounts.
   -- Refuse unknown merchant placements rather than assuming them impossible.
   AND NOT EXISTS(SELECT 1 FROM companies c JOIN merchants m ON m.company_id=c.id
          JOIN accounts x ON x.id=c.account_id WHERE x.book=i.id);

CREATE VIEW control_bank_liquidation_legs AS
 WITH p AS (SELECT p.*,r.id AS request_id FROM control_bank_liquidation_positions p
          JOIN control_bank_liquidation_requests r ON r.bank_id=p.bank_id)
 SELECT request_id,0 AS leg,bank_id AS book,equity_id AS debit,asset_id AS credit,capital AS amount FROM p
 UNION ALL SELECT request_id,1,cb,liability_id,receiving_liability,capital FROM p
 UNION ALL SELECT request_id,2,'velora',receiving_asset,source,capital FROM p
 UNION ALL SELECT request_id,3,'velora',collateral_account,source,collateral FROM p;

CREATE TRIGGER control_bank_wind_down_request BEFORE INSERT ON control_bank_liquidation_requests BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_bank_liquidation_positions p
   JOIN regulator_members g ON g.user_id=NEW.requester WHERE p.bank_id=NEW.bank_id AND p.founder<>NEW.requester)
   THEN RAISE(ABORT,'liquidation unavailable or unauthorized') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM control_bank_liquidation_requests q
   LEFT JOIN control_bank_liquidation_decisions d ON d.request_id=q.id WHERE q.bank_id=NEW.bank_id AND d.request_id IS NULL)
   THEN RAISE(ABORT,'liquidation already pending') END;
END;

CREATE TRIGGER control_bank_wind_down_decision BEFORE INSERT ON control_bank_liquidation_decisions BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_bank_liquidation_requests r
      JOIN bank_applications a ON a.institution_id=r.bank_id
      JOIN regulator_members g ON g.user_id=NEW.reviewer
      WHERE r.id=NEW.request_id AND r.requester<>NEW.reviewer AND a.founder<>NEW.reviewer)
      THEN RAISE(ABORT,'liquidation independent regulator required') END;
 SELECT CASE WHEN NEW.decision='approve' AND NOT EXISTS(
      SELECT 1 FROM control_bank_liquidation_requests r JOIN control_bank_liquidation_positions p ON p.bank_id=r.bank_id
      JOIN regulator_members g ON g.user_id=r.requester WHERE r.id=NEW.request_id)
      THEN RAISE(ABORT,'liquidation unavailable or unauthorized') END;
END;

CREATE TRIGGER control_bank_liquidation_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type='bank_liquidation' BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_bank_liquidation_decisions d
   WHERE d.request_id=NEW.id AND d.decision='approve' AND d.reviewer=NEW.actor AND json_array_length(NEW.pairs)=4
     AND (SELECT count(*) FROM control_bank_liquidation_legs WHERE request_id=NEW.id)=4
     AND NOT EXISTS (SELECT 1 FROM control_bank_liquidation_legs p WHERE p.request_id=NEW.id AND NOT EXISTS(
       SELECT 1 FROM json_each(NEW.pairs) l WHERE l.key=p.leg
        AND json_extract(l.value,'$.book')=p.book AND json_extract(l.value,'$.currency')='SIM:VLR'
        AND json_extract(l.value,'$.debit')=p.debit AND json_extract(l.value,'$.credit')=p.credit
        AND json_extract(l.value,'$.amount')=p.amount)))
   THEN RAISE(ABORT,'invalid liquidation settlement') END;
END;

CREATE TRIGGER control_bank_wind_down_apply AFTER INSERT ON control_bank_liquidation_decisions WHEN NEW.decision='approve' BEGIN
 INSERT INTO settlement_batches(id,event_type,actor,pairs) SELECT NEW.request_id,'bank_liquidation',NEW.reviewer,
   (SELECT json_group_array(json_object(
     'id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),
     'book',book,'currency','SIM:VLR','debit',debit,'credit',credit,'amount',amount))
     FROM (SELECT * FROM control_bank_liquidation_legs WHERE request_id=NEW.request_id ORDER BY leg));
 SELECT CASE WHEN EXISTS(SELECT 1 FROM control_bank_liquidation_requests q
       JOIN bank_reserve_accounts r ON r.bank_id=q.bank_id
       JOIN bank_applications b ON b.institution_id=q.bank_id
       JOIN account_balances a ON a.book=q.bank_id OR a.id IN (r.liability_id,b.collateral_account,b.capital_account)
       WHERE q.id=NEW.request_id AND a.balance<>0)
   THEN RAISE(ABORT,'liquidation nonzero final positions') END;
 UPDATE institution_licenses SET status='revoked' WHERE institution_id=(
    SELECT bank_id FROM control_bank_liquidation_requests WHERE id=NEW.request_id);
 INSERT INTO control_liquidated_banks(bank_id,request_id,settlement_id)
    SELECT bank_id,id,id FROM control_bank_liquidation_requests WHERE id=NEW.request_id;
 INSERT INTO outbox(id,event_type,payload) SELECT id,'bank_liquidated',json_object('bank_id',bank_id)
    FROM control_bank_liquidation_requests WHERE id=NEW.request_id;
END;

CREATE TRIGGER control_bank_liquidated_insert_guard BEFORE INSERT ON control_liquidated_banks BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_bank_liquidation_requests q
   JOIN control_bank_liquidation_decisions d ON d.request_id=q.id AND d.decision='approve'
   JOIN settlement_batches s ON s.id=q.id AND s.event_type='bank_liquidation'
   WHERE q.id=NEW.request_id AND q.bank_id=NEW.bank_id AND s.id=NEW.settlement_id
     AND NOT EXISTS(SELECT 1 FROM institution_licenses l WHERE l.institution_id=q.bank_id AND l.status<>'revoked'))
   THEN RAISE(ABORT,'invalid liquidated institution') END;
END;

CREATE TRIGGER control_bank_liquidation_request_no_update BEFORE UPDATE ON control_bank_liquidation_requests BEGIN SELECT RAISE(ABORT,'immutable liquidation'); END;
CREATE TRIGGER control_bank_liquidation_request_no_delete BEFORE DELETE ON control_bank_liquidation_requests BEGIN SELECT RAISE(ABORT,'immutable liquidation'); END;
CREATE TRIGGER control_bank_liquidation_decision_no_update BEFORE UPDATE ON control_bank_liquidation_decisions BEGIN SELECT RAISE(ABORT,'immutable liquidation'); END;
CREATE TRIGGER control_bank_liquidation_decision_no_delete BEFORE DELETE ON control_bank_liquidation_decisions BEGIN SELECT RAISE(ABORT,'immutable liquidation'); END;
CREATE TRIGGER control_liquidated_bank_no_update BEFORE UPDATE ON control_liquidated_banks BEGIN SELECT RAISE(ABORT,'immutable liquidation'); END;
CREATE TRIGGER control_liquidated_bank_no_delete BEFORE DELETE ON control_liquidated_banks BEGIN SELECT RAISE(ABORT,'immutable liquidation'); END;

-- Guard through all financial writers, including any rail not backed by a
-- high-level deposit-license check. Historical records remain queryable.
CREATE VIEW control_liquidated_bank_accounts AS
 SELECT a.id FROM control_liquidated_banks b JOIN accounts a ON a.book=b.bank_id
 UNION SELECT r.liability_id FROM control_liquidated_banks b JOIN bank_reserve_accounts r ON r.bank_id=b.bank_id
 UNION SELECT a.collateral_account FROM control_liquidated_banks b JOIN bank_applications a ON a.institution_id=b.bank_id
 UNION SELECT a.capital_account FROM control_liquidated_banks b JOIN bank_applications a ON a.institution_id=b.bank_id;

CREATE TRIGGER control_bank_no_new_accounts BEFORE INSERT ON accounts
 WHEN EXISTS(SELECT 1 FROM control_liquidated_banks WHERE bank_id=NEW.book) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_new_cards BEFORE INSERT ON virtual_cards
 WHEN EXISTS(SELECT 1 FROM control_liquidated_bank_accounts WHERE id=NEW.account_id) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_license_create BEFORE INSERT ON institution_licenses
 WHEN EXISTS(SELECT 1 FROM control_liquidated_banks WHERE bank_id=NEW.institution_id) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_license_change BEFORE UPDATE ON institution_licenses
 WHEN EXISTS(SELECT 1 FROM control_liquidated_banks WHERE bank_id IN (OLD.institution_id,NEW.institution_id)) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_license_delete BEFORE DELETE ON institution_licenses
 WHEN EXISTS(SELECT 1 FROM control_liquidated_banks WHERE bank_id=OLD.institution_id) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_institution_change BEFORE UPDATE ON institutions
 WHEN EXISTS(SELECT 1 FROM control_liquidated_banks WHERE bank_id=OLD.id) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_new_management_action BEFORE INSERT ON bank_management_events
 WHEN EXISTS(SELECT 1 FROM control_liquidated_banks WHERE bank_id=NEW.bank) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_new_pairs BEFORE INSERT ON ledger_pairs
 WHEN EXISTS(SELECT 1 FROM control_liquidated_bank_accounts WHERE id IN (NEW.debit,NEW.credit)) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
CREATE TRIGGER control_bank_no_new_batches BEFORE INSERT ON settlement_batches
 WHEN EXISTS(SELECT 1 FROM json_each(NEW.pairs) p JOIN control_liquidated_bank_accounts a
   ON a.id IN (json_extract(p.value,'$.debit'),json_extract(p.value,'$.credit'))) BEGIN SELECT RAISE(ABORT,'bank liquidated'); END;
