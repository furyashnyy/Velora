SELECT json_object(
 'card',json_object('id',c.id,'identifier','SIMCARD-VELORA-'||c.id,'design',c.design,'network',c.network,'currency',c.currency,'status',c.status,'version',c.version,'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',c.created_at,'unixepoch'),'expires_at',strftime('%Y-%m-%dT%H:%M:%SZ',c.expires_at,'unixepoch'),'account_id',c.account_id),
 'events',json(COALESCE((SELECT json_group_array(json_object('action',action,'version',version,'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch'))) FROM (SELECT * FROM card_events WHERE card_id=c.id ORDER BY version DESC)),'[]')),
 'history',json(COALESCE((SELECT json_group_array(json_object('id',journal_id,'type',event_type,'currency',currency,'amount_minor',CAST(amount AS TEXT),'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch'))) FROM (SELECT * FROM owned_postings WHERE user_id=?2 AND account_id=c.account_id ORDER BY created_at DESC,journal_id DESC LIMIT 25)),'[]'))
)
FROM virtual_cards c WHERE c.id=?1 AND c.owner_id=?2
