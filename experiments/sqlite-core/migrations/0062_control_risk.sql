-- Defaults are inactive. New controls do not change operations until configured.
CREATE TABLE control_financial_limits (
 id TEXT PRIMARY KEY NOT NULL,
 scope TEXT NOT NULL CHECK(scope IN ('global','user','bank','card','merchant','terminal','network')),
 subject TEXT NOT NULL,
 operation TEXT NOT NULL CHECK(operation IN ('authorization','transfer')),
 currency TEXT NOT NULL REFERENCES currencies(code),
 max_minor INTEGER NOT NULL CHECK(max_minor BETWEEN 1 AND 1000000000000),
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),
 UNIQUE(scope,subject,operation,currency),
 CHECK((scope='global')=(subject='*')),
 CHECK(operation='authorization' OR scope IN ('global','user','bank'))
) STRICT;

CREATE TABLE control_fraud_rules (
 id TEXT PRIMARY KEY NOT NULL CHECK(id IN ('large-authorization','authorization-velocity')),
 threshold INTEGER NOT NULL CHECK(threshold>=1 AND
   ((id='large-authorization' AND threshold<=1000000000000) OR
    (id='authorization-velocity' AND threshold<=1000))),
 enabled INTEGER NOT NULL CHECK(enabled IN (0,1))
) STRICT;
INSERT INTO control_fraud_rules VALUES ('large-authorization',1000000,0),('authorization-velocity',10,0);

CREATE TABLE control_fraud_alerts (
 id TEXT PRIMARY KEY NOT NULL REFERENCES payment_actions(id),
 payment_id TEXT NOT NULL REFERENCES payment_intents(id),
 rule TEXT NOT NULL REFERENCES control_fraud_rules(id),
 score INTEGER NOT NULL CHECK(score BETWEEN 1 AND 100),
 amount_minor INTEGER NOT NULL CHECK(amount_minor>0),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE INDEX control_fraud_recent ON control_fraud_alerts(created_at DESC,id);
CREATE TRIGGER control_fraud_alert_no_edit BEFORE UPDATE ON control_fraud_alerts BEGIN SELECT RAISE(ABORT,'immutable risk alert'); END;
CREATE TRIGGER control_fraud_alert_no_delete BEFORE DELETE ON control_fraud_alerts BEGIN SELECT RAISE(ABORT,'immutable risk alert'); END;
CREATE TABLE control_fraud_resolutions (
 alert_id TEXT PRIMARY KEY NOT NULL REFERENCES control_fraud_alerts(id),
 outcome TEXT NOT NULL CHECK(outcome IN ('cleared','confirmed')),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;
CREATE TRIGGER control_fraud_resolution_no_edit BEFORE UPDATE ON control_fraud_resolutions BEGIN SELECT RAISE(ABORT,'immutable risk resolution'); END;
CREATE TRIGGER control_fraud_resolution_no_delete BEFORE DELETE ON control_fraud_resolutions BEGIN SELECT RAISE(ABORT,'immutable risk resolution'); END;

CREATE INDEX control_authorization_velocity ON payment_actions(actor,created_at DESC) WHERE action='authorized';

CREATE TRIGGER control_authorization_limit BEFORE INSERT ON payment_actions WHEN NEW.action='authorized' BEGIN
 SELECT CASE WHEN EXISTS(
  SELECT 1 FROM payment_intents p
  JOIN payment_terminals t ON t.id=p.terminal_id
  JOIN virtual_cards c ON c.id=NEW.card_id
  JOIN accounts a ON a.id=c.account_id
  JOIN control_financial_limits l ON l.operation='authorization' AND l.currency=a.currency AND l.enabled=1
  WHERE p.id=NEW.payment_id AND p.amount>l.max_minor AND (
     l.scope='global' OR (l.scope='user' AND l.subject=NEW.actor) OR (l.scope='bank' AND l.subject=a.book) OR
     (l.scope='card' AND l.subject=c.id) OR (l.scope='merchant' AND l.subject=t.merchant_id) OR
     (l.scope='terminal' AND l.subject=t.id) OR (l.scope='network' AND l.subject=NEW.payment_method)))
  THEN RAISE(ABORT,'product_limit') END;
 SELECT CASE WHEN EXISTS(
  SELECT 1 FROM control_fraud_rules r WHERE r.id='authorization-velocity' AND r.enabled=1 AND
    (SELECT count(*) FROM (SELECT 1 FROM payment_actions p
       WHERE p.actor=NEW.actor AND p.action='authorized' AND p.created_at>unixepoch()-600 LIMIT 1000))>=r.threshold)
  THEN RAISE(ABORT,'product_limit') END;
END;

CREATE TRIGGER control_large_authorization_alert AFTER INSERT ON payment_actions WHEN NEW.action='authorized' BEGIN
 INSERT INTO control_fraud_alerts(id,payment_id,rule,score,amount_minor)
 SELECT NEW.id,p.id,r.id,min(100,50+(p.amount-r.threshold)*25/r.threshold),p.amount FROM control_fraud_rules r JOIN payment_intents p ON p.id=NEW.payment_id
 WHERE r.id='large-authorization' AND r.enabled=1 AND p.amount>=r.threshold;
END;

-- Ordinary in-bank and RTGS transfers both have the payer debit as leg 0.
-- Keep company payments, payouts, returns and currency burn outside this policy.
CREATE TRIGGER control_batch_transfer_limit BEFORE INSERT ON settlement_batches WHEN NEW.event_type IN ('transfer','rtgs') BEGIN
 SELECT CASE WHEN EXISTS(
  SELECT 1 FROM accounts a JOIN control_financial_limits l
   ON l.operation='transfer' AND l.currency=a.currency AND l.enabled=1
  WHERE a.id=json_extract(NEW.pairs,'$[0].debit') AND json_extract(NEW.pairs,'$[0].amount')>l.max_minor AND (
   l.scope='global' OR (l.scope='user' AND l.subject=NEW.actor) OR (l.scope='bank' AND l.subject=a.book)))
  THEN RAISE(ABORT,'product_limit') END;
END;

CREATE TRIGGER control_pair_transfer_limit BEFORE INSERT ON ledger_pairs WHEN NEW.event_type='transfer' BEGIN
 SELECT CASE WHEN EXISTS(
  SELECT 1 FROM control_financial_limits l
  WHERE l.operation='transfer' AND l.currency=NEW.currency AND l.enabled=1 AND NEW.amount>l.max_minor AND (
   l.scope='global' OR (l.scope='user' AND l.subject=NEW.actor) OR (l.scope='bank' AND l.subject=NEW.book)))
  THEN RAISE(ABORT,'product_limit') END;
END;

CREATE VIEW control_treasury_positions AS
 SELECT r.bank AS bank,r.currency AS currency,r.name AS bank_name,r.cb AS central_bank,
  r.reserve_minor AS reserve_minor,r.liability_minor AS reserve_liability_minor,
  r.demand_minor AS deposit_minor,r.indicative_requirement_minor AS indicative_requirement_minor,
  r.meets_indicative_requirement AS meets_indicative_requirement,r.reconciled AS reconciled,
  CAST((SELECT e.balance FROM bank_reserve_accounts b JOIN account_balances e ON e.id=b.equity_id
      WHERE b.bank_id=r.bank AND e.currency=r.currency) AS TEXT) AS equity_minor
 FROM cb_bank_monitor r;

CREATE VIEW control_risk_limits_resource AS
 SELECT id,scope,subject,operation,currency,CAST(max_minor AS TEXT) AS max_minor,enabled
 FROM control_financial_limits;
CREATE VIEW control_risk_tariffs_resource AS
 SELECT currency AS id,currency,CAST(qr_free_minor AS TEXT) AS qr_free_minor,
 CAST(qr_one_minor AS TEXT) AS qr_one_minor,CAST(qr_two_minor AS TEXT) AS qr_two_minor,
 card_bps,version,currency='SIM:VLR' AS used_by_checkout FROM payment_tariffs;
CREATE VIEW control_risk_treasury_resource AS
 SELECT bank||':'||currency AS id,bank,currency,bank_name,central_bank,reserve_minor,
 reserve_liability_minor,deposit_minor,indicative_requirement_minor,meets_indicative_requirement,
 reconciled,equity_minor FROM control_treasury_positions;
CREATE VIEW control_risk_fraud_resource AS
 SELECT id,'rule' AS kind,
  CASE id WHEN 'large-authorization' THEN 'Крупная авторизация' ELSE 'Частые авторизации' END AS rule,
  CASE enabled WHEN 1 THEN 'enabled' ELSE 'disabled' END AS status,
  threshold,NULL AS payment_id,NULL AS score,NULL AS amount_minor,NULL AS created_at
 FROM control_fraud_rules
 UNION ALL
 SELECT a.id,'alert','Крупная авторизация',COALESCE(d.outcome,'open'),NULL,a.payment_id,
 a.score,CAST(a.amount_minor AS TEXT),a.created_at FROM control_fraud_alerts a
 LEFT JOIN control_fraud_resolutions d ON d.alert_id=a.id;
