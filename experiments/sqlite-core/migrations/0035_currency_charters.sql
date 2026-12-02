-- Each charter registers one synthetic currency and one independent issuer.
CREATE TABLE currency_charters(
    cb TEXT PRIMARY KEY NOT NULL REFERENCES cb_policy(cb),
    currency TEXT NOT NULL UNIQUE REFERENCES currencies(code),
    regulator TEXT NOT NULL REFERENCES users(id),
    idem TEXT NOT NULL,
    request TEXT NOT NULL CHECK(json_valid(request)),
    created_at INTEGER NOT NULL DEFAULT(unixepoch()),
    UNIQUE(regulator,idem)
) STRICT;
CREATE TRIGGER currency_charter_no_update BEFORE UPDATE ON currency_charters BEGIN SELECT RAISE(ABORT,'immutable currency charter'); END;
CREATE TRIGGER currency_charter_no_delete BEFORE DELETE ON currency_charters BEGIN SELECT RAISE(ABORT,'immutable currency charter'); END;

-- Recipient-directed emissions remain subject to the same proposer/reviewer,
-- reserve reconciliation, daily cap, journal and policy-version guards.
ALTER TABLE cb_proposals ADD COLUMN recipient_account TEXT REFERENCES accounts(id);
ALTER TABLE cb_proposals ADD COLUMN recipient_username TEXT;
CREATE TRIGGER cb_recipient_proposal_guard BEFORE INSERT ON cb_proposals WHEN NEW.recipient_account IS NOT NULL OR NEW.recipient_username IS NOT NULL BEGIN
 SELECT CASE WHEN NEW.kind<>'issue' OR NOT EXISTS(
  SELECT 1 FROM currency_charters c JOIN accounts a ON a.id=NEW.recipient_account AND a.currency=c.currency AND a.book='velora' AND a.kind='deposit'
  JOIN users u ON u.id=a.owner_id
  WHERE c.cb=NEW.cb AND u.username=NEW.recipient_username AND u.deleted_at IS NULL AND u.deletion_due_at IS NULL
  AND NOT EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id)
 ) THEN RAISE(ABORT,'cb recipient unavailable') END;
END;
CREATE TRIGGER cb_recipient_decision_guard BEFORE INSERT ON cb_decisions WHEN NEW.decision='approve' BEGIN
 SELECT CASE WHEN EXISTS(
  SELECT 1 FROM cb_proposals q JOIN accounts a ON a.id=q.recipient_account JOIN users u ON u.id=a.owner_id
  WHERE q.id=NEW.proposal AND (u.username<>q.recipient_username OR u.deleted_at IS NOT NULL OR u.deletion_due_at IS NOT NULL OR EXISTS(SELECT 1 FROM admin_suspensions s WHERE s.user_id=u.id))
 ) THEN RAISE(ABORT,'cb recipient unavailable') END;
END;

DROP TRIGGER cb_decision_apply;
CREATE TRIGGER cb_decision_apply AFTER INSERT ON cb_decisions WHEN NEW.decision='approve' BEGIN
 UPDATE cb_policy SET version=version+1,key_bps=q.key_bps,deposit_bps=q.deposit_bps,lending_bps=q.lending_bps,reserve_bps=q.reserve_bps,updated_at=unixepoch() FROM cb_proposals q WHERE q.id=NEW.proposal AND q.kind='policy' AND cb_policy.cb=q.cb;
 INSERT INTO cb_policy_history SELECT p.cb,p.version,p.key_bps,p.deposit_bps,p.lending_bps,p.reserve_bps,p.updated_at,q.id FROM cb_policy p JOIN cb_proposals q ON p.cb=q.cb WHERE q.id=NEW.proposal AND q.kind='policy';
 INSERT INTO settlement_batches(id,event_type,actor,pairs) SELECT q.id,CASE q.kind WHEN 'issue' THEN 'cb_issue' ELSE 'cb_withdraw' END,NEW.reviewer,json_array(json_object('id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),'book',q.cb,'currency',i.currency,'debit',CASE q.kind WHEN 'issue' THEN f.equity ELSE f.liability END,'credit',CASE q.kind WHEN 'issue' THEN f.liability ELSE f.equity END,'amount',q.amount),json_object('id',lower(hex(randomblob(4))||'-'||hex(randomblob(2))||'-4'||substr(hex(randomblob(2)),2)||'-8'||substr(hex(randomblob(2)),2)||'-'||hex(randomblob(6))),'book','velora','currency',i.currency,'debit',CASE q.kind WHEN 'issue' THEN f.asset ELSE f.fund END,'credit',CASE q.kind WHEN 'issue' THEN COALESCE(q.recipient_account,f.fund) ELSE f.asset END,'amount',q.amount)) FROM cb_proposals q JOIN cb_facilities f ON f.cb=q.cb JOIN institutions i ON i.id=q.cb WHERE q.id=NEW.proposal AND q.kind IN ('issue','withdraw');
END;
