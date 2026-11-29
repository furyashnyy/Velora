-- MFA is opt-in. The application encrypts seeds with AES-256-GCM; SQL never sees clear seeds/codes.
CREATE TABLE mfa_factors (
 user_id uuid PRIMARY KEY REFERENCES users(id), id uuid NOT NULL UNIQUE,
 sealed bytea NOT NULL CHECK(octet_length(sealed)=48), last_counter bigint NOT NULL CHECK(last_counter>=0),
 enabled_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE mfa_pending (
 user_id uuid PRIMARY KEY REFERENCES users(id), id uuid NOT NULL UNIQUE,
 session_id uuid NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
 sealed bytea NOT NULL CHECK(octet_length(sealed)=48), expires_at timestamptz NOT NULL
);
CREATE TABLE mfa_recovery (
 factor_id uuid NOT NULL REFERENCES mfa_factors(id) ON DELETE CASCADE,
 digest bytea NOT NULL CHECK(octet_length(digest)=32), PRIMARY KEY(factor_id,digest)
);
CREATE TABLE mfa_events (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), user_id uuid NOT NULL REFERENCES users(id),
 kind text NOT NULL CHECK(kind IN ('enabled','disabled','recovery_used','recovery_rotated')),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX mfa_events_user_time ON mfa_events(user_id,created_at DESC);
CREATE INDEX mfa_pending_expiry ON mfa_pending(expires_at);
REVOKE ALL ON mfa_factors,mfa_pending,mfa_recovery,mfa_events FROM PUBLIC,velora_runtime;
CREATE FUNCTION mfa_status(h bytea) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('enabled',f.id IS NOT NULL,'enabled_at',f.enabled_at,
 'recovery_remaining',(SELECT count(*) FROM mfa_recovery r WHERE r.factor_id=f.id),
 'pending',EXISTS(SELECT 1 FROM mfa_pending p WHERE p.session_id=s.id AND p.expires_at>now()),
 'events',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC,x.kind) FROM (SELECT kind,created_at FROM mfa_events WHERE user_id=s.user_id AND created_at>now()-interval '30 days' ORDER BY created_at DESC,id DESC LIMIT 30)x),'[]'::jsonb))
 FROM sessions s LEFT JOIN mfa_factors f ON f.user_id=s.user_id WHERE s.token_hash=h AND s.expires_at>now()
$$;
CREATE FUNCTION mfa_material(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('id',id,'sealed',encode(sealed,'hex')) FROM mfa_factors WHERE user_id=u
$$;
CREATE FUNCTION mfa_pending_material(h bytea) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('id',p.id,'sealed',encode(p.sealed,'hex')) FROM mfa_pending p JOIN sessions s ON s.id=p.session_id WHERE s.token_hash=h AND s.expires_at>now() AND p.expires_at>now()
$$;
CREATE FUNCTION mfa_begin(h bytea,expected text,fid uuid,cipher bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE s sessions%ROWTYPE;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT * INTO s FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND OR NOT EXISTS(SELECT 1 FROM users WHERE id=s.user_id AND password_hash=expected) OR EXISTS(SELECT 1 FROM mfa_factors WHERE user_id=s.user_id) OR fid IS NULL OR cipher IS NULL OR octet_length(cipher)<>48 THEN RETURN false; END IF;
 INSERT INTO mfa_pending(user_id,id,session_id,sealed,expires_at) VALUES(s.user_id,fid,s.id,cipher,clock_timestamp()+interval '10 minutes') ON CONFLICT(user_id) DO UPDATE SET id=EXCLUDED.id,session_id=EXCLUDED.session_id,sealed=EXCLUDED.sealed,expires_at=EXCLUDED.expires_at;
 RETURN true;
END $$;
CREATE FUNCTION mfa_cancel(h bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE sid uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT id INTO sid FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp(); IF NOT FOUND THEN RETURN false; END IF;
 DELETE FROM mfa_pending WHERE session_id=sid; RETURN true;
END $$;
-- Internal helpers: only callable by the migration owner through the public wrappers below.
CREATE FUNCTION mfa_valid_counter(c bigint) RETURNS boolean LANGUAGE sql VOLATILE SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT c IS NOT NULL AND c BETWEEN floor(extract(epoch FROM clock_timestamp())/30)::bigint-1 AND floor(extract(epoch FROM clock_timestamp())/30)::bigint+1
$$;
CREATE FUNCTION mfa_valid_recovery(d text[]) RETURNS boolean LANGUAGE sql IMMUTABLE SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT COALESCE(cardinality(d)=8 AND (SELECT count(DISTINCT x)=8 AND bool_and(x ~ '^[0-9a-f]{64}$') FROM unnest(d) AS t(x)),false)
$$;
CREATE FUNCTION mfa_invalidate(u uuid) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 -- Match password replacement's lock order. No financial tables are touched.
 PERFORM pg_advisory_xact_lock(61016);
 DELETE FROM sessions WHERE user_id=u;
 UPDATE developer_keys SET revoked_at=clock_timestamp() WHERE user_id=u AND revoked_at IS NULL;
 DELETE FROM mini_consents WHERE user_id=u;
END $$;
CREATE FUNCTION mfa_activate(h bytea,fid uuid,c bigint,d text[]) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE s sessions%ROWTYPE; p mfa_pending%ROWTYPE;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT * INTO s FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp(); IF NOT FOUND THEN RETURN false; END IF;
 SELECT * INTO p FROM mfa_pending WHERE user_id=s.user_id AND session_id=s.id AND id=fid AND expires_at>clock_timestamp();
 IF NOT FOUND OR EXISTS(SELECT 1 FROM mfa_factors WHERE user_id=s.user_id) OR NOT mfa_valid_counter(c) OR NOT mfa_valid_recovery(d) THEN RETURN false; END IF;
 INSERT INTO mfa_factors(user_id,id,sealed,last_counter) VALUES(s.user_id,fid,p.sealed,c);
 INSERT INTO mfa_recovery(factor_id,digest) SELECT fid,decode(x,'hex') FROM unnest(d) AS t(x);
 DELETE FROM mfa_pending WHERE user_id=s.user_id;
 INSERT INTO mfa_events(user_id,kind) VALUES(s.user_id,'enabled');
 PERFORM mfa_invalidate(s.user_id); RETURN true;
END $$;
-- Called only while holding 61002. Compare factor generation and consume proof atomically.
CREATE FUNCTION mfa_consume(u uuid,fid uuid,c bigint,r bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE f mfa_factors%ROWTYPE;
BEGIN
 SELECT * INTO f FROM mfa_factors WHERE user_id=u;
 IF NOT FOUND THEN RETURN fid IS NULL AND c IS NULL AND r IS NULL; END IF;
 IF fid IS DISTINCT FROM f.id THEN RETURN false; END IF;
 IF r IS NULL AND mfa_valid_counter(c) AND c>f.last_counter THEN
  UPDATE mfa_factors SET last_counter=c WHERE user_id=u; RETURN true;
 ELSIF c IS NULL AND r IS NOT NULL THEN
  DELETE FROM mfa_recovery WHERE factor_id=f.id AND digest=r;
  IF FOUND THEN INSERT INTO mfa_events(user_id,kind) VALUES(u,'recovery_used'); RETURN true; END IF;
 END IF;
 RETURN false;
END $$;
CREATE FUNCTION mfa_login(u uuid,expected text,t bytea,fid uuid,c bigint,r bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 IF NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) OR t IS NULL OR octet_length(t)<>32 THEN RETURN false; END IF;
 IF NOT mfa_consume(u,fid,c,r) THEN RETURN false; END IF;
 RETURN login_verified(u,expected,t);
END $$;
CREATE FUNCTION mfa_password_replace(u uuid,h bytea,expected text,replacement text,fid uuid,c bigint,r bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 IF NOT EXISTS(SELECT 1 FROM sessions WHERE token_hash=h AND user_id=u AND expires_at>clock_timestamp()) OR NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) OR replacement IS NULL OR replacement=expected OR replacement NOT LIKE '$argon2id$%' OR length(replacement)>256 THEN RETURN false; END IF;
 IF NOT mfa_consume(u,fid,c,r) THEN RETURN false; END IF;
 RETURN password_replace(u,h,expected,replacement);
END $$;
CREATE FUNCTION mfa_change(h bytea,expected text,fid uuid,c bigint,r bytea,op text,d text[]) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND OR NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) OR fid IS NULL OR op IS NULL OR op NOT IN ('disable','rotate') OR (op='rotate' AND NOT mfa_valid_recovery(d)) THEN RETURN false; END IF;
 IF NOT mfa_consume(u,fid,c,r) THEN RETURN false; END IF;
 IF op='disable' THEN
  DELETE FROM mfa_factors WHERE user_id=u;
  INSERT INTO mfa_events(user_id,kind) VALUES(u,'disabled');
 ELSE
  DELETE FROM mfa_recovery WHERE factor_id=fid;
  INSERT INTO mfa_recovery(factor_id,digest) SELECT fid,decode(x,'hex') FROM unnest(d) AS t(x);
  INSERT INTO mfa_events(user_id,kind) VALUES(u,'recovery_rotated');
 END IF;
 PERFORM mfa_invalidate(u); RETURN true;
END $$;
-- Do not allow old password-only SQL entry points to bypass the new proof check.
REVOKE EXECUTE ON FUNCTION login_verified(uuid,text,bytea),password_replace(uuid,bytea,text,text) FROM velora_runtime;
REVOKE ALL ON FUNCTION mfa_status(bytea),mfa_material(uuid),mfa_pending_material(bytea),mfa_begin(bytea,text,uuid,bytea),mfa_cancel(bytea),mfa_valid_counter(bigint),mfa_valid_recovery(text[]),mfa_invalidate(uuid),mfa_activate(bytea,uuid,bigint,text[]),mfa_consume(uuid,uuid,bigint,bytea),mfa_login(uuid,text,bytea,uuid,bigint,bytea),mfa_password_replace(uuid,bytea,text,text,uuid,bigint,bytea),mfa_change(bytea,text,uuid,bigint,bytea,text,text[]) FROM PUBLIC,velora_runtime;
GRANT EXECUTE ON FUNCTION mfa_status(bytea),mfa_material(uuid),mfa_pending_material(bytea),mfa_begin(bytea,text,uuid,bytea),mfa_cancel(bytea),mfa_activate(bytea,uuid,bigint,text[]),mfa_login(uuid,text,bytea,uuid,bigint,bytea),mfa_password_replace(uuid,bytea,text,text,uuid,bigint,bytea),mfa_change(bytea,text,uuid,bigint,bytea,text,text[]) TO velora_runtime;
-- Pending enrollment must never survive password change, session removal, or expiry.
CREATE OR REPLACE FUNCTION core_cleanup() RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 DELETE FROM sessions WHERE expires_at<=now();
 DELETE FROM auth_attempts WHERE window_start<now()-interval '1 day';
 DELETE FROM mfa_pending WHERE expires_at<=now();
 DELETE FROM mfa_events WHERE created_at<now()-interval '30 days';
$$;
-- Additional step-up gates. Old entry points are no longer directly executable by runtime.
CREATE FUNCTION mfa_developer_issue(h bytea,l text,s text,k bytea,fid uuid,c bigint,r bytea) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF NOT mfa_consume(u,fid,c,r) THEN RETURN jsonb_build_object('error','mfa_invalid'); END IF;
 RETURN developer_issue(h,l,s,k);
END $$;
CREATE FUNCTION mfa_mini_consent(h bytea,op text,expected text,fid uuid,c bigint,r bytea) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF op='enable' THEN
  IF expected IS NULL OR NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) THEN RETURN jsonb_build_object('error','password_incorrect'); END IF;
  IF NOT mfa_consume(u,fid,c,r) THEN RETURN jsonb_build_object('error','mfa_invalid'); END IF;
 END IF;
 RETURN mini_consent(h,op,expected);
END $$;
REVOKE EXECUTE ON FUNCTION developer_issue(bytea,text,text,bytea),mini_consent(bytea,text,text) FROM velora_runtime;
REVOKE ALL ON FUNCTION mfa_developer_issue(bytea,text,text,bytea,uuid,bigint,bytea),mfa_mini_consent(bytea,text,text,uuid,bigint,bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION mfa_developer_issue(bytea,text,text,bytea,uuid,bigint,bytea),mfa_mini_consent(bytea,text,text,uuid,bigint,bytea) TO velora_runtime;
