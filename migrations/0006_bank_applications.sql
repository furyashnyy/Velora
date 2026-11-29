-- Funded applications only; no automatic granting of a bank license.
INSERT INTO settings VALUES ('bank_fee_minor',1000000),('bank_capital_minor',10000000),('bank_collateral_minor',1000000),('bank_tariff_version',1);
CREATE TABLE bank_applications (
 id uuid PRIMARY KEY, founder uuid NOT NULL REFERENCES users(id), name text NOT NULL, name_key text NOT NULL,
 idem uuid NOT NULL, tariff_version bigint NOT NULL, fee bigint NOT NULL CHECK(fee>0), capital bigint NOT NULL CHECK(capital>0), collateral bigint NOT NULL CHECK(collateral>0),
 capital_account uuid UNIQUE NOT NULL REFERENCES accounts(id), collateral_account uuid UNIQUE NOT NULL REFERENCES accounts(id),
 status text NOT NULL DEFAULT 'under_review' CHECK(status IN ('under_review','cancelled')), created_at timestamptz NOT NULL DEFAULT now(), cancelled_at timestamptz, UNIQUE(founder,idem)
);
CREATE UNIQUE INDEX pending_bank_name ON bank_applications(name_key) WHERE status='under_review';
GRANT SELECT ON bank_applications TO velora_runtime;
CREATE FUNCTION submit_bank_application(u uuid,k uuid,n text,v bigint,bid uuid,ca uuid,co uuid,jf uuid,jc uuid,jd uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old bank_applications%ROWTYPE; fee bigint; cap bigint; col bigint; ver bigint; src uuid; funds bigint;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF n IS NULL OR char_length(n) NOT BETWEEN 3 AND 64 OR n<>btrim(n) OR n ~ '[[:cntrl:]]' THEN RETURN jsonb_build_object('error','invalid_company_name'); END IF;
 SELECT * INTO old FROM bank_applications WHERE founder=u AND idem=k;
 IF FOUND THEN
  IF old.name<>n OR old.tariff_version<>v THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status',old.status,'replayed',true);
 END IF;
 SELECT value INTO fee FROM settings WHERE key='bank_fee_minor'; SELECT value INTO cap FROM settings WHERE key='bank_capital_minor'; SELECT value INTO col FROM settings WHERE key='bank_collateral_minor'; SELECT value INTO ver FROM settings WHERE key='bank_tariff_version';
 IF v IS DISTINCT FROM ver THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
 IF EXISTS(SELECT 1 FROM institutions WHERE lower(name)=lower(n)) OR EXISTS(SELECT 1 FROM bank_applications WHERE name_key=lower(n) AND status='under_review') THEN RETURN jsonb_build_object('error','company_name_taken'); END IF;
 SELECT id,balance INTO src,funds FROM account_balances WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF src IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 IF funds<fee+cap+col THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 INSERT INTO accounts(id,book,currency,kind) VALUES(ca,'velora','SIM:VLR','fund'),(co,'velora','SIM:VLR','fund');
 INSERT INTO bank_applications(id,founder,name,name_key,idem,tariff_version,fee,capital,collateral,capital_account,collateral_account) VALUES(bid,u,n,lower(n),k,v,fee,cap,col,ca,co);
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(jf,'velora','SIM:VLR','bank_application_fee',bid,u),(jc,'velora','SIM:VLR','bank_capital_hold',bid,u),(jd,'velora','SIM:VLR','bank_collateral_hold',bid,u);
 INSERT INTO postings(journal_id,account_id,book,currency,amount) VALUES(jf,src,'velora','SIM:VLR',-fee),(jf,'00000000-0000-4000-8000-000000000005','velora','SIM:VLR',fee),(jc,src,'velora','SIM:VLR',-cap),(jc,ca,'velora','SIM:VLR',cap),(jd,src,'velora','SIM:VLR',-col),(jd,co,'velora','SIM:VLR',col);
 INSERT INTO outbox(id,event_type,payload) VALUES(bid,'bank_application_submitted',jsonb_build_object('application_id',bid));
 RETURN jsonb_build_object('id',bid,'status','under_review','replayed',false);
END $$;
REVOKE ALL ON FUNCTION submit_bank_application(uuid,uuid,text,bigint,uuid,uuid,uuid,uuid,uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION submit_bank_application(uuid,uuid,text,bigint,uuid,uuid,uuid,uuid,uuid,uuid) TO velora_runtime;
CREATE FUNCTION cancel_bank_application(u uuid,bid uuid,jc uuid,jd uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old bank_applications%ROWTYPE; dst uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT * INTO old FROM bank_applications WHERE id=bid AND founder=u;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','application_not_found'); END IF;
 IF old.status='cancelled' THEN RETURN jsonb_build_object('id',bid,'status','cancelled','replayed',true); END IF;
 SELECT id INTO dst FROM accounts WHERE owner_id=u AND kind='deposit' AND book='velora' AND currency='SIM:VLR';
 IF dst IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(jc,'velora','SIM:VLR','bank_capital_release',bid,u),(jd,'velora','SIM:VLR','bank_collateral_release',bid,u);
 INSERT INTO postings(journal_id,account_id,book,currency,amount) VALUES(jc,old.capital_account,'velora','SIM:VLR',-old.capital),(jc,dst,'velora','SIM:VLR',old.capital),(jd,old.collateral_account,'velora','SIM:VLR',-old.collateral),(jd,dst,'velora','SIM:VLR',old.collateral);
 UPDATE bank_applications SET status='cancelled',cancelled_at=now() WHERE id=bid;
 INSERT INTO outbox(id,event_type,payload) VALUES(jc,'bank_application_cancelled',jsonb_build_object('application_id',bid));
 RETURN jsonb_build_object('id',bid,'status','cancelled','replayed',false);
END $$;
REVOKE ALL ON FUNCTION cancel_bank_application(uuid,uuid,uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cancel_bank_application(uuid,uuid,uuid,uuid) TO velora_runtime;
