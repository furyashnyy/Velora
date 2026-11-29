-- v0.5.0: regulated bank activation, bounded daily grants, VLR-only RTGS.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs'));
ALTER TABLE bank_applications DROP CONSTRAINT bank_applications_status_check;
ALTER TABLE bank_applications ADD CONSTRAINT bank_applications_status_check CHECK(status IN ('under_review','cancelled','rejected','active'));
ALTER TABLE bank_applications ADD COLUMN institution_id text UNIQUE REFERENCES institutions(id);
ALTER TABLE bank_applications ADD CONSTRAINT application_activation_link CHECK((status='active')=(institution_id IS NOT NULL));
CREATE TABLE regulator_members(user_id uuid PRIMARY KEY REFERENCES users(id), appointed_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE bank_decisions(application_id uuid PRIMARY KEY REFERENCES bank_applications(id), reviewer uuid NOT NULL REFERENCES users(id), decision text NOT NULL CHECK(decision IN ('approve','reject')), reason text NOT NULL CHECK(char_length(reason) BETWEEN 5 AND 500), decided_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE bank_reserve_accounts(bank_id text PRIMARY KEY REFERENCES institutions(id), asset_id uuid UNIQUE NOT NULL REFERENCES accounts(id), liability_id uuid UNIQUE NOT NULL REFERENCES accounts(id), equity_id uuid UNIQUE REFERENCES accounts(id));
INSERT INTO bank_reserve_accounts VALUES('velora','00000000-0000-4000-8000-000000000003','00000000-0000-4000-8000-000000000002',NULL);
CREATE VIEW bank_reserve_report AS SELECT i.id,i.name,i.currency,(-a.balance)::bigint AS reserve_minor,l.balance AS cb_liability_minor,e.balance AS equity_minor FROM bank_reserve_accounts r JOIN institutions i ON i.id=r.bank_id JOIN account_balances a ON a.id=r.asset_id JOIN account_balances l ON l.id=r.liability_id LEFT JOIN account_balances e ON e.id=r.equity_id;
GRANT SELECT ON regulator_members,bank_decisions,bank_reserve_report TO velora_runtime;
-- Keep the existing cancellation procedure private and guard the expanded state machine.
ALTER FUNCTION cancel_bank_application(uuid,uuid,uuid,uuid) RENAME TO cancel_bank_application_v030;
REVOKE ALL ON FUNCTION cancel_bank_application_v030(uuid,uuid,uuid,uuid) FROM velora_runtime;
CREATE FUNCTION cancel_bank_application(u uuid,bid uuid,jc uuid,jd uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE s text;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT status INTO s FROM bank_applications WHERE id=bid AND founder=u;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','application_not_found'); END IF;
 IF s NOT IN ('under_review','cancelled') THEN RETURN jsonb_build_object('error','application_final'); END IF;
 RETURN cancel_bank_application_v030(u,bid,jc,jd);
END $$;
REVOKE ALL ON FUNCTION cancel_bank_application(uuid,uuid,uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cancel_bank_application(uuid,uuid,uuid,uuid) TO velora_runtime;
-- Private posting helper; only callable from migration-owner domain procedures.
CREATE FUNCTION regulated_pair(b text,c text,e text,corr uuid,u uuid,src uuid,dst uuid,n bigint) RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE j uuid:=gen_random_uuid();
BEGIN
 IF n IS NULL OR n<=0 OR n>1000000000000000 OR src=dst THEN RAISE EXCEPTION 'invalid regulated pair'; END IF;
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(j,b,c,e,corr,u);
 INSERT INTO postings(journal_id,account_id,book,currency,amount) VALUES(j,src,b,c,-n),(j,dst,b,c,n);
END $$;
REVOKE ALL ON FUNCTION regulated_pair(text,text,text,uuid,uuid,uuid,uuid,bigint) FROM PUBLIC;
CREATE FUNCTION decide_bank(u uuid,bid uuid,d text,why text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE a bank_applications%ROWTYPE; old bank_decisions%ROWTYPE; bank text; asset uuid:=gen_random_uuid(); liability uuid:=gen_random_uuid(); equity uuid:=gen_random_uuid(); src uuid; source_reserve uuid:='00000000-0000-4000-8000-000000000003'; cb_reserve uuid:='00000000-0000-4000-8000-000000000002';
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF NOT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=u) THEN RETURN jsonb_build_object('error','forbidden'); END IF;
 IF d IS NULL OR d NOT IN ('approve','reject') OR why IS NULL OR char_length(btrim(why)) NOT BETWEEN 5 AND 500 THEN RETURN jsonb_build_object('error','invalid_decision'); END IF;
 SELECT * INTO a FROM bank_applications WHERE id=bid;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','application_not_found'); END IF;
 IF a.founder=u THEN RETURN jsonb_build_object('error','self_review'); END IF;
 SELECT * INTO old FROM bank_decisions WHERE application_id=bid;
 IF FOUND THEN
  IF old.reviewer=u AND old.decision=d AND old.reason=btrim(why) THEN RETURN jsonb_build_object('id',bid,'status',a.status,'institution_id',a.institution_id,'replayed',true); END IF;
  RETURN jsonb_build_object('error','application_final');
 END IF;
 IF a.status<>'under_review' THEN RETURN jsonb_build_object('error','application_final'); END IF;
 IF (SELECT balance FROM account_balances WHERE id=a.capital_account) IS DISTINCT FROM a.capital OR (SELECT balance FROM account_balances WHERE id=a.collateral_account) IS DISTINCT FROM a.collateral THEN RETURN jsonb_build_object('error','reserve_mismatch'); END IF;
 IF d='reject' THEN
  SELECT id INTO src FROM accounts WHERE owner_id=a.founder AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
  IF src IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
  PERFORM regulated_pair('velora','SIM:VLR','bank_capital_release',bid,u,a.capital_account,src,a.capital);
  PERFORM regulated_pair('velora','SIM:VLR','bank_collateral_release',bid,u,a.collateral_account,src,a.collateral);
  UPDATE bank_applications SET status='rejected' WHERE id=bid;
 ELSE
  IF EXISTS(SELECT 1 FROM institutions WHERE lower(name)=a.name_key) THEN RETURN jsonb_build_object('error','company_name_taken'); END IF;
  IF (SELECT -balance FROM account_balances WHERE id=source_reserve)<a.capital OR (SELECT balance FROM account_balances WHERE id=cb_reserve)<a.capital THEN RETURN jsonb_build_object('error','insufficient_bank_reserves'); END IF;
  bank:='bank-'||bid::text;
  INSERT INTO institutions(id,name,kind,currency) VALUES(bank,a.name,'commercial_bank','SIM:VLR');
  INSERT INTO accounts(id,book,currency,kind) VALUES(asset,bank,'SIM:VLR','reserve_asset'),(liability,'cb-vlr','SIM:VLR','reserve_liability'),(equity,bank,'SIM:VLR','equity');
  INSERT INTO bank_reserve_accounts VALUES(bank,asset,liability,equity);
  -- Three balanced books: extinguish escrow liability, move CB reserves, credit new equity.
  PERFORM regulated_pair('velora','SIM:VLR','bank_activation',bid,u,a.capital_account,source_reserve,a.capital);
  PERFORM regulated_pair('cb-vlr','SIM:VLR','bank_activation',bid,u,cb_reserve,liability,a.capital);
  PERFORM regulated_pair(bank,'SIM:VLR','bank_activation',bid,u,asset,equity,a.capital);
  INSERT INTO institution_licenses(institution_id,kind,status) VALUES(bank,'deposit','active');
  UPDATE bank_applications SET status='active',institution_id=bank WHERE id=bid;
 END IF;
 INSERT INTO bank_decisions(application_id,reviewer,decision,reason) VALUES(bid,u,d,btrim(why));
 INSERT INTO outbox(id,event_type,payload) VALUES(gen_random_uuid(),'bank_decision',jsonb_build_object('application_id',bid,'decision',d,'institution_id',bank));
 RETURN jsonb_build_object('id',bid,'status',CASE WHEN d='approve' THEN 'active' ELSE 'rejected' END,'institution_id',bank,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION decide_bank(uuid,uuid,text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION decide_bank(uuid,uuid,text,text) TO velora_runtime;
-- Progression is funded by an existing, capped genesis fund allocation, not fresh issuance.
INSERT INTO settings VALUES('daily_grant_minor',50000);
INSERT INTO accounts(id,book,currency,kind) VALUES('00000000-0000-4000-8000-000000000006','velora','SIM:VLR','fund');
DO $$ DECLARE n bigint; BEGIN
 SELECT least(balance/10,1000000000) INTO n FROM account_balances WHERE id='00000000-0000-4000-8000-000000000004';
 IF n>0 THEN PERFORM regulated_pair('velora','SIM:VLR','progression_funding',gen_random_uuid(),NULL,'00000000-0000-4000-8000-000000000004','00000000-0000-4000-8000-000000000006',n); END IF;
END $$;
CREATE TABLE daily_grants(user_id uuid NOT NULL REFERENCES users(id), claim_day date NOT NULL, amount bigint NOT NULL CHECK(amount>0), correlation uuid UNIQUE NOT NULL, PRIMARY KEY(user_id,claim_day));
GRANT SELECT ON daily_grants TO velora_runtime;
CREATE FUNCTION claim_daily_grant(u uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE v_day date; existing daily_grants%ROWTYPE; n bigint; dst uuid; corr uuid:=gen_random_uuid(); fund uuid:='00000000-0000-4000-8000-000000000006';
BEGIN
 PERFORM pg_advisory_xact_lock(61001); v_day:=(clock_timestamp() AT TIME ZONE 'UTC')::date;
 SELECT * INTO existing FROM daily_grants WHERE user_id=u AND claim_day=v_day;
 IF FOUND THEN RETURN jsonb_build_object('id',existing.correlation,'amount_minor',existing.amount::text,'day',v_day,'replayed',true); END IF;
 SELECT value INTO n FROM settings WHERE key='daily_grant_minor';
 SELECT id INTO dst FROM accounts WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF dst IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 IF n IS NULL OR (SELECT balance FROM account_balances WHERE id=fund)<n THEN RETURN jsonb_build_object('error','progression_fund_exhausted'); END IF;
 PERFORM regulated_pair('velora','SIM:VLR','daily_grant',corr,u,fund,dst,n);
 INSERT INTO daily_grants VALUES(u,v_day,n,corr);
 INSERT INTO outbox(id,event_type,payload) VALUES(corr,'daily_grant',jsonb_build_object('user_id',u,'day',v_day,'amount_minor',n::text));
 RETURN jsonb_build_object('id',corr,'amount_minor',n::text,'day',v_day,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION claim_daily_grant(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION claim_daily_grant(uuid) TO velora_runtime;
-- Deposit accounts at regulated banks. Other products remain Velora-only.
CREATE FUNCTION open_regulated_account(u uuid,b text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE a uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF NOT EXISTS(SELECT 1 FROM bank_reserve_accounts r JOIN institution_licenses l ON l.institution_id=r.bank_id JOIN institutions i ON i.id=r.bank_id WHERE r.bank_id=b AND l.kind='deposit' AND l.status='active' AND i.currency='SIM:VLR') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT id INTO a FROM accounts WHERE owner_id=u AND book=b AND currency='SIM:VLR' AND kind='deposit';
 IF FOUND THEN RETURN jsonb_build_object('id',a,'bank',b,'replayed',true); END IF;
 a:=gen_random_uuid(); INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(a,b,'SIM:VLR',u,'deposit');
 RETURN jsonb_build_object('id',a,'bank',b,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION open_regulated_account(uuid,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION open_regulated_account(uuid,text) TO velora_runtime;
CREATE TABLE rtgs_transfers(id uuid PRIMARY KEY, actor uuid NOT NULL REFERENCES users(id), idem uuid NOT NULL, from_id uuid NOT NULL REFERENCES accounts(id), to_id uuid NOT NULL REFERENCES accounts(id), amount bigint NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000), created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(actor,idem), CHECK(from_id<>to_id));
GRANT SELECT ON rtgs_transfers TO velora_runtime;
CREATE FUNCTION settle_rtgs(u uuid,k uuid,src uuid,dst uuid,n bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE a account_balances%ROWTYPE; b account_balances%ROWTYPE; ra bank_reserve_accounts%ROWTYPE; rb bank_reserve_accounts%ROWTYPE; old rtgs_transfers%ROWTYPE; corr uuid:=gen_random_uuid();
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF n IS NULL OR n NOT BETWEEN 1 AND 1000000000000 OR src=dst THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 SELECT * INTO old FROM rtgs_transfers WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF old.from_id<>src OR old.to_id<>dst OR old.amount<>n THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status','settled','replayed',true);
 END IF;
 SELECT * INTO a FROM account_balances WHERE id=src AND owner_id=u AND kind='deposit' AND currency='SIM:VLR';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 SELECT * INTO b FROM account_balances WHERE id=dst AND kind='deposit' AND currency='SIM:VLR';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','recipient_unavailable'); END IF;
 IF a.balance<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id=a.book AND kind='deposit' AND status='active') OR NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id=b.book AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT * INTO ra FROM bank_reserve_accounts WHERE bank_id=a.book;
 SELECT * INTO rb FROM bank_reserve_accounts WHERE bank_id=b.book;
 IF ra.bank_id IS NULL OR rb.bank_id IS NULL THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 IF a.book=b.book THEN
  PERFORM regulated_pair(a.book,'SIM:VLR','rtgs',corr,u,src,dst,n);
 ELSE
  IF (SELECT -balance FROM account_balances WHERE id=ra.asset_id)<n OR (SELECT balance FROM account_balances WHERE id=ra.liability_id)<n THEN RETURN jsonb_build_object('error','insufficient_bank_reserves'); END IF;
  PERFORM regulated_pair(a.book,'SIM:VLR','rtgs',corr,u,src,ra.asset_id,n);
  PERFORM regulated_pair('cb-vlr','SIM:VLR','rtgs',corr,u,ra.liability_id,rb.liability_id,n);
  PERFORM regulated_pair(b.book,'SIM:VLR','rtgs',corr,u,rb.asset_id,dst,n);
 END IF;
 INSERT INTO rtgs_transfers VALUES(corr,u,k,src,dst,n,now());
 INSERT INTO outbox(id,event_type,payload) VALUES(corr,'rtgs_settled',jsonb_build_object('transfer_id',corr));
 RETURN jsonb_build_object('id',corr,'status','settled','replayed',false);
END $$;
REVOKE ALL ON FUNCTION settle_rtgs(uuid,uuid,uuid,uuid,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION settle_rtgs(uuid,uuid,uuid,uuid,bigint) TO velora_runtime;
CREATE FUNCTION check_linked_reserve() RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r record;
BEGIN
 FOR r IN SELECT m.bank_id,a.balance AS asset,l.balance AS liability FROM bank_reserve_accounts m JOIN account_balances a ON a.id=m.asset_id JOIN account_balances l ON l.id=m.liability_id WHERE NEW.account_id IN (m.asset_id,m.liability_id) LOOP
  IF r.asset>0 OR r.liability<0 OR r.asset::numeric+r.liability::numeric<>0 THEN RAISE EXCEPTION 'reserve reconciliation failed'; END IF;
 END LOOP;
 RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER linked_reserve_integrity AFTER INSERT ON postings DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_linked_reserve();
GRANT SELECT ON bank_reserve_accounts TO velora_runtime;
