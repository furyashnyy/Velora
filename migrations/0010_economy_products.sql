-- v0.7: fixed-term VLR deposits, capped credit, funded employment and NPC shop.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade','savings_funding','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','job_hold','job_pay','job_release','shop_purchase'));
ALTER TABLE accounts DROP CONSTRAINT accounts_kind_check;
ALTER TABLE accounts ADD CONSTRAINT accounts_kind_check CHECK(kind IN ('deposit','fund','reserve_asset','reserve_liability','equity','loan_asset'));
ALTER TABLE institution_licenses DROP CONSTRAINT institution_licenses_kind_check;
ALTER TABLE institution_licenses ADD CONSTRAINT institution_licenses_kind_check CHECK(kind IN ('deposit','card_issuance','acquiring','lending'));
INSERT INTO institution_licenses(institution_id,kind,status) VALUES('velora','lending','active');
CREATE TABLE retail_terms (
 id text PRIMARY KEY, version bigint NOT NULL CHECK(version>0), kind text NOT NULL CHECK(kind IN ('saving','loan')),
 label text NOT NULL, days integer NOT NULL CHECK(days BETWEEN 1 AND 365), rate_bps integer NOT NULL CHECK(rate_bps BETWEEN 0 AND 10000),
 min_minor bigint NOT NULL CHECK(min_minor>0), max_minor bigint NOT NULL CHECK(max_minor BETWEEN min_minor AND 1000000000), active boolean NOT NULL DEFAULT true
);
INSERT INTO retail_terms(id,version,kind,label,days,rate_bps,min_minor,max_minor) VALUES
 ('save-30',1,'saving','Вклад на 30 дней',30,400,10000,10000000),
 ('save-90',1,'saving','Вклад на 90 дней',90,600,10000,10000000),
 ('loan-30',1,'loan','Кредит на 30 дней',30,1200,10000,100000);
INSERT INTO settings VALUES ('loan_total_cap_minor',100000000),('loan_reserve_floor_bps',8000);
-- A dedicated interest budget receives a finite allocation from the existing genesis fund.
INSERT INTO accounts(id,book,currency,kind) VALUES
 ('00000000-0000-4000-8000-000000000007','velora','SIM:VLR','fund'),
 ('00000000-0000-4000-8000-000000000008','velora','SIM:VLR','fund');
DO $$ DECLARE n bigint; BEGIN
 SELECT least(balance/100,10000000) INTO n FROM account_balances WHERE id='00000000-0000-4000-8000-000000000004';
 IF n>0 THEN PERFORM regulated_pair('velora','SIM:VLR','savings_funding',gen_random_uuid(),NULL,'00000000-0000-4000-8000-000000000004','00000000-0000-4000-8000-000000000007',n); END IF;
END $$;
CREATE TABLE retail_contracts (
 id uuid PRIMARY KEY, actor uuid NOT NULL REFERENCES users(id), idem uuid NOT NULL, term_id text NOT NULL REFERENCES retail_terms(id), term_version bigint NOT NULL,
 kind text NOT NULL CHECK(kind IN ('saving','loan')), principal bigint NOT NULL CHECK(principal>0), interest bigint NOT NULL CHECK(interest>=0),
 principal_left bigint NOT NULL CHECK(principal_left BETWEEN 0 AND principal), interest_left bigint NOT NULL CHECK(interest_left BETWEEN 0 AND interest),
 rate_bps integer NOT NULL, days integer NOT NULL, source uuid NOT NULL REFERENCES accounts(id), position uuid UNIQUE NOT NULL REFERENCES accounts(id), interest_hold uuid UNIQUE REFERENCES accounts(id),
 status text NOT NULL CHECK(status IN ('active','matured','early_closed','repaid')), opened_at timestamptz NOT NULL, due_at timestamptz NOT NULL, closed_at timestamptz,
 UNIQUE(actor,idem), CHECK(due_at>opened_at), CHECK((kind='saving')=(interest_hold IS NOT NULL)), CHECK((status='active')=(closed_at IS NULL))
);
CREATE INDEX retail_due ON retail_contracts(due_at) WHERE kind='saving' AND status='active';
CREATE UNIQUE INDEX one_active_loan ON retail_contracts(actor) WHERE kind='loan' AND status='active';
CREATE TABLE loan_payments(id uuid PRIMARY KEY, actor uuid NOT NULL REFERENCES users(id), idem uuid NOT NULL, contract_id uuid NOT NULL REFERENCES retail_contracts(id), amount bigint NOT NULL CHECK(amount>0), principal bigint NOT NULL CHECK(principal>=0), interest bigint NOT NULL CHECK(interest>=0), created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(actor,idem), CHECK(amount=principal+interest));
CREATE FUNCTION retail_open(u uuid,k uuid,t text,v bigint,n bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r retail_terms%ROWTYPE; old retail_contracts%ROWTYPE; cid uuid:=gen_random_uuid(); pos uuid:=gen_random_uuid(); ih uuid; src uuid; bal bigint; earned bigint; ts timestamptz; total numeric; reserves numeric; budget uuid:='00000000-0000-4000-8000-000000000007';
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR t IS NULL OR v IS NULL OR n IS NULL OR n<=0 THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 SELECT * INTO old FROM retail_contracts WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF (old.term_id,old.term_version,old.principal) IS DISTINCT FROM (t,v,n) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status',old.status,'replayed',true);
 END IF;
 SELECT * INTO r FROM retail_terms WHERE id=t AND active;
 IF NOT FOUND OR r.version<>v THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
 IF n NOT BETWEEN r.min_minor AND r.max_minor THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind=CASE WHEN r.kind='loan' THEN 'lending' ELSE 'deposit' END AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT id,balance INTO src,bal FROM account_balances WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 earned:=floor(n::numeric*r.rate_bps*r.days/3650000)::bigint; ts:=clock_timestamp();
 IF r.kind='saving' THEN
  IF (SELECT count(*) FROM retail_contracts WHERE actor=u AND kind='saving' AND status='active')>=10 THEN RETURN jsonb_build_object('error','product_limit'); END IF;
  IF bal<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
  IF (SELECT balance FROM account_balances WHERE id=budget)<earned THEN RETURN jsonb_build_object('error','interest_budget_exhausted'); END IF;
  ih:=gen_random_uuid(); INSERT INTO accounts(id,book,currency,kind) VALUES(pos,'velora','SIM:VLR','fund'),(ih,'velora','SIM:VLR','fund');
  PERFORM regulated_pair('velora','SIM:VLR','savings_open',cid,u,src,pos,n);
  IF earned>0 THEN PERFORM regulated_pair('velora','SIM:VLR','savings_interest_hold',cid,u,budget,ih,earned); END IF;
 ELSE
  IF EXISTS(SELECT 1 FROM retail_contracts WHERE actor=u AND kind='loan' AND status='active') THEN RETURN jsonb_build_object('error','product_limit'); END IF;
  -- Conservative launch limits: all VLR deposit/fund liabilities, current central reserve asset, principal cap.
  SELECT COALESCE(sum(principal_left),0) INTO total FROM retail_contracts WHERE kind='loan' AND status='active';
  IF total+n>(SELECT value FROM settings WHERE key='loan_total_cap_minor') THEN RETURN jsonb_build_object('error','credit_limit'); END IF;
  SELECT COALESCE(sum(balance),0) INTO total FROM account_balances WHERE book='velora' AND currency='SIM:VLR' AND kind IN ('deposit','fund');
  SELECT -balance INTO reserves FROM account_balances WHERE id='00000000-0000-4000-8000-000000000003';
  IF reserves*10000<(total+n)*(SELECT value FROM settings WHERE key='loan_reserve_floor_bps') THEN RETURN jsonb_build_object('error','credit_limit'); END IF;
  INSERT INTO accounts(id,book,currency,kind) VALUES(pos,'velora','SIM:VLR','loan_asset');
  PERFORM regulated_pair('velora','SIM:VLR','loan_issue',cid,u,pos,src,n);
 END IF;
 INSERT INTO retail_contracts(id,actor,idem,term_id,term_version,kind,principal,interest,principal_left,interest_left,rate_bps,days,source,position,interest_hold,status,opened_at,due_at)
 VALUES(cid,u,k,t,v,r.kind,n,earned,n,earned,r.rate_bps,r.days,src,pos,ih,'active',ts,ts+make_interval(secs=>r.days*86400));
 INSERT INTO outbox(id,event_type,payload) VALUES(cid,'retail_open',jsonb_build_object('id',cid,'kind',r.kind,'actor',u));
 RETURN jsonb_build_object('id',cid,'status','active','replayed',false);
END $$;
-- Private settlement helper; only callable from owner-defined functions under the shared lock.
CREATE FUNCTION finish_saving(r retail_contracts, mature boolean) RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE corr uuid:=gen_random_uuid(); budget uuid:='00000000-0000-4000-8000-000000000007';
BEGIN
 PERFORM regulated_pair('velora','SIM:VLR','savings_close',corr,r.actor,r.position,r.source,r.principal);
 IF r.interest>0 THEN PERFORM regulated_pair('velora','SIM:VLR',CASE WHEN mature THEN 'savings_interest' ELSE 'savings_interest_release' END,corr,r.actor,r.interest_hold,CASE WHEN mature THEN r.source ELSE budget END,r.interest); END IF;
 UPDATE retail_contracts SET status=CASE WHEN mature THEN 'matured' ELSE 'early_closed' END,principal_left=0,interest_left=0,closed_at=clock_timestamp() WHERE id=r.id;
 INSERT INTO outbox(id,event_type,payload) VALUES(corr,'saving_closed',jsonb_build_object('id',r.id,'matured',mature));
END $$;
REVOKE ALL ON FUNCTION finish_saving(retail_contracts,boolean) FROM PUBLIC;
CREATE FUNCTION close_saving(u uuid,c uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r retail_contracts%ROWTYPE; mature boolean;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT * INTO r FROM retail_contracts WHERE id=c AND actor=u AND kind='saving';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','contract_not_found'); END IF;
 IF r.status<>'active' THEN RETURN jsonb_build_object('id',c,'status',r.status,'replayed',true); END IF;
 mature:=clock_timestamp()>=r.due_at; PERFORM finish_saving(r,mature);
 RETURN jsonb_build_object('id',c,'status',CASE WHEN mature THEN 'matured' ELSE 'early_closed' END,'replayed',false);
END $$;
CREATE FUNCTION mature_savings() RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r retail_contracts%ROWTYPE; n integer:=0;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 FOR r IN SELECT * FROM retail_contracts WHERE kind='saving' AND status='active' AND due_at<=clock_timestamp() ORDER BY due_at,id LIMIT 50 LOOP
  PERFORM finish_saving(r,true);n:=n+1;
 END LOOP; RETURN n;
END $$;
CREATE FUNCTION repay_loan(u uuid,k uuid,c uuid,n bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r retail_contracts%ROWTYPE; old loan_payments%ROWTYPE; iid uuid:=gen_random_uuid(); i bigint; p bigint; budget uuid:='00000000-0000-4000-8000-000000000007';
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR n IS NULL OR n<=0 THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 SELECT * INTO old FROM loan_payments WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF (old.contract_id,old.amount) IS DISTINCT FROM (c,n) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'replayed',true);
 END IF;
 SELECT * INTO r FROM retail_contracts WHERE id=c AND actor=u AND kind='loan';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','contract_not_found'); END IF;
 IF r.status<>'active' THEN RETURN jsonb_build_object('error','contract_final'); END IF;
 IF n>r.principal_left+r.interest_left THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 IF (SELECT balance FROM account_balances WHERE id=r.source)<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 i:=least(n,r.interest_left);p:=n-i;
 IF i>0 THEN PERFORM regulated_pair('velora','SIM:VLR','loan_interest',iid,u,r.source,budget,i); END IF;
 IF p>0 THEN PERFORM regulated_pair('velora','SIM:VLR','loan_principal',iid,u,r.source,r.position,p); END IF;
 UPDATE retail_contracts SET principal_left=principal_left-p,interest_left=interest_left-i,status=CASE WHEN principal_left+interest_left=n THEN 'repaid' ELSE 'active' END,closed_at=CASE WHEN principal_left+interest_left=n THEN clock_timestamp() ELSE NULL END WHERE id=c;
 INSERT INTO loan_payments(id,actor,idem,contract_id,amount,principal,interest) VALUES(iid,u,k,c,n,p,i);
 INSERT INTO outbox(id,event_type,payload) VALUES(iid,'loan_repayment',jsonb_build_object('id',c,'amount_minor',n::text));
 RETURN jsonb_build_object('id',iid,'replayed',false);
END $$;
GRANT SELECT ON retail_terms,retail_contracts,loan_payments TO velora_runtime;
REVOKE ALL ON FUNCTION retail_open(uuid,uuid,text,bigint,bigint),close_saving(uuid,uuid),mature_savings(),repay_loan(uuid,uuid,uuid,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION retail_open(uuid,uuid,text,bigint,bigint),close_saving(uuid,uuid),mature_savings(),repay_loan(uuid,uuid,uuid,bigint) TO velora_runtime;
-- A finite NPC store catalog; prices derived from internal VLR purchasing-power benchmarks.
CREATE TABLE shop_products(id text PRIMARY KEY,label text NOT NULL,price bigint NOT NULL CHECK(price BETWEEN 1 AND 1000000000),version bigint NOT NULL CHECK(version>0),stock bigint NOT NULL CHECK(stock>=0));
INSERT INTO shop_products SELECT id,label,amount_minor,1,10000 FROM price_benchmarks WHERE currency='SIM:VLR';
CREATE TABLE shop_purchases(id uuid PRIMARY KEY, actor uuid NOT NULL REFERENCES users(id),idem uuid NOT NULL, product text NOT NULL REFERENCES shop_products(id),product_label text NOT NULL,version bigint NOT NULL,quantity integer NOT NULL CHECK(quantity BETWEEN 1 AND 100),unit_price bigint NOT NULL CHECK(unit_price>0),created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(actor,idem));
CREATE FUNCTION shop_buy(u uuid,k uuid,p text,v bigint,q integer) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old shop_purchases%ROWTYPE; r shop_products%ROWTYPE; src uuid; bal bigint; n bigint; cid uuid:=gen_random_uuid();
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR q IS NULL OR q NOT BETWEEN 1 AND 100 THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 SELECT * INTO old FROM shop_purchases WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF (old.product,old.version,old.quantity) IS DISTINCT FROM (p,v,q) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'replayed',true);
 END IF;
 SELECT * INTO r FROM shop_products WHERE id=p;
 IF NOT FOUND OR r.version IS DISTINCT FROM v THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
 IF r.stock<q THEN RETURN jsonb_build_object('error','out_of_stock'); END IF;
 SELECT id,balance INTO src,bal FROM account_balances WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 n:=q*r.price; IF bal<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 PERFORM regulated_pair('velora','SIM:VLR','shop_purchase',cid,u,src,'00000000-0000-4000-8000-000000000008',n);
 UPDATE shop_products SET stock=stock-q WHERE id=p;
 INSERT INTO shop_purchases(id,actor,idem,product,product_label,version,quantity,unit_price) VALUES(cid,u,k,p,r.label,v,q,r.price);
 INSERT INTO outbox(id,event_type,payload) VALUES(cid,'shop_purchase',jsonb_build_object('id',cid,'product',p,'quantity',q));
 RETURN jsonb_build_object('id',cid,'replayed',false);
END $$;
-- Company-funded one-off jobs. No self-employment rewards or system-minted wages.
CREATE TABLE job_contracts(id uuid PRIMARY KEY,company uuid NOT NULL REFERENCES companies(id),employer uuid NOT NULL REFERENCES users(id),idem uuid NOT NULL,title text NOT NULL CHECK(char_length(title) BETWEEN 3 AND 100),description text NOT NULL CHECK(char_length(description) BETWEEN 3 AND 500),reward bigint NOT NULL CHECK(reward BETWEEN 100 AND 100000000),hold uuid UNIQUE NOT NULL REFERENCES accounts(id),worker uuid REFERENCES users(id),status text NOT NULL CHECK(status IN ('open','accepted','submitted','paid','cancelled','expired')),created_at timestamptz NOT NULL DEFAULT now(),expires_at timestamptz NOT NULL,closed_at timestamptz,UNIQUE(employer,idem),CHECK(worker IS DISTINCT FROM employer),CHECK(status NOT IN ('accepted','submitted','paid') OR worker IS NOT NULL));
CREATE TABLE job_events(id uuid PRIMARY KEY DEFAULT gen_random_uuid(),job_id uuid NOT NULL REFERENCES job_contracts(id),actor uuid REFERENCES users(id),status text NOT NULL CHECK(status IN ('open','accepted','submitted','paid','cancelled','expired')),created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX jobs_open ON job_contracts(created_at DESC) WHERE status='open';
CREATE INDEX jobs_due ON job_contracts(expires_at) WHERE status IN ('open','accepted');
CREATE FUNCTION job_create(u uuid,k uuid,c uuid,t text,d text,n bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old job_contracts%ROWTYPE; src uuid; h uuid:=gen_random_uuid(); cid uuid:=gen_random_uuid();
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR t IS NULL OR d IS NULL OR char_length(btrim(t)) NOT BETWEEN 3 AND 100 OR char_length(btrim(d)) NOT BETWEEN 3 AND 500 OR n IS NULL OR n NOT BETWEEN 100 AND 100000000 THEN RETURN jsonb_build_object('error','invalid_job'); END IF;
 SELECT * INTO old FROM job_contracts WHERE employer=u AND idem=k;
 IF FOUND THEN
  IF (old.company,old.title,old.description,old.reward) IS DISTINCT FROM (c,btrim(t),btrim(d),n) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status',old.status,'replayed',true);
 END IF;
 SELECT account_id INTO src FROM companies WHERE id=c AND founder=u;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','company_not_found'); END IF;
 IF (SELECT count(*) FROM job_contracts WHERE employer=u AND status IN ('open','accepted','submitted'))>=20 THEN RETURN jsonb_build_object('error','product_limit'); END IF;
 IF (SELECT balance FROM account_balances WHERE id=src)<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 INSERT INTO accounts(id,book,currency,kind) VALUES(h,'velora','SIM:VLR','fund');
 PERFORM regulated_pair('velora','SIM:VLR','job_hold',cid,u,src,h,n);
 INSERT INTO job_contracts(id,company,employer,idem,title,description,reward,hold,status,expires_at) VALUES(cid,c,u,k,btrim(t),btrim(d),n,h,'open',clock_timestamp()+interval '7 days');
 INSERT INTO job_events(job_id,actor,status) VALUES(cid,u,'open');
 INSERT INTO outbox(id,event_type,payload) VALUES(cid,'job_created',jsonb_build_object('id',cid,'company',c));
 RETURN jsonb_build_object('id',cid,'status','open','replayed',false);
END $$;
CREATE FUNCTION job_finish(r job_contracts,s text,u uuid) RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE dst uuid; corr uuid:=gen_random_uuid();
BEGIN
 IF s='paid' THEN SELECT id INTO dst FROM accounts WHERE owner_id=r.worker AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 ELSE SELECT account_id INTO dst FROM companies WHERE id=r.company; END IF;
 PERFORM regulated_pair('velora','SIM:VLR',CASE WHEN s='paid' THEN 'job_pay' ELSE 'job_release' END,corr,u,r.hold,dst,r.reward);
 UPDATE job_contracts SET status=s,closed_at=clock_timestamp() WHERE id=r.id;
 INSERT INTO job_events(job_id,actor,status) VALUES(r.id,u,s);
 INSERT INTO outbox(id,event_type,payload) VALUES(corr,'job_closed',jsonb_build_object('id',r.id,'status',s));
END $$;
REVOKE ALL ON FUNCTION job_finish(job_contracts,text,uuid) FROM PUBLIC;
CREATE FUNCTION job_transition(u uuid,c uuid,a text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r job_contracts%ROWTYPE; s text;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR a IS NULL OR a NOT IN ('accept','submit','approve','cancel','withdraw') THEN RETURN jsonb_build_object('error','invalid_job'); END IF;
 SELECT * INTO r FROM job_contracts WHERE id=c;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','job_not_found'); END IF;
 IF a='accept' THEN
  IF r.worker=u AND r.status IN ('accepted','submitted','paid') THEN RETURN jsonb_build_object('id',c,'status',r.status,'replayed',true); END IF;
  IF r.employer=u OR r.status<>'open' OR r.expires_at<=clock_timestamp() THEN RETURN jsonb_build_object('error','job_unavailable'); END IF;
  IF NOT EXISTS(SELECT 1 FROM accounts WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit') THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
  IF (SELECT count(*) FROM job_contracts WHERE worker=u AND status IN ('accepted','submitted'))>=10 THEN RETURN jsonb_build_object('error','product_limit'); END IF;
  UPDATE job_contracts SET worker=u,status='accepted' WHERE id=c;s:='accepted';
 ELSIF a='submit' THEN
  IF r.worker IS DISTINCT FROM u THEN RETURN jsonb_build_object('error','job_not_found'); END IF;
  IF r.status IN ('submitted','paid') THEN RETURN jsonb_build_object('id',c,'status',r.status,'replayed',true); END IF;
  IF r.status<>'accepted' OR r.expires_at<=clock_timestamp() THEN RETURN jsonb_build_object('error','job_unavailable'); END IF;
  UPDATE job_contracts SET status='submitted' WHERE id=c;s:='submitted';
 ELSIF a='approve' THEN
  IF r.employer<>u THEN RETURN jsonb_build_object('error','job_not_found'); END IF;
  IF r.status='paid' THEN RETURN jsonb_build_object('id',c,'status','paid','replayed',true); END IF;
  IF r.status<>'submitted' THEN RETURN jsonb_build_object('error','job_unavailable'); END IF;
  PERFORM job_finish(r,'paid',u);s:='paid';
 ELSE
  IF (a='cancel' AND r.employer<>u) OR (a='withdraw' AND r.worker IS DISTINCT FROM u) THEN RETURN jsonb_build_object('error','job_not_found'); END IF;
  IF r.status='cancelled' THEN RETURN jsonb_build_object('id',c,'status','cancelled','replayed',true); END IF;
  IF (a='cancel' AND r.status<>'open') OR (a='withdraw' AND r.status<>'accepted') THEN RETURN jsonb_build_object('error','job_unavailable'); END IF;
  PERFORM job_finish(r,'cancelled',u);s:='cancelled';
 END IF;
 IF s IN ('accepted','submitted') THEN INSERT INTO job_events(job_id,actor,status) VALUES(c,u,s); END IF;
 RETURN jsonb_build_object('id',c,'status',s,'replayed',false);
END $$;
CREATE FUNCTION expire_jobs() RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r job_contracts%ROWTYPE; n integer:=0;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 FOR r IN SELECT * FROM job_contracts WHERE (status IN ('open','accepted') AND expires_at<=clock_timestamp()) OR (status='submitted' AND expires_at+interval '7 days'<=clock_timestamp()) ORDER BY expires_at,id LIMIT 50 LOOP
  -- A submitted job is automatically paid after the published review deadline; otherwise release.
  PERFORM job_finish(r,CASE WHEN r.status='submitted' THEN 'paid' ELSE 'expired' END,NULL);n:=n+1;
 END LOOP;RETURN n;
END $$;
GRANT SELECT ON shop_products,shop_purchases,job_contracts,job_events TO velora_runtime;
REVOKE ALL ON FUNCTION shop_buy(uuid,uuid,text,bigint,integer),job_create(uuid,uuid,uuid,text,text,bigint),job_transition(uuid,uuid,text),expire_jobs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION shop_buy(uuid,uuid,text,bigint,integer),job_create(uuid,uuid,uuid,text,text,bigint),job_transition(uuid,uuid,text),expire_jobs() TO velora_runtime;
