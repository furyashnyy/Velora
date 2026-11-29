-- Explicit two-sided linking. Bot receives a one-time high entropy token, browser confirms the claimed numeric ID.
CREATE TABLE telegram_links(user_id uuid PRIMARY KEY REFERENCES users(id),telegram_id bigint UNIQUE NOT NULL CHECK(telegram_id>0),linked_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE telegram_challenges(user_id uuid PRIMARY KEY REFERENCES users(id),token_hash bytea UNIQUE NOT NULL CHECK(octet_length(token_hash)=32),expires_at timestamptz NOT NULL,claimed_id bigint CHECK(claimed_id>0));
CREATE TABLE telegram_link_events(id uuid PRIMARY KEY DEFAULT gen_random_uuid(),user_id uuid NOT NULL REFERENCES users(id),event text NOT NULL CHECK(event IN ('linked','unlinked')),created_at timestamptz NOT NULL DEFAULT now());
CREATE TRIGGER immutable_telegram_events BEFORE UPDATE OR DELETE ON telegram_link_events FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE FUNCTION telegram_status(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('linked_id',(SELECT telegram_id::text FROM telegram_links WHERE user_id=u),'pending_id',(SELECT claimed_id::text FROM telegram_challenges WHERE user_id=u AND expires_at>now()),'pending',EXISTS(SELECT 1 FROM telegram_challenges WHERE user_id=u AND expires_at>now()))
$$;
CREATE FUNCTION telegram_begin(u uuid,h bytea) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61016);
 IF EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u) THEN RETURN jsonb_build_object('error','telegram_conflict'); END IF;
 INSERT INTO telegram_challenges(user_id,token_hash,expires_at) VALUES(u,h,clock_timestamp()+interval '5 minutes') ON CONFLICT(user_id) DO UPDATE SET token_hash=excluded.token_hash,expires_at=excluded.expires_at,claimed_id=NULL;
 RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION telegram_claim(h bytea,t bigint) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61016);
 IF t<=0 OR EXISTS(SELECT 1 FROM telegram_links WHERE telegram_id=t) THEN RETURN false; END IF;
 UPDATE telegram_challenges SET claimed_id=t WHERE token_hash=h AND expires_at>clock_timestamp() AND (claimed_id IS NULL OR claimed_id=t);
 RETURN FOUND;
END $$;
CREATE FUNCTION telegram_confirm(u uuid,t bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61016);
 IF EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u AND telegram_id=t) THEN RETURN jsonb_build_object('ok',true); END IF;
 IF NOT EXISTS(SELECT 1 FROM telegram_challenges WHERE user_id=u AND claimed_id=t AND expires_at>clock_timestamp()) OR EXISTS(SELECT 1 FROM telegram_links WHERE user_id=u OR telegram_id=t) THEN RETURN jsonb_build_object('error','telegram_conflict'); END IF;
 INSERT INTO telegram_links(user_id,telegram_id) VALUES(u,t); DELETE FROM telegram_challenges WHERE user_id=u;
 INSERT INTO telegram_link_events(user_id,event) VALUES(u,'linked'); RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION telegram_unlink(u uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61016);
 DELETE FROM telegram_challenges WHERE user_id=u; DELETE FROM telegram_links WHERE user_id=u;
 IF FOUND THEN INSERT INTO telegram_link_events(user_id,event) VALUES(u,'unlinked'); END IF;
 RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION telegram_summary(t bigint) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('unread',(SELECT count(*) FROM inbox_events e WHERE e.recipient=l.user_id AND e.created_at>=now()-interval '30 days' AND NOT EXISTS(SELECT 1 FROM inbox_read r WHERE r.recipient=l.user_id AND r.event_id=e.event_id)), 'accounts',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT currency, sum(balance)::text AS amount_minor FROM account_balances WHERE owner_id=l.user_id AND kind='deposit' GROUP BY currency ORDER BY currency)x),'[]'::jsonb)) FROM telegram_links l WHERE l.telegram_id=t
$$;
CREATE FUNCTION telegram_cleanup() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$ DELETE FROM telegram_challenges WHERE expires_at<now() $$;
REVOKE ALL ON FUNCTION telegram_status(uuid),telegram_begin(uuid,bytea),telegram_claim(bytea,bigint),telegram_confirm(uuid,bigint),telegram_unlink(uuid),telegram_summary(bigint),telegram_cleanup() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION telegram_status(uuid),telegram_begin(uuid,bytea),telegram_claim(bytea,bigint),telegram_confirm(uuid,bigint),telegram_unlink(uuid),telegram_summary(bigint),telegram_cleanup() TO velora_runtime;
