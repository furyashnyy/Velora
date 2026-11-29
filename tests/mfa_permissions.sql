-- Run only against the isolated database left by mfa_smoke.py. No money changes.
DO $$
DECLARE name text;
BEGIN
 FOREACH name IN ARRAY ARRAY['mfa_factors','mfa_pending','mfa_recovery','mfa_events'] LOOP
  IF has_table_privilege('velora_runtime',name,'SELECT') OR has_table_privilege('velora_runtime',name,'INSERT') OR has_table_privilege('velora_runtime',name,'UPDATE') OR has_table_privilege('velora_runtime',name,'DELETE') THEN RAISE EXCEPTION 'runtime has direct MFA table privilege: %',name; END IF;
 END LOOP;
 FOREACH name IN ARRAY ARRAY['login_verified(uuid,text,bytea)','password_replace(uuid,bytea,text,text)','developer_issue(bytea,text,text,bytea)','mini_consent(bytea,text,text)','mfa_consume(uuid,uuid,bigint,bytea)','mfa_invalidate(uuid)','mfa_valid_counter(bigint)','mfa_valid_recovery(text[])'] LOOP
  IF has_function_privilege('velora_runtime',name,'EXECUTE') THEN RAISE EXCEPTION 'old/internal MFA entry point executable: %',name; END IF;
 END LOOP;
 IF NOT has_function_privilege('velora_runtime','mfa_login(uuid,text,bytea,uuid,bigint,bytea)','EXECUTE') THEN RAISE EXCEPTION 'MFA login not available'; END IF;
 IF NOT EXISTS(SELECT 1 FROM mfa_factors) THEN RAISE EXCEPTION 'no enrolled test account'; END IF;
 IF EXISTS(SELECT 1 FROM mfa_factors WHERE octet_length(sealed)<>48) OR EXISTS(SELECT 1 FROM mfa_recovery WHERE octet_length(digest)<>32) THEN RAISE EXCEPTION 'MFA material size'; END IF;
 IF EXISTS(SELECT 1 FROM mfa_factors f WHERE (SELECT count(*) FROM mfa_recovery r WHERE r.factor_id=f.id)<>8) THEN RAISE EXCEPTION 'unexpected recovery count after TOTP-only login'; END IF;
 IF EXISTS(SELECT 1 FROM mfa_pending) THEN RAISE EXCEPTION 'orphaned pending enrollment'; END IF;
END $$;
