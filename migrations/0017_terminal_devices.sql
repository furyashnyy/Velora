-- Device credentials never grant personal account access. All changes and financial
-- commands use the same transaction advisory lock as the payment network.
CREATE TABLE terminal_credentials (
 id uuid PRIMARY KEY, terminal_id uuid NOT NULL REFERENCES payment_terminals(id),
 token_hash bytea NOT NULL UNIQUE CHECK(octet_length(token_hash)=32),
 issued_by uuid NOT NULL REFERENCES users(id), issued_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 expires_at timestamptz NOT NULL, revoked_at timestamptz,
 CHECK(expires_at>issued_at)
);
CREATE UNIQUE INDEX terminal_one_credential ON terminal_credentials(terminal_id) WHERE revoked_at IS NULL;
CREATE TABLE terminal_device_events (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), credential_id uuid NOT NULL REFERENCES terminal_credentials(id),
 action text NOT NULL CHECK(action IN ('issued','revoked','created','capture','cancel')),
 payment_id uuid REFERENCES payment_intents(id), created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE FUNCTION terminal_device_manage(u uuid,t uuid,act text,h bytea,expected uuid) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old_id uuid; new_id uuid; expiry timestamptz;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF NOT EXISTS(SELECT 1 FROM payment_terminals pt JOIN merchants m ON m.id=pt.merchant_id JOIN companies c ON c.id=m.company_id WHERE pt.id=t AND c.founder=u) THEN RETURN jsonb_build_object('error','terminal_not_found'); END IF;
 SELECT id INTO old_id FROM terminal_credentials WHERE terminal_id=t AND revoked_at IS NULL;
 IF act='status' THEN
  RETURN jsonb_build_object('credential',(SELECT jsonb_build_object('id',id,'issued_at',issued_at,'expires_at',expires_at,'active',expires_at>clock_timestamp()) FROM terminal_credentials WHERE id=old_id));
 END IF;
 IF act NOT IN ('issue','revoke') OR act IS NULL THEN RETURN jsonb_build_object('error','invalid_action'); END IF;
 IF old_id IS DISTINCT FROM expected THEN RETURN jsonb_build_object('error','credential_changed'); END IF;
 IF act='issue' AND (h IS NULL OR octet_length(h)<>32) THEN RETURN jsonb_build_object('error','invalid_action'); END IF;
 IF old_id IS NOT NULL THEN
  UPDATE terminal_credentials SET revoked_at=clock_timestamp() WHERE id=old_id;
  INSERT INTO terminal_device_events(credential_id,action) VALUES(old_id,'revoked');
 END IF;
 IF act='revoke' THEN RETURN jsonb_build_object('ok',true); END IF;
 new_id:=gen_random_uuid(); expiry:=clock_timestamp()+interval '30 days';
 INSERT INTO terminal_credentials(id,terminal_id,token_hash,issued_by,expires_at) VALUES(new_id,t,h,u,expiry);
 INSERT INTO terminal_device_events(credential_id,action) VALUES(new_id,'issued');
 RETURN jsonb_build_object('id',new_id,'expires_at',expiry);
END $$;
REVOKE ALL ON FUNCTION terminal_device_manage(uuid,uuid,text,bytea,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION terminal_device_manage(uuid,uuid,text,bytea,uuid) TO velora_runtime;
CREATE FUNCTION terminal_device_command(h bytea,act text,k uuid,pid uuid,n bigint,d text) RETURNS jsonb
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE dev record; result jsonb;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT tc.id,tc.terminal_id,c.founder,c.name AS merchant,t.name AS terminal INTO dev FROM terminal_credentials tc
 JOIN payment_terminals t ON t.id=tc.terminal_id JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id
 WHERE tc.token_hash=h AND tc.revoked_at IS NULL AND tc.expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF act='info' THEN RETURN jsonb_build_object('terminal_id',dev.terminal_id,'terminal',dev.terminal,'merchant',dev.merchant,'currency','SIM:VLR'); END IF;
 IF act='list' THEN RETURN jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(p) ORDER BY p.created_at DESC,p.id) FROM (SELECT id,amount::text AS amount_minor,description,status,created_at,expires_at,changed_at FROM payment_intents WHERE terminal_id=dev.terminal_id ORDER BY created_at DESC,id LIMIT 100)p),'[]'::jsonb)); END IF;
 IF act='create' THEN
  IF k IS NULL THEN RETURN jsonb_build_object('error','invalid_payment'); END IF;
  result:=create_payment(dev.founder,k,dev.terminal_id,n,d);
 ELSIF act IN ('detail','capture','cancel') THEN
  IF NOT EXISTS(SELECT 1 FROM payment_intents WHERE id=pid AND terminal_id=dev.terminal_id) THEN RETURN jsonb_build_object('error','payment_not_found'); END IF;
  IF act='detail' THEN RETURN (SELECT jsonb_build_object('id',id,'amount_minor',amount::text,'description',description,'status',status,'expires_at',expires_at,'changed_at',changed_at) FROM payment_intents WHERE id=pid); END IF;
  result:=payment_step(dev.founder,pid,act,NULL,NULL);
 ELSE RETURN jsonb_build_object('error','invalid_action'); END IF;
 IF NOT (result ? 'error') AND COALESCE((result->>'replayed')::boolean,false)=false THEN
  INSERT INTO terminal_device_events(credential_id,action,payment_id) VALUES(dev.id,CASE WHEN act='create' THEN 'created' ELSE act END,(result->>'id')::uuid);
 END IF;
 RETURN result;
END $$;
REVOKE ALL ON FUNCTION terminal_device_command(bytea,text,uuid,uuid,bigint,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION terminal_device_command(bytea,text,uuid,uuid,bigint,text) TO velora_runtime;
