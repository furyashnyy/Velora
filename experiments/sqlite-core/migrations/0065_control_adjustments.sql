-- Manual virtual operations use existing balanced settlement batches. A dedicated
-- correction fund has no alternate public spending path and is not the fee treasury.
INSERT INTO settlement_types VALUES ('control_adjustment');

CREATE TABLE control_adjustment_funds (
 book TEXT NOT NULL REFERENCES institutions(id),
 currency TEXT NOT NULL REFERENCES currencies(code),
 account_id TEXT NOT NULL UNIQUE,
 PRIMARY KEY(book,currency),
 FOREIGN KEY (account_id,book,currency) REFERENCES accounts(id,book,currency)
) STRICT;

CREATE TABLE control_adjustment_proposals (
 id TEXT PRIMARY KEY NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('fund','credit','debit','transfer','reserve','release')),
 proposer TEXT NOT NULL REFERENCES users(id),
 source_id TEXT REFERENCES accounts(id),
 target_id TEXT REFERENCES accounts(id),
 release_of TEXT REFERENCES control_adjustment_proposals(id),
 amount_minor INTEGER NOT NULL CHECK(amount_minor BETWEEN 1 AND 1000000000000),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 300),
 created_at INTEGER NOT NULL DEFAULT (unixepoch()),
 CHECK(
  (kind IN ('credit','debit','transfer') AND source_id IS NOT NULL AND target_id IS NOT NULL AND source_id<>target_id AND release_of IS NULL)
  OR (kind IN ('fund','reserve') AND source_id IS NOT NULL AND target_id IS NULL AND release_of IS NULL)
  OR (kind='release' AND source_id IS NULL AND target_id IS NULL AND release_of IS NOT NULL AND release_of<>id)
 )
) STRICT;
CREATE INDEX control_adjustment_recent ON control_adjustment_proposals(created_at DESC,id);
CREATE INDEX control_adjustment_reserve_sources ON control_adjustment_proposals(source_id,id) WHERE kind='reserve';
CREATE INDEX control_adjustment_proposals_reservation ON control_adjustment_proposals(release_of) WHERE release_of IS NOT NULL;

CREATE TABLE control_adjustment_outcomes (
 id TEXT PRIMARY KEY NOT NULL,
 proposal_id TEXT NOT NULL UNIQUE REFERENCES control_adjustment_proposals(id),
 approver TEXT NOT NULL REFERENCES users(id),
 decision TEXT NOT NULL CHECK(decision IN ('approve','reject')),
 reason TEXT NOT NULL CHECK(length(trim(reason)) BETWEEN 1 AND 300),
 created_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE control_adjustment_releases (
 reserve_proposal TEXT PRIMARY KEY NOT NULL REFERENCES control_adjustment_proposals(id),
 release_proposal TEXT NOT NULL UNIQUE REFERENCES control_adjustment_proposals(id)
) STRICT;

CREATE TRIGGER control_adj_proposal_no_edit BEFORE UPDATE ON control_adjustment_proposals BEGIN SELECT RAISE(ABORT,'immutable adjustment proposal'); END;
CREATE TRIGGER control_adj_proposal_no_delete BEFORE DELETE ON control_adjustment_proposals BEGIN SELECT RAISE(ABORT,'immutable adjustment proposal'); END;
CREATE TRIGGER control_adj_outcome_no_edit BEFORE UPDATE ON control_adjustment_outcomes BEGIN SELECT RAISE(ABORT,'immutable adjustment outcome'); END;
CREATE TRIGGER control_adj_outcome_no_delete BEFORE DELETE ON control_adjustment_outcomes BEGIN SELECT RAISE(ABORT,'immutable adjustment outcome'); END;
CREATE TRIGGER control_adj_release_no_edit BEFORE UPDATE ON control_adjustment_releases BEGIN SELECT RAISE(ABORT,'immutable adjustment release'); END;
CREATE TRIGGER control_adj_release_no_delete BEFORE DELETE ON control_adjustment_releases BEGIN SELECT RAISE(ABORT,'immutable adjustment release'); END;
CREATE TRIGGER control_adj_fund_no_edit BEFORE UPDATE ON control_adjustment_funds BEGIN SELECT RAISE(ABORT,'immutable adjustment fund'); END;
CREATE TRIGGER control_adj_fund_no_delete BEFORE DELETE ON control_adjustment_funds BEGIN SELECT RAISE(ABORT,'immutable adjustment fund'); END;

CREATE TRIGGER control_adj_proposal_guard BEFORE INSERT ON control_adjustment_proposals BEGIN
 SELECT CASE WHEN NOT (
  (NEW.kind='fund' AND EXISTS (SELECT 1 FROM accounts d JOIN institution_licenses l ON l.institution_id=d.book AND l.kind='deposit' AND l.status='active'
   WHERE d.id=NEW.source_id AND d.owner_id=NEW.proposer AND d.kind='deposit'))
  OR (NEW.kind IN ('credit','debit') AND EXISTS (
   SELECT 1 FROM accounts d JOIN control_adjustment_funds f ON f.book=d.book AND f.currency=d.currency
   JOIN institution_licenses l ON l.institution_id=d.book AND l.kind='deposit' AND l.status='active'
   WHERE d.kind='deposit'
    AND ((NEW.kind='credit' AND d.id=NEW.target_id AND f.account_id=NEW.source_id)
       OR (NEW.kind='debit' AND d.id=NEW.source_id AND f.account_id=NEW.target_id))
  ))
  OR (NEW.kind='transfer' AND EXISTS (SELECT 1 FROM accounts a JOIN accounts b ON a.book=b.book AND a.currency=b.currency
   JOIN institution_licenses l ON l.institution_id=a.book AND l.kind='deposit' AND l.status='active'
   WHERE a.id=NEW.source_id AND b.id=NEW.target_id AND a.kind='deposit' AND b.kind='deposit'))
  OR (NEW.kind='reserve' AND EXISTS (SELECT 1 FROM accounts a WHERE a.id=NEW.source_id AND a.kind='deposit'))
  OR (NEW.kind='release' AND EXISTS (
   SELECT 1 FROM control_adjustment_proposals p
   JOIN control_adjustment_outcomes o ON o.proposal_id=p.id AND o.decision='approve'
   LEFT JOIN control_adjustment_releases r ON r.reserve_proposal=p.id
   WHERE p.id=NEW.release_of AND p.kind='reserve' AND p.amount_minor=NEW.amount_minor AND r.reserve_proposal IS NULL
  ))
 ) THEN RAISE(ABORT,'adjustment_invalid') END;
END;

CREATE TRIGGER control_adj_outcome_guard BEFORE INSERT ON control_adjustment_outcomes BEGIN
 SELECT CASE WHEN NOT EXISTS (
   SELECT 1 FROM control_adjustment_proposals p JOIN users u ON u.id=NEW.approver
   WHERE p.id=NEW.proposal_id AND p.proposer<>NEW.approver AND u.deleted_at IS NULL AND u.deletion_requested_at IS NULL
   AND (NEW.decision='reject' OR (
     (p.kind<>'release' OR NOT EXISTS (SELECT 1 FROM control_adjustment_releases WHERE reserve_proposal=p.release_of))
     AND (p.kind IN ('reserve','release') OR EXISTS (
       SELECT 1 FROM accounts a JOIN institution_licenses l ON l.institution_id=a.book AND l.kind='deposit' AND l.status='active' WHERE a.id=p.source_id
     ))
   ))
 ) THEN RAISE(ABORT,'adjustment_invalid_decision') END;
END;

CREATE TRIGGER control_adj_fund_guard BEFORE INSERT ON control_adjustment_funds BEGIN
 SELECT CASE WHEN NOT EXISTS (
   SELECT 1 FROM control_adjustment_proposals p
   JOIN control_adjustment_outcomes o ON o.proposal_id=p.id AND o.decision='approve'
   JOIN accounts a ON a.id=p.source_id AND a.book=NEW.book AND a.currency=NEW.currency
   JOIN accounts f ON f.id=NEW.account_id AND f.kind='fund'
   WHERE p.id=NEW.account_id AND p.kind='fund'
 ) THEN RAISE(ABORT,'adjustment_invalid') END;
END;

CREATE TRIGGER control_adj_release_guard BEFORE INSERT ON control_adjustment_releases BEGIN
 SELECT CASE WHEN NOT EXISTS (
   SELECT 1 FROM control_adjustment_proposals p JOIN control_adjustment_outcomes o ON o.proposal_id=p.id AND o.decision='approve'
   WHERE p.id=NEW.release_proposal AND p.kind='release' AND p.release_of=NEW.reserve_proposal
 ) THEN RAISE(ABORT,'adjustment_invalid') END;
END;

CREATE VIEW control_adjustment_settlement_plan AS
 SELECT o.id,p.id AS proposal_id,o.approver AS actor,a.book,a.currency,p.amount_minor,
 CASE WHEN p.kind='release' THEN p.release_of ELSE p.source_id END AS debit,
 CASE p.kind WHEN 'release' THEN frozen.source_id WHEN 'reserve' THEN p.id WHEN 'fund' THEN f.account_id ELSE p.target_id END AS credit
 FROM control_adjustment_proposals p
 JOIN control_adjustment_outcomes o ON o.proposal_id=p.id AND o.decision='approve'
 LEFT JOIN control_adjustment_proposals frozen ON frozen.id=p.release_of
 JOIN accounts a ON a.id=coalesce(p.source_id,frozen.source_id)
 LEFT JOIN control_adjustment_funds f ON f.book=a.book AND f.currency=a.currency;

CREATE TRIGGER control_adj_settlement_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type='control_adjustment' BEGIN
 SELECT CASE WHEN NOT EXISTS (
  SELECT 1 FROM control_adjustment_settlement_plan s WHERE s.id=NEW.id AND s.actor=NEW.actor AND
    json_array_length(NEW.pairs)=1 AND json_extract(NEW.pairs,'$[0].id')=s.id AND
    json_extract(NEW.pairs,'$[0].book')=s.book AND json_extract(NEW.pairs,'$[0].currency')=s.currency AND
    json_extract(NEW.pairs,'$[0].debit')=s.debit AND json_extract(NEW.pairs,'$[0].credit')=s.credit AND
    json_extract(NEW.pairs,'$[0].amount')=s.amount_minor
 ) THEN RAISE(ABORT,'adjustment_invalid_settlement') END;
END;

CREATE TRIGGER control_adj_outcome_apply AFTER INSERT ON control_adjustment_outcomes WHEN NEW.decision='approve' BEGIN
 -- Create a dedicated funds account on the first voluntary funding, or an isolated account for each approved reserve.
 INSERT INTO accounts(id,book,currency,kind)
 SELECT p.id,a.book,a.currency,'fund' FROM control_adjustment_proposals p JOIN accounts a ON a.id=p.source_id
 WHERE p.id=NEW.proposal_id AND (p.kind='reserve' OR (
  p.kind='fund' AND NOT EXISTS (SELECT 1 FROM control_adjustment_funds f WHERE f.book=a.book AND f.currency=a.currency)
 ));
 INSERT INTO control_adjustment_funds(book,currency,account_id)
 SELECT a.book,a.currency,p.id FROM control_adjustment_proposals p JOIN accounts a ON a.id=p.source_id
 WHERE p.id=NEW.proposal_id AND p.kind='fund' AND NOT EXISTS (
  SELECT 1 FROM control_adjustment_funds f WHERE f.book=a.book AND f.currency=a.currency
 );
 INSERT INTO control_adjustment_releases(reserve_proposal,release_proposal)
 SELECT p.release_of,p.id FROM control_adjustment_proposals p WHERE p.id=NEW.proposal_id AND p.kind='release';
 INSERT INTO settlement_batches(id,event_type,actor,pairs)
 SELECT id,'control_adjustment',actor,json_array(json_object(
   'id',id,'book',book,'currency',currency,'debit',debit,'credit',credit,'amount',amount_minor
 )) FROM control_adjustment_settlement_plan WHERE id=NEW.id;
 SELECT CASE WHEN NOT EXISTS (SELECT 1 FROM settlement_batches WHERE id=NEW.id AND event_type='control_adjustment')
  THEN RAISE(ABORT,'adjustment_invalid_settlement') END;
END;

CREATE VIEW control_adjustments_resource AS
 SELECT p.id,p.kind,CASE WHEN o.decision='approve' THEN 'approved' WHEN o.decision='reject' THEN 'rejected' ELSE 'pending' END AS status,
 p.proposer,o.approver,p.source_id,p.target_id,p.release_of,p.created_at,p.reason,o.reason AS outcome_reason,o.created_at AS decided_at,
 coalesce(a.book,b.book) AS book,coalesce(a.currency,b.currency) AS currency,CAST(p.amount_minor AS TEXT) AS amount_minor,
 CASE WHEN p.kind='reserve' AND o.decision='approve' THEN r.release_proposal IS NULL ELSE NULL END AS reserved,
 CASE WHEN o.decision='approve' THEN o.id ELSE NULL END AS settlement_id
 FROM control_adjustment_proposals p LEFT JOIN control_adjustment_outcomes o ON o.proposal_id=p.id
 LEFT JOIN accounts a ON a.id=p.source_id LEFT JOIN control_adjustment_proposals frozen ON frozen.id=p.release_of
 LEFT JOIN accounts b ON b.id=frozen.source_id LEFT JOIN control_adjustment_releases r ON r.reserve_proposal=p.id;

-- No other operation may post to these accounts. Reserve and correction accounts
-- are not merchant wallets and cannot be consumed by settlement or fee logic.
CREATE VIEW control_adjustment_isolated_accounts AS
 SELECT account_id AS id FROM control_adjustment_funds
 UNION ALL SELECT p.id FROM control_adjustment_proposals p
 JOIN control_adjustment_outcomes o ON o.proposal_id=p.id AND o.decision='approve' WHERE p.kind='reserve';

CREATE TRIGGER control_adj_other_batch_guard BEFORE INSERT ON settlement_batches WHEN NEW.event_type<>'control_adjustment' BEGIN
 SELECT CASE WHEN EXISTS (
  SELECT 1 FROM json_each(NEW.pairs) l JOIN control_adjustment_isolated_accounts a
  ON a.id=json_extract(l.value,'$.debit') OR a.id=json_extract(l.value,'$.credit')
 ) THEN RAISE(ABORT,'adjustment_isolated_fund') END;
END;

CREATE TRIGGER control_adj_other_pair_guard BEFORE INSERT ON ledger_pairs BEGIN
 SELECT CASE WHEN EXISTS (
  SELECT 1 FROM control_adjustment_isolated_accounts WHERE id=NEW.debit OR id=NEW.credit
 ) THEN RAISE(ABORT,'adjustment_isolated_fund') END;
END;

CREATE VIEW control_adjustment_active_reserves AS
 SELECT p.id,p.source_id,p.amount_minor FROM control_adjustment_proposals p
 JOIN control_adjustment_outcomes o ON o.proposal_id=p.id AND o.decision='approve'
 LEFT JOIN control_adjustment_releases r ON r.reserve_proposal=p.id
 WHERE p.kind='reserve' AND r.reserve_proposal IS NULL;
