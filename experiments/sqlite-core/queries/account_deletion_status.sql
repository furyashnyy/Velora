SELECT json_object(
  'pending',json(CASE WHEN u.deletion_due_at IS NOT NULL THEN 'true' ELSE 'false' END),
  'requested_at',CASE WHEN u.deletion_requested_at IS NOT NULL THEN strftime('%Y-%m-%dT%H:%M:%SZ',u.deletion_requested_at,'unixepoch') END,
  'due_at',CASE WHEN u.deletion_due_at IS NOT NULL THEN strftime('%Y-%m-%dT%H:%M:%SZ',u.deletion_due_at,'unixepoch') END,
  'deleted',json(CASE WHEN u.deleted_at IS NOT NULL THEN 'true' ELSE 'false' END)
)
FROM sessions s JOIN users u ON u.id=s.user_id
WHERE s.token_hash=?1 AND s.expires_at>unixepoch()
