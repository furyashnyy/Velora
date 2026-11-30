INSERT INTO inbox_read(recipient,event_id) SELECT ?1,e.event_id FROM inbox_events e WHERE e.recipient=?1 AND e.created_at>=unixepoch()-2592000 AND (?2 IS NULL OR e.event_id=?2) ON CONFLICT DO NOTHING
