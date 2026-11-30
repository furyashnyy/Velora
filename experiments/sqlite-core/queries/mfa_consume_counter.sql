UPDATE mfa_factors SET last_counter=?1 WHERE user_id=?2 AND id=?3 AND ?1>last_counter AND ?1 BETWEEN unixepoch()/30-1 AND unixepoch()/30+1
