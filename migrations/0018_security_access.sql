-- v0.13: public session identifiers, bounded login history, scoped developer keys.
ALTER TABLE sessions ADD COLUMN id uuid NOT NULL DEFAULT gen_random_uuid();
ALTER TABLE sessions ADD COLUMN created_at timestamptz NOT NULL DEFAULT clock_timestamp();
-- Previous tokens have no recorded creation time. Their known lifetime is one hour.
UPDATE sessions SET created_at=expires_at-interval '1 hour';
ALTER TABLE sessions ADD CONSTRAINT sessions_public_id UNIQUE(id);
CREATE INDEX sessions_user_expiry ON sessions(user_id,expires_at);
CREATE TABLE session_events (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), user_id uuid NOT NULL REFERENCES users(id),
 session_id uuid NOT NULL, kind text NOT NULL CHECK(kind IN ('login','ended')),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX session_events_user_time ON session_events(user_id,created_at DESC);
CREATE FUNCTION record_session_event() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 IF TG_OP='INSERT' THEN
  INSERT INTO session_events(user_id,session_id,kind) VALUES(NEW.user_id,NEW.id,'login'); RETURN NEW;
 END IF;
 IF OLD.expires_at>clock_timestamp() THEN
  INSERT INTO session_events(user_id,session_id,kind) VALUES(OLD.user_id,OLD.id,'ended');
 END IF;
 RETURN OLD;
END $$;
REVOKE ALL ON FUNCTION record_session_event() FROM PUBLIC;
CREATE TRIGGER session_login AFTER INSERT ON sessions FOR EACH ROW EXECUTE FUNCTION record_session_event();
CREATE TRIGGER session_end AFTER DELETE ON sessions FOR EACH ROW EXECUTE FUNCTION record_session_event();
CREATE FUNCTION security_sessions(h bytea) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (
  SELECT s.id,s.created_at,s.expires_at,s.token_hash=h AS "current" FROM sessions s WHERE s.user_id=me.user_id AND s.expires_at>now() ORDER BY s.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'events',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT e.session_id,e.kind,e.created_at FROM session_events e WHERE e.user_id=me.user_id AND e.created_at>now()-interval '30 days' ORDER BY e.created_at DESC LIMIT 100)x),'[]'::jsonb))
 FROM sessions me WHERE me.token_hash=h AND me.expires_at>now()
$$;
CREATE FUNCTION security_revoke(h bytea,target uuid,others boolean) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE me sessions%ROWTYPE; n bigint;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT * INTO me FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF others IS NULL OR (others AND target IS NOT NULL) OR (NOT others AND target IS NULL) THEN RETURN jsonb_build_object('error','invalid_action'); END IF;
 IF NOT others AND target=me.id THEN RETURN jsonb_build_object('error','current_session'); END IF;
 DELETE FROM sessions WHERE user_id=me.user_id AND id<>me.id AND expires_at>clock_timestamp() AND (others OR id=target);
 GET DIAGNOSTICS n=ROW_COUNT;
 IF NOT others AND n=0 THEN RETURN jsonb_build_object('error','session_not_found'); END IF;
 RETURN jsonb_build_object('revoked',n);
END $$;
CREATE TABLE developer_keys (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), user_id uuid NOT NULL REFERENCES users(id),
 label text NOT NULL CHECK(length(label) BETWEEN 1 AND 48),
 scope text NOT NULL CHECK(scope IN ('accounts:read','history:read')),
 token_hash bytea NOT NULL UNIQUE CHECK(octet_length(token_hash)=32),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(), expires_at timestamptz NOT NULL,
 revoked_at timestamptz, CHECK(expires_at>created_at)
);
CREATE INDEX developer_keys_user ON developer_keys(user_id,created_at DESC);
CREATE FUNCTION developer_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (
 SELECT id,label,scope,created_at,expires_at,revoked_at,revoked_at IS NULL AND expires_at>now() AS active
 FROM developer_keys WHERE user_id=u ORDER BY created_at DESC LIMIT 100)x),'[]'::jsonb))
$$;
CREATE FUNCTION developer_issue(h bytea,l text,s text,k bytea) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; kid uuid; expiry timestamptz:=clock_timestamp()+interval '30 days';
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF l IS NULL OR length(btrim(l)) NOT BETWEEN 1 AND 48 OR s IS NULL OR s NOT IN ('accounts:read','history:read') OR k IS NULL OR octet_length(k)<>32 THEN RETURN jsonb_build_object('error','invalid_action'); END IF;
 IF (SELECT count(*) FROM developer_keys WHERE user_id=u AND revoked_at IS NULL AND expires_at>clock_timestamp())>=5 THEN RETURN jsonb_build_object('error','developer_key_limit'); END IF;
 INSERT INTO developer_keys(user_id,label,scope,token_hash,expires_at) VALUES(u,btrim(l),s,k,expiry) RETURNING id INTO kid;
 RETURN jsonb_build_object('id',kid,'expires_at',expiry);
END $$;
CREATE FUNCTION developer_revoke(h bytea,k uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 UPDATE developer_keys SET revoked_at=COALESCE(revoked_at,clock_timestamp()) WHERE user_id=u AND id=k;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','developer_key_not_found'); END IF;
 RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION developer_read(h bytea,s text) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE k developer_keys%ROWTYPE;
BEGIN
 SELECT * INTO k FROM developer_keys WHERE token_hash=h AND revoked_at IS NULL AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF k.scope<>s THEN RETURN jsonb_build_object('error','scope_denied'); END IF;
 IF s='accounts:read' THEN
  RETURN jsonb_build_object('simulation',true,'items',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT id,book AS bank,currency,balance::text AS balance_minor FROM account_balances WHERE owner_id=k.user_id ORDER BY book,currency LIMIT 100)x),'[]'::jsonb));
 ELSIF s='history:read' THEN
  RETURN jsonb_build_object('simulation',true,'items',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT j.id,j.event_type AS type,j.currency,p.amount::text AS amount_minor,j.created_at FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id=k.user_id ORDER BY j.created_at DESC,j.id DESC LIMIT 100)x),'[]'::jsonb));
 END IF;
 RETURN jsonb_build_object('error','scope_denied');
END $$;
CREATE FUNCTION security_cleanup() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 DELETE FROM session_events WHERE created_at<now()-interval '30 days';
 DELETE FROM developer_keys WHERE expires_at<now()-interval '30 days';
$$;
REVOKE ALL ON FUNCTION security_sessions(bytea),security_revoke(bytea,uuid,boolean),developer_snapshot(uuid),developer_issue(bytea,text,text,bytea),developer_revoke(bytea,uuid),developer_read(bytea,text),security_cleanup() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION security_sessions(bytea),security_revoke(bytea,uuid,boolean),developer_snapshot(uuid),developer_issue(bytea,text,text,bytea),developer_revoke(bytea,uuid),developer_read(bytea,text),security_cleanup() TO velora_runtime;
