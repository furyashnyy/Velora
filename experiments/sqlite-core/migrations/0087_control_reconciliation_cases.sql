-- Investigation only: no postings, reserve rewrites or direct balance changes.
CREATE TABLE control_reconciliation_cases(
 id TEXT PRIMARY KEY NOT NULL,
 discrepancy_id TEXT NOT NULL,
 kind TEXT NOT NULL,
 subject_id TEXT NOT NULL,
 currency TEXT NOT NULL REFERENCES currencies(code),
 opened_expected_minor TEXT,
 opened_observed_minor TEXT,
 opened_by TEXT NOT NULL REFERENCES users(id),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT(unixepoch())
) STRICT;
CREATE INDEX control_reconciliation_case_discrepancy ON control_reconciliation_cases(discrepancy_id,created_at);
CREATE TABLE control_reconciliation_case_checks(
 seq INTEGER PRIMARY KEY,
 id TEXT NOT NULL UNIQUE,
 case_id TEXT NOT NULL REFERENCES control_reconciliation_cases(id),
 actor TEXT NOT NULL REFERENCES users(id),
 action TEXT NOT NULL CHECK(action IN ('recheck','close')),
 outcome TEXT NOT NULL CHECK(outcome IN ('mismatch','matched','anchor_missing')),
 expected_minor TEXT,
 observed_minor TEXT,
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 CHECK(action='recheck' OR outcome='matched')
) STRICT;
CREATE INDEX control_reconciliation_case_check_history ON control_reconciliation_case_checks(case_id,seq DESC);
CREATE UNIQUE INDEX control_reconciliation_one_close ON control_reconciliation_case_checks(case_id) WHERE action='close';
CREATE TABLE control_reconciliation_case_links(
 case_id TEXT NOT NULL REFERENCES control_reconciliation_cases(id),
 proposal_id TEXT NOT NULL REFERENCES control_adjustment_proposals(id),
 actor TEXT NOT NULL REFERENCES users(id),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 4 AND 300),
 created_at INTEGER NOT NULL DEFAULT(unixepoch()),
 PRIMARY KEY(case_id,proposal_id)
) STRICT;

-- "No mismatch row" alone is insufficient: the original input anchor must
-- still exist. These identities mirror the canonical control_reconciliation view.
CREATE VIEW control_reconciliation_case_anchors AS
 SELECT 'bank:'||id AS discrepancy_id,'bank_reserve' AS kind,id AS subject_id,currency FROM bank_reserve_report
 UNION ALL SELECT 'hold:'||p.id,'payment_hold',p.id,'SIM:VLR' FROM payment_intents p
   JOIN account_balances a ON a.id=p.hold_account
 UNION ALL SELECT 'rolling:'||r.payment_id,'rolling_reserve',r.payment_id,'SIM:VLR' FROM control_reserves r
   JOIN account_balances a ON a.id=r.account_id
 UNION ALL SELECT 'movement:'||l.id,l.event_type,l.id,'SIM:VLR' FROM control_merchant_legs l
 UNION ALL SELECT 'action:'||e.id,'payment_action',e.payment_id,'SIM:VLR' FROM payment_actions e
   WHERE e.action IN ('authorized','captured','refunded') OR
     (e.action IN ('cancelled','expired') AND EXISTS (
       SELECT 1 FROM payment_actions a WHERE a.payment_id=e.payment_id AND a.action='authorized'))
 UNION ALL SELECT 'return:'||r.id,'payment_return',r.payment_id,'SIM:VLR' FROM control_payment_returns r;

CREATE VIEW control_reconciliation_case_current AS
 SELECT c.id,c.discrepancy_id,c.kind,c.subject_id,c.currency,c.opened_by,
   CASE WHEN m.id IS NOT NULL THEN 'mismatch' WHEN a.discrepancy_id IS NOT NULL THEN 'matched' ELSE 'anchor_missing' END AS live_state,
   m.expected_minor,m.observed_minor,
   CASE WHEN closed.seq IS NOT NULL THEN 'resolved' ELSE 'investigating' END AS status,
   closed.actor AS closed_by,closed.created_at AS closed_at,closed.reason AS close_reason,
   last.outcome AS last_outcome,last.action AS last_action,last.created_at AS checked_at
 FROM control_reconciliation_cases c
 LEFT JOIN control_reconciliation m ON m.id=c.discrepancy_id AND m.kind=c.kind
     AND m.subject_id=c.subject_id AND m.currency=c.currency
 LEFT JOIN control_reconciliation_case_anchors a ON a.discrepancy_id=c.discrepancy_id AND a.kind=c.kind
     AND a.subject_id=c.subject_id AND a.currency=c.currency
 LEFT JOIN control_reconciliation_case_checks closed ON closed.case_id=c.id AND closed.action='close'
 LEFT JOIN control_reconciliation_case_checks last ON last.seq=(
   SELECT max(seq) FROM control_reconciliation_case_checks WHERE case_id=c.id);

-- The available financial adjustment/approval workflow may supply evidence or
-- customer compensation on the same book or exact affected account. It cannot
-- stand in for rechecking the integrity of a postings/reserve mismatch.
CREATE VIEW control_reconciliation_case_payment_accounts AS
 SELECT c.id AS case_id,p.buyer_account AS account_id FROM control_reconciliation_cases c
 JOIN payment_context p ON p.id=c.subject_id WHERE c.kind IN ('payment_hold','rolling_reserve','payment_action','payment_return')
 UNION SELECT c.id,p.merchant_account FROM control_reconciliation_cases c JOIN payment_context p ON p.id=c.subject_id
   WHERE c.kind IN ('payment_hold','rolling_reserve','payment_action','payment_return')
 UNION SELECT c.id,l.debit FROM control_reconciliation_cases c JOIN control_merchant_legs l
   ON l.id=c.subject_id AND l.event_type=c.kind WHERE c.discrepancy_id='movement:'||l.id
 UNION SELECT c.id,l.credit FROM control_reconciliation_cases c JOIN control_merchant_legs l
   ON l.id=c.subject_id AND l.event_type=c.kind WHERE c.discrepancy_id='movement:'||l.id;

CREATE TRIGGER control_reconciliation_case_open_guard BEFORE INSERT ON control_reconciliation_cases BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_reconciliation m WHERE m.id=NEW.discrepancy_id
       AND m.kind=NEW.kind AND m.subject_id=NEW.subject_id AND m.currency=NEW.currency
       AND m.expected_minor IS NEW.opened_expected_minor AND m.observed_minor IS NEW.opened_observed_minor)
   THEN RAISE(ABORT,'reconciliation discrepancy not present') END;
 SELECT CASE WHEN EXISTS(SELECT 1 FROM control_reconciliation_cases c WHERE c.discrepancy_id=NEW.discrepancy_id
       AND NOT EXISTS(SELECT 1 FROM control_reconciliation_case_checks x WHERE x.case_id=c.id AND x.action='close'))
   THEN RAISE(ABORT,'reconciliation case already open') END;
END;

CREATE TRIGGER control_reconciliation_case_check_guard BEFORE INSERT ON control_reconciliation_case_checks BEGIN
 SELECT CASE WHEN NOT EXISTS(SELECT 1 FROM control_reconciliation_case_current v WHERE v.id=NEW.case_id
       AND v.status='investigating' AND v.live_state=NEW.outcome AND v.expected_minor IS NEW.expected_minor
       AND v.observed_minor IS NEW.observed_minor)
   THEN RAISE(ABORT,'reconciliation recheck changed') END;
 SELECT CASE WHEN NEW.action='close' AND NOT EXISTS(
   SELECT 1 FROM control_reconciliation_case_current v WHERE v.id=NEW.case_id AND v.opened_by<>NEW.actor
    AND v.last_action='recheck' AND v.last_outcome='matched' AND v.live_state='matched')
   THEN RAISE(ABORT,'reconciliation requires independent reviewer and successful latest recheck') END;
END;

CREATE TRIGGER control_reconciliation_case_link_guard BEFORE INSERT ON control_reconciliation_case_links BEGIN
 SELECT CASE WHEN NOT EXISTS(
   SELECT 1 FROM control_reconciliation_cases c JOIN control_adjustment_proposals p ON p.id=NEW.proposal_id
   JOIN accounts a ON a.id IN (p.source_id,p.target_id) AND a.currency=c.currency
   WHERE c.id=NEW.case_id AND p.kind IN ('credit','debit','transfer')
     AND NOT EXISTS(SELECT 1 FROM control_reconciliation_case_checks x WHERE x.case_id=c.id AND x.action='close')
     AND ((c.kind='bank_reserve' AND a.book=c.subject_id)
       OR EXISTS(SELECT 1 FROM control_reconciliation_case_payment_accounts ca WHERE ca.case_id=c.id AND ca.account_id=a.id)))
   THEN RAISE(ABORT,'reconciliation unrelated adjustment') END;
END;

CREATE TRIGGER control_reconciliation_case_no_update BEFORE UPDATE ON control_reconciliation_cases BEGIN SELECT RAISE(ABORT,'immutable reconciliation'); END;
CREATE TRIGGER control_reconciliation_case_no_delete BEFORE DELETE ON control_reconciliation_cases BEGIN SELECT RAISE(ABORT,'immutable reconciliation'); END;
CREATE TRIGGER control_reconciliation_case_check_no_update BEFORE UPDATE ON control_reconciliation_case_checks BEGIN SELECT RAISE(ABORT,'immutable reconciliation'); END;
CREATE TRIGGER control_reconciliation_case_check_no_delete BEFORE DELETE ON control_reconciliation_case_checks BEGIN SELECT RAISE(ABORT,'immutable reconciliation'); END;
CREATE TRIGGER control_reconciliation_case_link_no_update BEFORE UPDATE ON control_reconciliation_case_links BEGIN SELECT RAISE(ABORT,'immutable reconciliation'); END;
CREATE TRIGGER control_reconciliation_case_link_no_delete BEFORE DELETE ON control_reconciliation_case_links BEGIN SELECT RAISE(ABORT,'immutable reconciliation'); END;
