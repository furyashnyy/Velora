-- The migration role owns the ledger; runtime cannot change or truncate its rows.
ALTER FUNCTION post_pair(uuid,text,text,text,uuid,uuid,uuid,uuid,bigint) SECURITY DEFINER;
ALTER FUNCTION post_pair(uuid,text,text,text,uuid,uuid,uuid,uuid,bigint) SET search_path = pg_catalog, public, pg_temp;
REVOKE ALL ON FUNCTION post_pair(uuid,text,text,text,uuid,uuid,uuid,uuid,bigint) FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO velora_runtime;
GRANT SELECT ON currencies,institutions,users,sessions,accounts,journal,postings,transfers,grants,settings,outbox,auth_attempts,account_balances TO velora_runtime;
GRANT INSERT ON users,sessions,accounts,transfers,grants,outbox,auth_attempts TO velora_runtime;
GRANT UPDATE ON auth_attempts TO velora_runtime;
GRANT DELETE ON sessions,auth_attempts TO velora_runtime;
GRANT EXECUTE ON FUNCTION post_pair(uuid,text,text,text,uuid,uuid,uuid,uuid,bigint) TO velora_runtime;
-- Seed has already executed; the runtime function is now scoped to grants and same-bank transfers.
CREATE OR REPLACE FUNCTION post_pair(j uuid, b text, c text, e text, corr uuid, u uuid, debit uuid, credit uuid, n bigint) RETURNS void
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public, pg_temp AS $$
BEGIN
 IF n<=0 OR n>1000000000000 OR debit=credit OR u IS NULL OR b<>'velora' OR c<>'SIM:VLR' OR e NOT IN ('grant','transfer') THEN RAISE EXCEPTION 'invalid posting'; END IF;
 PERFORM pg_advisory_xact_lock(61001);
 IF e='grant' THEN
   IF debit<>'00000000-0000-4000-8000-000000000004'::uuid OR n<>(SELECT value FROM settings WHERE key='starter_grant_minor') OR EXISTS(SELECT 1 FROM grants WHERE user_id=u) OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=credit AND owner_id=u AND kind='deposit' AND book=b AND currency=c) THEN RAISE EXCEPTION 'invalid grant'; END IF;
 ELSE
   IF NOT EXISTS(SELECT 1 FROM accounts WHERE id=debit AND owner_id=u AND kind='deposit' AND book=b AND currency=c) OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=credit AND kind='deposit' AND book=b AND currency=c) THEN RAISE EXCEPTION 'invalid transfer'; END IF;
 END IF;
 IF (SELECT balance FROM account_balances WHERE id=debit)<n THEN RAISE EXCEPTION 'insufficient funds'; END IF;
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(j,b,c,e,corr,u);
 INSERT INTO postings VALUES(j,debit,b,c,-n),(j,credit,b,c,n);
END $$;
-- At most one grant entry per user even if a caller fails to insert the grant marker.
CREATE UNIQUE INDEX one_grant_per_actor ON journal(actor) WHERE event_type='grant';
