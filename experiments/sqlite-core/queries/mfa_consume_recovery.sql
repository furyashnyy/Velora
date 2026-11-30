DELETE FROM mfa_recovery WHERE factor_id=?1 AND digest=?2 AND EXISTS(SELECT 1 FROM mfa_factors WHERE id=?1 AND user_id=?3)
