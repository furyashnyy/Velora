-- Existing explicit disables, revocations and password-reset security events remain respected.
INSERT INTO mini_consents(user_id)
SELECT l.user_id FROM telegram_links l JOIN users u ON u.id=l.user_id
WHERE u.deleted_at IS NULL
 AND NOT EXISTS(SELECT 1 FROM mini_consents c WHERE c.user_id=l.user_id)
 AND NOT EXISTS(SELECT 1 FROM mini_access_events e WHERE e.user_id=l.user_id AND e.kind IN ('disabled','revoked','password_reset','unlinked') AND e.created_at>=l.linked_at);
