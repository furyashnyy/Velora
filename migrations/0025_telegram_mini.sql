-- Mini App grants read-only access to an existing, explicitly linked and consenting user.
-- No journal, postings, balances or payment routines are changed.
CREATE TABLE mini_consents (
 user_id uuid PRIMARY KEY REFERENCES telegram_links(user_id) ON DELETE CASCADE,
 enabled_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE mini_proofs (
 proof_hash bytea PRIMARY KEY CHECK(octet_length(proof_hash)=32),
 expires_at timestamptz NOT NULL
);
CREATE TABLE mini_sessions (
 token_hash bytea PRIMARY KEY CHECK(octet_length(token_hash)=32),
 user_id uuid NOT NULL REFERENCES mini_consents(user_id) ON DELETE CASCADE,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 expires_at timestamptz NOT NULL
);
CREATE TABLE mini_access_events (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), user_id uuid NOT NULL REFERENCES users(id),
 kind text NOT NULL CHECK(kind IN ('enabled','disabled','revoked','exchanged','logout','password_reset','unlinked')),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX mini_access_events_user ON mini_access_events(user_id,created_at DESC);
CREATE INDEX mini_sessions_user ON mini_sessions(user_id,created_at);
CREATE INDEX mini_proofs_expiry ON mini_proofs(expires_at);
REVOKE ALL ON mini_consents,mini_proofs,mini_sessions,mini_access_events FROM PUBLIC,velora_runtime;
CREATE FUNCTION mini_settings(h bytea) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 RETURN jsonb_build_object('enabled',EXISTS(SELECT 1 FROM mini_consents WHERE user_id=u),'linked',EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u),'active_sessions',(SELECT count(*) FROM mini_sessions WHERE user_id=u AND expires_at>now()),'events',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC,x.kind) FROM (SELECT kind,created_at FROM mini_access_events WHERE user_id=u AND created_at>=now()-interval '30 days' ORDER BY created_at DESC,id DESC LIMIT 20)x),'[]'::jsonb));
END $$;
CREATE FUNCTION mini_consent(h bytea,op text,expected text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 PERFORM pg_advisory_xact_lock(61016);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp() FOR SHARE;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF op='enable' THEN
  IF expected IS NULL OR NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) THEN RETURN jsonb_build_object('error','password_incorrect'); END IF;
  IF NOT EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u) THEN RETURN jsonb_build_object('error','mini_not_linked'); END IF;
  INSERT INTO mini_consents(user_id) VALUES(u) ON CONFLICT DO NOTHING;
  IF FOUND THEN INSERT INTO mini_access_events(user_id,kind) VALUES(u,'enabled'); END IF;
 ELSIF op='disable' THEN DELETE FROM mini_consents WHERE user_id=u; IF FOUND THEN INSERT INTO mini_access_events(user_id,kind) VALUES(u,'disabled'); END IF;
 ELSIF op='revoke' THEN DELETE FROM mini_sessions WHERE user_id=u; INSERT INTO mini_access_events(user_id,kind) VALUES(u,'revoked');
 ELSE RETURN jsonb_build_object('error','mini_invalid'); END IF;
 RETURN mini_settings(h);
END $$;
-- Only trusted Rust verifier can call this function. The proof is Telegram's verified MAC,
-- not a hash of the raw query (reordering/encoding cannot bypass replay checks).
CREATE FUNCTION mini_exchange(t bigint,p bytea,h bytea) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 IF t IS NULL OR t<=0 OR p IS NULL OR octet_length(p)<>32 OR h IS NULL OR octet_length(h)<>32 THEN RETURN jsonb_build_object('error','mini_invalid'); END IF;
 PERFORM pg_advisory_xact_lock(61016);
 SELECT l.user_id INTO u FROM telegram_links l JOIN mini_consents c ON c.user_id=l.user_id WHERE l.telegram_id=t;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','mini_not_enabled'); END IF;
 INSERT INTO mini_proofs VALUES(p,clock_timestamp()+interval '10 minutes') ON CONFLICT DO NOTHING;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','mini_replay'); END IF;
 DELETE FROM mini_sessions WHERE user_id=u AND expires_at<=clock_timestamp();
 DELETE FROM mini_sessions WHERE token_hash IN (SELECT token_hash FROM mini_sessions WHERE user_id=u ORDER BY created_at DESC,token_hash DESC OFFSET 2);
 INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(h,u,clock_timestamp()+interval '15 minutes');
 INSERT INTO mini_access_events(user_id,kind) VALUES(u,'exchanged');
 RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION mini_read(h bytea,view_name text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; data jsonb; reads integer;
BEGIN
 SELECT user_id INTO u FROM mini_sessions WHERE token_hash=h AND expires_at>clock_timestamp() FOR SHARE;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 INSERT INTO auth_attempts VALUES('mini:read:'||u::text,now(),1) ON CONFLICT(bucket) DO UPDATE SET attempts=CASE WHEN auth_attempts.window_start<now()-interval '1 minute' THEN 1 ELSE least(auth_attempts.attempts+1,1000000) END,window_start=CASE WHEN auth_attempts.window_start<now()-interval '1 minute' THEN now() ELSE auth_attempts.window_start END RETURNING attempts INTO reads;
 IF reads>60 THEN RETURN jsonb_build_object('error','rate_limited'); END IF;
 IF view_name='home' THEN
  SELECT jsonb_build_object('username',username,'accounts',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.currency,x.bank) FROM (SELECT a.book AS bank,a.currency,a.balance::text AS balance_minor FROM account_balances a WHERE a.owner_id=u AND a.kind='deposit')x),'[]'::jsonb),'unread',inbox_snapshot(u)->'unread') INTO data FROM users WHERE id=u;
 ELSIF view_name='history' THEN
  SELECT jsonb_build_object('items',COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC,x.journal_id DESC,x.account_id DESC),'[]'::jsonb)) INTO data FROM (SELECT j.id AS journal_id,a.id AS account_id,j.event_type AS kind,a.book AS bank,p.currency,p.amount::text AS amount_minor,j.created_at FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id=u ORDER BY j.created_at DESC,j.id DESC,a.id DESC LIMIT 50)x;
 ELSIF view_name='notifications' THEN
  SELECT jsonb_build_object('unread',s->'unread','items',COALESCE((SELECT jsonb_agg(x - 'ticket' - 'event_id' ORDER BY ord) FROM jsonb_array_elements(s->'items') WITH ORDINALITY AS e(x,ord)),'[]'::jsonb)) INTO data FROM (SELECT inbox_snapshot(u) AS s)q;
 ELSIF view_name='cards' THEN
  SELECT jsonb_build_object('items',COALESCE(jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC),'[]'::jsonb)) INTO data FROM (SELECT design,status,created_at,expires_at FROM virtual_cards WHERE owner_id=u ORDER BY created_at DESC LIMIT 50)x;
 ELSE RETURN jsonb_build_object('error','mini_invalid'); END IF;
 RETURN data || jsonb_build_object('simulation',true,'as_of',now());
END $$;
CREATE FUNCTION mini_logout(h bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 DELETE FROM mini_sessions WHERE token_hash=h RETURNING user_id INTO u;
 IF NOT FOUND THEN RETURN false; END IF;
 INSERT INTO mini_access_events(user_id,kind) VALUES(u,'logout'); RETURN true;
END $$;
-- Password changes invalidate the opt-in and all Mini App sessions. Unlink cascades too.
CREATE FUNCTION mini_password_reset() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 IF NEW.password_hash IS DISTINCT FROM OLD.password_hash THEN
  PERFORM pg_advisory_xact_lock(61016);
  DELETE FROM mini_consents WHERE user_id=NEW.id;
  IF FOUND THEN INSERT INTO mini_access_events(user_id,kind) VALUES(NEW.id,'password_reset'); END IF;
 END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER mini_password_changed AFTER UPDATE OF password_hash ON users FOR EACH ROW EXECUTE FUNCTION mini_password_reset();
CREATE FUNCTION mini_unlinked() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 INSERT INTO mini_access_events(user_id,kind) VALUES(OLD.user_id,'unlinked'); RETURN OLD;
END $$;
CREATE TRIGGER mini_unlink_event AFTER DELETE ON telegram_links FOR EACH ROW EXECUTE FUNCTION mini_unlinked();
CREATE OR REPLACE FUNCTION telegram_cleanup() RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 DELETE FROM telegram_challenges WHERE expires_at<now();
 DELETE FROM mini_sessions WHERE expires_at<=now();
 DELETE FROM mini_proofs WHERE expires_at<=now();
 DELETE FROM mini_access_events WHERE created_at<now()-interval '30 days';
END $$;
REVOKE ALL ON FUNCTION mini_settings(bytea),mini_consent(bytea,text,text),mini_exchange(bigint,bytea,bytea),mini_read(bytea,text),mini_logout(bytea),mini_password_reset(),mini_unlinked() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mini_settings(bytea),mini_consent(bytea,text,text),mini_exchange(bigint,bytea,bytea),mini_read(bytea,text),mini_logout(bytea) TO velora_runtime;
