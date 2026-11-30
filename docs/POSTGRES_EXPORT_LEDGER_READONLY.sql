-- Run via psql -X -qAt -v ON_ERROR_STOP=1 against a FROZEN legacy backup, never a public endpoint.
-- Redirect stdout to a private JSON file (umask 077). This export contains user identities but NO passwords or tokens.
-- Reconciliation only; not a complete migration of the product data.
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT json_build_object('format',1,
 'users',COALESCE((SELECT json_agg(json_build_object('id',id::text,'username',username) ORDER BY id) FROM users),'[]'::json),
 'accounts',COALESCE((SELECT json_agg(json_build_object('id',id::text,'book',book,'currency',currency,'owner_id',owner_id::text,'kind',kind,'balance',balance::text) ORDER BY id) FROM account_balances),'[]'::json),
 'journals',COALESCE((SELECT json_agg(json_build_object('id',id::text,'book',book,'currency',currency,'event_type',event_type,'correlation',correlation::text,'actor',actor::text) ORDER BY id) FROM journal),'[]'::json),
 'postings',COALESCE((SELECT json_agg(json_build_object('journal_id',journal_id::text,'account_id',account_id::text,'book',book,'currency',currency,'amount',amount::text) ORDER BY journal_id,account_id) FROM postings),'[]'::json));
COMMIT;
