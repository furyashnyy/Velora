-- A new manual adjustment cannot change a closed/closing customer's deposit.
-- Release remains available to clear obligations already entered before closure.
CREATE TRIGGER control_adj_proposal_active_deposit BEFORE INSERT ON control_adjustment_proposals WHEN NEW.kind<>'release' BEGIN
 SELECT CASE WHEN EXISTS (
  SELECT 1 FROM accounts a JOIN users u ON u.id=a.owner_id
   WHERE a.id IN (NEW.source_id,NEW.target_id) AND (u.deleted_at IS NOT NULL OR u.deletion_requested_at IS NOT NULL)
 ) THEN RAISE(ABORT,'adjustment_account_closing') END;
END;

CREATE TRIGGER control_adj_approval_active_deposit BEFORE INSERT ON control_adjustment_outcomes WHEN NEW.decision='approve' BEGIN
 SELECT CASE WHEN EXISTS (
  SELECT 1 FROM control_adjustment_proposals p JOIN accounts a ON a.id=p.source_id OR a.id=p.target_id
  JOIN users u ON u.id=a.owner_id WHERE p.id=NEW.proposal_id AND p.kind<>'release'
   AND (u.deleted_at IS NOT NULL OR u.deletion_requested_at IS NOT NULL)
 ) THEN RAISE(ABORT,'adjustment_account_closing') END;
END;
