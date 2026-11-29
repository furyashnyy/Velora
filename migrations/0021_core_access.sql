-- v0.16: move legacy registration and transfers into typed atomic procedures.
-- The old migrations remain byte-for-byte unchanged. No balance migration.
CREATE FUNCTION core_register(n text, ph text, t bytea) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid:=gen_random_uuid(); a uuid:=gen_random_uuid(); j uuid:=gen_random_uuid();
 f uuid:='00000000-0000-4000-8000-000000000004'; amount bigint;
BEGIN
 IF n IS NULL OR n !~ '^[a-z0-9_]{3,32}$' OR ph IS NULL OR ph NOT LIKE '$argon2id$%' OR length(ph)>256 OR t IS NULL OR octet_length(t)<>32 THEN
  RETURN jsonb_build_object('error','invalid_credentials_format'); END IF;
 PERFORM pg_advisory_xact_lock(61001);
 IF EXISTS(SELECT 1 FROM users WHERE username=n) THEN RETURN jsonb_build_object('error','username_unavailable'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT value INTO STRICT amount FROM settings WHERE key='starter_grant_minor';
 IF (SELECT balance FROM account_balances WHERE id=f)<amount THEN RETURN jsonb_build_object('error','starter_fund_exhausted'); END IF;
 INSERT INTO users(id,username,password_hash) VALUES(u,n,ph);
 INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(a,'velora','SIM:VLR',u,'deposit');
 PERFORM post_pair(j,'velora','SIM:VLR','grant',j,u,f,a,amount);
 INSERT INTO grants(user_id,journal_id) VALUES(u,j);
 INSERT INTO outbox(id,event_type,payload) VALUES(j,'grant',jsonb_build_object('user_id',u,'journal_id',j));
 INSERT INTO sessions(token_hash,user_id,expires_at) VALUES(t,u,clock_timestamp()+interval '1 hour');
 RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION core_transfer(h bytea,k uuid,src uuid,dst uuid,n bigint) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; prior transfers%ROWTYPE; avail bigint; tid uuid:=gen_random_uuid(); jid uuid:=gen_random_uuid();
BEGIN
 IF h IS NULL OR octet_length(h)<>32 OR k IS NULL OR src IS NULL OR dst IS NULL OR n IS NULL OR n NOT BETWEEN 1 AND 1000000000000 THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 IF src=dst THEN RETURN jsonb_build_object('error','same_account'); END IF;
 -- Same access lock used by password replacement / session revocation. No caller-supplied actor.
 PERFORM pg_advisory_xact_lock(61002);
 PERFORM pg_advisory_xact_lock(61001);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp() FOR SHARE;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 SELECT * INTO prior FROM transfers WHERE actor=u AND idempotency_key=k;
 IF FOUND THEN
  IF (prior.from_id,prior.to_id,prior.amount) IS DISTINCT FROM (src,dst,n) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',prior.id,'status','settled','replayed',true);
 END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT balance INTO avail FROM account_balances WHERE id=src AND owner_id=u AND kind='deposit' AND book='velora' AND currency='SIM:VLR';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 IF avail<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 IF NOT EXISTS(SELECT 1 FROM accounts WHERE id=dst AND kind='deposit' AND book='velora' AND currency='SIM:VLR') THEN RETURN jsonb_build_object('error','recipient_unavailable'); END IF;
 PERFORM post_pair(jid,'velora','SIM:VLR','transfer',tid,u,src,dst,n);
 INSERT INTO transfers(id,actor,idempotency_key,from_id,to_id,amount,currency,journal_id) VALUES(tid,u,k,src,dst,n,'SIM:VLR',jid);
 INSERT INTO outbox(id,event_type,payload) VALUES(jid,'transfer',jsonb_build_object('transfer_id',tid,'journal_id',jid));
 RETURN jsonb_build_object('id',tid,'status','settled','replayed',false);
END $$;
REVOKE ALL ON FUNCTION core_register(text,text,bytea),core_transfer(bytea,uuid,uuid,uuid,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION core_register(text,text,bytea),core_transfer(bytea,uuid,uuid,uuid,bigint) TO velora_runtime;
REVOKE INSERT ON users,sessions,accounts,transfers,grants,outbox FROM velora_runtime;
REVOKE EXECUTE ON FUNCTION post_pair(uuid,text,text,text,uuid,uuid,uuid,uuid,bigint) FROM velora_runtime;
-- Bound active sessions by expiring oldest sessions only after successful password verification.
CREATE OR REPLACE FUNCTION login_verified(u uuid,expected text,t bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 IF NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) OR t IS NULL OR octet_length(t)<>32 THEN RETURN false; END IF;
 DELETE FROM sessions WHERE token_hash IN (SELECT token_hash FROM sessions WHERE user_id=u AND expires_at>clock_timestamp() ORDER BY created_at DESC,id DESC OFFSET 9);
 INSERT INTO sessions(token_hash,user_id,expires_at) VALUES(t,u,clock_timestamp()+interval '1 hour'); RETURN true;
END $$;
-- Index supports stable, account-scoped statement ordering / date range reads.
CREATE INDEX journal_created_id ON journal(created_at DESC,id DESC);
CREATE INDEX postings_account_journal ON postings(account_id,journal_id);

-- Runtime can verify SQLx migration checksums but cannot apply migrations.
GRANT SELECT ON _sqlx_migrations TO velora_runtime;
-- Prevent direct deletion of another user's session with runtime table privileges.
CREATE FUNCTION core_logout(h bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 DELETE FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 RETURN FOUND;
END $$;
CREATE FUNCTION core_cleanup() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 DELETE FROM sessions WHERE expires_at<=now();
 DELETE FROM auth_attempts WHERE window_start<now()-interval '1 day';
$$;
REVOKE ALL ON FUNCTION core_logout(bytea),core_cleanup() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION core_logout(bytea),core_cleanup() TO velora_runtime;
REVOKE DELETE ON sessions,auth_attempts FROM velora_runtime;
