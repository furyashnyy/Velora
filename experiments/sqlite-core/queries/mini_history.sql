SELECT json_object('items',json(COALESCE(json_group_array(json_object('_cursor_epoch',created_at,'journal_id',journal_id,'account_id',account_id,'bank',bank,'kind',event_type,'currency',currency,'amount_minor',CAST(amount AS TEXT),'created_at',strftime('%Y-%m-%dT%H:%M:%SZ',created_at,'unixepoch'))),'[]'))) FROM (SELECT * FROM owned_postings WHERE user_id=?1
 AND (?2 IS NULL OR (created_at,journal_id,account_id)<(?2,?3,?4))
 ORDER BY created_at DESC,journal_id DESC,account_id DESC LIMIT ?5)
