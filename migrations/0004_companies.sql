-- Company formation: virtual registration fee and separately held corporate capital.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital'));
INSERT INTO settings VALUES ('company_fee_minor',50000),('company_capital_minor',200000),('company_tariff_version',1);
-- Deposit liability held for the virtual treasury; not a new money issue.
INSERT INTO accounts(id,book,currency,kind) VALUES ('00000000-0000-4000-8000-000000000005','velora','SIM:VLR','fund');
CREATE TABLE companies (
 id uuid PRIMARY KEY, founder uuid NOT NULL REFERENCES users(id), name text NOT NULL CHECK(char_length(name) BETWEEN 3 AND 64),
 name_key text UNIQUE NOT NULL, account_id uuid UNIQUE NOT NULL REFERENCES accounts(id),
 idempotency_key uuid NOT NULL, tariff_version bigint NOT NULL, fee bigint NOT NULL CHECK(fee>0), capital bigint NOT NULL CHECK(capital>0),
 created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(founder,idempotency_key)
);
GRANT SELECT ON companies TO velora_runtime;
CREATE FUNCTION establish_company(p_actor uuid,p_key uuid,p_name text,p_version bigint,p_id uuid,p_account uuid,p_fee_j uuid,p_cap_j uuid)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE existing companies%ROWTYPE; v_fee bigint; v_capital bigint; v_version bigint; source uuid; funds bigint;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF p_name IS NULL OR char_length(p_name) NOT BETWEEN 3 AND 64 OR p_name<>btrim(p_name) OR p_name ~ '[[:cntrl:]]' THEN RETURN jsonb_build_object('error','invalid_company_name'); END IF;
 SELECT * INTO existing FROM companies WHERE founder=p_actor AND idempotency_key=p_key;
 IF FOUND THEN
   IF existing.name<>p_name OR existing.tariff_version<>p_version THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
   RETURN jsonb_build_object('id',existing.id,'status','active','replayed',true);
 END IF;
 SELECT value INTO v_version FROM settings WHERE key='company_tariff_version';
 SELECT value INTO v_fee FROM settings WHERE key='company_fee_minor';
 SELECT value INTO v_capital FROM settings WHERE key='company_capital_minor';
 IF p_version IS DISTINCT FROM v_version THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
 IF EXISTS(SELECT 1 FROM companies WHERE name_key=lower(p_name)) THEN RETURN jsonb_build_object('error','company_name_taken'); END IF;
 SELECT id,balance INTO source,funds FROM account_balances WHERE owner_id=p_actor AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF source IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 IF funds<v_fee+v_capital THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 INSERT INTO accounts(id,book,currency,kind) VALUES(p_account,'velora','SIM:VLR','fund');
 INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(p_id,p_actor,p_name,lower(p_name),p_account,p_key,v_version,v_fee,v_capital);
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(p_fee_j,'velora','SIM:VLR','company_fee',p_id,p_actor),(p_cap_j,'velora','SIM:VLR','company_capital',p_id,p_actor);
 INSERT INTO postings(journal_id,account_id,book,currency,amount) VALUES
 (p_fee_j,source,'velora','SIM:VLR',-v_fee),(p_fee_j,'00000000-0000-4000-8000-000000000005','velora','SIM:VLR',v_fee),
 (p_cap_j,source,'velora','SIM:VLR',-v_capital),(p_cap_j,p_account,'velora','SIM:VLR',v_capital);
 INSERT INTO outbox(id,event_type,payload) VALUES(p_id,'company_established',jsonb_build_object('company_id',p_id,'founder',p_actor));
 RETURN jsonb_build_object('id',p_id,'status','active','replayed',false);
END $$;
REVOKE ALL ON FUNCTION establish_company(uuid,uuid,text,bigint,uuid,uuid,uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION establish_company(uuid,uuid,text,bigint,uuid,uuid,uuid,uuid) TO velora_runtime;
