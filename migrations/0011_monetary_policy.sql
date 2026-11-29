-- v0.8: scoped central-bank governance and a dedicated monetary facility.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade','savings_funding','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','job_hold','job_pay','job_release','shop_purchase','cb_issue','cb_withdraw'));
CREATE UNIQUE INDEX one_cb_per_currency ON institutions(currency) WHERE kind='central_bank';
CREATE TABLE cb_policy (
 cb text PRIMARY KEY REFERENCES institutions(id), version bigint NOT NULL DEFAULT 1 CHECK(version>0),
 key_bps integer NOT NULL CHECK(key_bps BETWEEN 0 AND 10000),
 deposit_bps integer NOT NULL CHECK(deposit_bps BETWEEN 0 AND key_bps),
 lending_bps integer NOT NULL CHECK(lending_bps BETWEEN key_bps AND 10000),
 reserve_bps integer NOT NULL CHECK(reserve_bps BETWEEN 0 AND 10000),
 daily_issue_cap bigint NOT NULL CHECK(daily_issue_cap BETWEEN 1 AND 1000000000),
 updated_at timestamptz NOT NULL DEFAULT now()
);
INSERT INTO cb_policy(cb,key_bps,deposit_bps,lending_bps,reserve_bps,daily_issue_cap)
 SELECT id,500,300,700,1000,5000000 FROM institutions WHERE kind='central_bank';
CREATE TABLE cb_members (cb text REFERENCES cb_policy(cb), user_id uuid REFERENCES users(id), role text NOT NULL CHECK(role IN ('proposer','reviewer')), PRIMARY KEY(cb,user_id,role));
CREATE TABLE cb_facilities (
 cb text PRIMARY KEY REFERENCES cb_policy(cb), equity uuid UNIQUE NOT NULL REFERENCES accounts(id),
 asset uuid UNIQUE NOT NULL REFERENCES accounts(id), liability uuid UNIQUE NOT NULL REFERENCES accounts(id),
 fund uuid UNIQUE NOT NULL REFERENCES accounts(id)
);
-- Facility is segregated from the grant fund, market maker and retail budget. It begins at zero.
DO $$ DECLARE r record; a uuid; l uuid; e uuid; f uuid;
BEGIN
 FOR r IN SELECT p.cb,i.currency FROM cb_policy p JOIN institutions i ON i.id=p.cb LOOP
  SELECT id INTO STRICT e FROM accounts WHERE book=r.cb AND currency=r.currency AND kind='equity';
  IF r.currency='SIM:VLR' THEN
   SELECT asset_id,liability_id INTO STRICT a,l FROM bank_reserve_accounts WHERE bank_id='velora';
  ELSE
   SELECT asset,liability INTO STRICT a,l FROM fx_reserves WHERE currency=r.currency;
  END IF;
  f:=gen_random_uuid(); INSERT INTO accounts(id,book,currency,kind) VALUES(f,'velora',r.currency,'fund');
  INSERT INTO cb_facilities VALUES(r.cb,e,a,l,f);
 END LOOP;
END $$;
CREATE TABLE cb_proposals (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), cb text NOT NULL REFERENCES cb_policy(cb),
 proposer uuid NOT NULL REFERENCES users(id), idem uuid NOT NULL, kind text NOT NULL CHECK(kind IN ('policy','issue','withdraw')),
 expected_version bigint NOT NULL CHECK(expected_version>0),
 key_bps integer, deposit_bps integer, lending_bps integer, reserve_bps integer, amount bigint,
 reason text NOT NULL CHECK(char_length(reason) BETWEEN 5 AND 500),
 status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','approved','rejected')),
 reviewer uuid REFERENCES users(id), decision_reason text, decided_at timestamptz,
 created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(proposer,idem),
 CHECK((kind='policy' AND amount IS NULL AND key_bps IS NOT NULL AND deposit_bps IS NOT NULL AND lending_bps IS NOT NULL AND reserve_bps IS NOT NULL AND key_bps BETWEEN 0 AND 10000 AND deposit_bps BETWEEN 0 AND key_bps AND lending_bps BETWEEN key_bps AND 10000 AND reserve_bps BETWEEN 0 AND 10000) OR
 (kind IN ('issue','withdraw') AND amount IS NOT NULL AND amount BETWEEN 1 AND 5000000 AND key_bps IS NULL AND deposit_bps IS NULL AND lending_bps IS NULL AND reserve_bps IS NULL)),
 CHECK((status='pending' AND reviewer IS NULL AND decided_at IS NULL AND decision_reason IS NULL) OR
 (status<>'pending' AND reviewer IS NOT NULL AND reviewer<>proposer AND decided_at IS NOT NULL AND decision_reason IS NOT NULL AND char_length(decision_reason) BETWEEN 5 AND 500))
);
CREATE INDEX cb_proposal_queue ON cb_proposals(cb,created_at) WHERE status='pending';
CREATE INDEX cb_proposal_decisions ON cb_proposals(cb,decided_at) WHERE status='approved';
CREATE TABLE cb_policy_history (
 cb text REFERENCES cb_policy(cb), version bigint NOT NULL, key_bps integer NOT NULL, deposit_bps integer NOT NULL,
 lending_bps integer NOT NULL,reserve_bps integer NOT NULL, effective_at timestamptz NOT NULL, proposal uuid UNIQUE REFERENCES cb_proposals(id), PRIMARY KEY(cb,version)
);
INSERT INTO cb_policy_history SELECT cb,version,key_bps,deposit_bps,lending_bps,reserve_bps,updated_at,NULL FROM cb_policy;
CREATE TRIGGER immutable_cb_policy_history BEFORE UPDATE OR DELETE ON cb_policy_history FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
-- Expose only aggregates; balances are read from the ledger, not incremented counters.
CREATE VIEW cb_summary AS
 SELECT p.cb,i.name,i.currency,p.version,p.key_bps,p.deposit_bps,p.lending_bps,p.reserve_bps,p.daily_issue_cap::text AS daily_issue_cap_minor,p.updated_at,
 (SELECT coalesce(sum(b.balance),0)::text FROM account_balances b WHERE b.book=p.cb AND b.currency=i.currency AND b.kind='reserve_liability') AS monetary_base_minor,
 (SELECT CASE WHEN count(DISTINCT b.owner_id)>=5 THEN coalesce(sum(b.balance),0)::text ELSE NULL END FROM account_balances b WHERE b.currency=i.currency AND b.kind='deposit') AS demand_deposits_minor,
 (SELECT coalesce(sum(b.balance),0)::text FROM account_balances b WHERE b.id=f.fund) AS facility_minor,
 (SELECT coalesce(sum(x.amount),0)::text FROM cb_proposals x WHERE x.cb=p.cb AND x.kind='issue' AND x.status='approved') AS issued_minor,
 (SELECT coalesce(sum(x.amount),0)::text FROM cb_proposals x WHERE x.cb=p.cb AND x.kind='withdraw' AND x.status='approved') AS withdrawn_minor,
 (SELECT coalesce(sum(x.amount),0)::text FROM cb_proposals x WHERE x.cb=p.cb AND x.kind='issue' AND x.status='approved' AND x.decided_at >= (date_trunc('day',now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')) AS issued_today_minor
 FROM cb_policy p JOIN institutions i ON i.id=p.cb JOIN cb_facilities f ON f.cb=p.cb;
CREATE VIEW cb_public_history AS SELECT cb,version,key_bps,deposit_bps,lending_bps,reserve_bps,effective_at FROM cb_policy_history;
-- Demand deposits only; not a full prudential liquidity or reserve requirement calculation.
CREATE VIEW cb_bank_monitor AS
 WITH links AS (
  SELECT r.bank_id AS bank,r.asset_id AS asset,r.liability_id AS liability FROM bank_reserve_accounts r
  UNION ALL SELECT 'velora',r.asset,r.liability FROM fx_reserves r
 ), positions AS (
  SELECT l.bank,i.name,a.currency,ca.book AS cb,(-a.balance)::numeric AS reserve_minor,ca.balance::numeric AS liability_minor,
   (SELECT CASE WHEN count(DISTINCT b.owner_id)>=5 THEN coalesce(sum(b.balance),0) ELSE NULL END FROM account_balances b WHERE b.book=l.bank AND b.currency=a.currency AND b.kind='deposit') AS demand_minor
  FROM links l JOIN account_balances a ON a.id=l.asset JOIN account_balances ca ON ca.id=l.liability JOIN institutions i ON i.id=l.bank
 ) SELECT s.cb,s.bank,s.name,s.currency,s.reserve_minor::text AS reserve_minor,s.liability_minor::text AS liability_minor,s.demand_minor::text AS demand_minor,
 ceil(s.demand_minor*p.reserve_bps/10000)::text AS indicative_requirement_minor,
 (s.reserve_minor>=ceil(s.demand_minor*p.reserve_bps/10000)) AS meets_indicative_requirement,
 (s.reserve_minor=s.liability_minor AND s.reserve_minor>=0) AS reconciled
 FROM positions s JOIN cb_policy p ON p.cb=s.cb;
CREATE FUNCTION cb_submit(u uuid,k uuid,bank text,typ text,v bigint,rk integer,rd integer,rl integer,rr integer,n bigint,why text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old cb_proposals%ROWTYPE; p cb_policy%ROWTYPE; pid uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF NOT EXISTS(SELECT 1 FROM cb_members WHERE cb=bank AND user_id=u AND role='proposer') THEN RETURN jsonb_build_object('error','forbidden'); END IF;
 IF k IS NULL OR v IS NULL OR v<1 OR why IS NULL OR char_length(btrim(why)) NOT BETWEEN 5 AND 500 OR typ IS NULL OR typ NOT IN ('policy','issue','withdraw') THEN RETURN jsonb_build_object('error','invalid_cb_proposal'); END IF;
 IF typ='policy' THEN
  IF n IS NOT NULL OR rk IS NULL OR rd IS NULL OR rl IS NULL OR rr IS NULL OR rk NOT BETWEEN 0 AND 10000 OR rd NOT BETWEEN 0 AND rk OR rl NOT BETWEEN rk AND 10000 OR rr NOT BETWEEN 0 AND 10000 THEN RETURN jsonb_build_object('error','invalid_cb_proposal'); END IF;
 ELSE
  IF n IS NULL OR n NOT BETWEEN 1 AND 5000000 OR rk IS NOT NULL OR rd IS NOT NULL OR rl IS NOT NULL OR rr IS NOT NULL THEN RETURN jsonb_build_object('error','invalid_cb_proposal'); END IF;
 END IF;
 SELECT * INTO old FROM cb_proposals WHERE proposer=u AND idem=k;
 IF FOUND THEN
  IF ROW(old.cb,old.kind,old.expected_version,old.key_bps,old.deposit_bps,old.lending_bps,old.reserve_bps,old.amount,old.reason) IS DISTINCT FROM ROW(bank,typ,v,rk,rd,rl,rr,n,btrim(why)) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status',old.status,'replayed',true);
 END IF;
 SELECT * INTO STRICT p FROM cb_policy WHERE cb=bank;
 IF p.version<>v THEN RETURN jsonb_build_object('error','policy_changed'); END IF;
 IF (SELECT count(*) FROM cb_proposals WHERE cb=bank AND proposer=u AND status='pending')>=20 THEN RETURN jsonb_build_object('error','proposal_limit'); END IF;
 INSERT INTO cb_proposals(cb,proposer,idem,kind,expected_version,key_bps,deposit_bps,lending_bps,reserve_bps,amount,reason)
 VALUES(bank,u,k,typ,v,rk,rd,rl,rr,n,btrim(why)) RETURNING id INTO pid;
 RETURN jsonb_build_object('id',pid,'status','pending','replayed',false);
END $$;
CREATE FUNCTION cb_decide(u uuid,bank text,pid uuid,decision text,why text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE q cb_proposals%ROWTYPE; p cb_policy%ROWTYPE; f cb_facilities%ROWTYPE; c text; total numeric; stamp timestamptz; av bigint; lv bigint; fv bigint; st text;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF NOT EXISTS(SELECT 1 FROM cb_members WHERE cb=bank AND user_id=u AND role='reviewer') THEN RETURN jsonb_build_object('error','forbidden'); END IF;
 IF decision IS NULL OR decision NOT IN ('approve','reject') OR why IS NULL OR char_length(btrim(why)) NOT BETWEEN 5 AND 500 THEN RETURN jsonb_build_object('error','invalid_decision'); END IF;
 SELECT * INTO q FROM cb_proposals WHERE cb=bank AND id=pid;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','proposal_not_found'); END IF;
 IF q.proposer=u THEN RETURN jsonb_build_object('error','self_review'); END IF;
 st:=CASE WHEN decision='approve' THEN 'approved' ELSE 'rejected' END;
 IF q.status<>'pending' THEN
  IF q.reviewer=u AND q.status=st AND q.decision_reason=btrim(why) THEN RETURN jsonb_build_object('id',pid,'status',st,'replayed',true); END IF;
  RETURN jsonb_build_object('error','proposal_final');
 END IF;
 SELECT * INTO STRICT p FROM cb_policy WHERE cb=bank;
 stamp:=clock_timestamp();
 IF decision='approve' THEN
  IF q.expected_version<>p.version THEN RETURN jsonb_build_object('error','policy_changed'); END IF;
  IF q.kind='policy' THEN
   UPDATE cb_policy SET version=version+1,key_bps=q.key_bps,deposit_bps=q.deposit_bps,lending_bps=q.lending_bps,reserve_bps=q.reserve_bps,updated_at=stamp WHERE cb=bank;
   INSERT INTO cb_policy_history VALUES(bank,p.version+1,q.key_bps,q.deposit_bps,q.lending_bps,q.reserve_bps,stamp,pid);
  ELSE
   SELECT * INTO STRICT f FROM cb_facilities WHERE cb=bank;
   SELECT currency INTO STRICT c FROM institutions WHERE id=bank;
   SELECT balance INTO STRICT av FROM account_balances WHERE id=f.asset;
   SELECT balance INTO STRICT lv FROM account_balances WHERE id=f.liability;
   SELECT balance INTO STRICT fv FROM account_balances WHERE id=f.fund;
   IF av::numeric+lv::numeric<>0 OR lv<0 OR fv<0 THEN RETURN jsonb_build_object('error','reserve_mismatch'); END IF;
   IF q.kind='issue' THEN
    SELECT coalesce(sum(amount),0) INTO total FROM cb_proposals WHERE cb=bank AND kind='issue' AND status='approved' AND decided_at >= (date_trunc('day',stamp AT TIME ZONE 'UTC') AT TIME ZONE 'UTC');
    IF total+q.amount>p.daily_issue_cap THEN RETURN jsonb_build_object('error','issuance_cap'); END IF;
    IF lv::numeric+q.amount>1000000000000000 THEN RETURN jsonb_build_object('error','issuance_cap'); END IF;
    PERFORM regulated_pair(bank,c,'cb_issue',pid,u,f.equity,f.liability,q.amount);
    PERFORM regulated_pair('velora',c,'cb_issue',pid,u,f.asset,f.fund,q.amount);
   ELSE
    IF fv<q.amount OR lv<q.amount THEN RETURN jsonb_build_object('error','facility_insufficient'); END IF;
    PERFORM regulated_pair('velora',c,'cb_withdraw',pid,u,f.fund,f.asset,q.amount);
    PERFORM regulated_pair(bank,c,'cb_withdraw',pid,u,f.liability,f.equity,q.amount);
   END IF;
  END IF;
 END IF;
 UPDATE cb_proposals SET status=st,reviewer=u,decision_reason=btrim(why),decided_at=stamp WHERE id=pid;
 INSERT INTO outbox(id,event_type,payload) VALUES(gen_random_uuid(),'cb_decision',jsonb_build_object('proposal_id',pid,'cb',bank,'status',st,'kind',q.kind));
 RETURN jsonb_build_object('id',pid,'status',st,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION cb_submit(uuid,uuid,text,text,bigint,integer,integer,integer,integer,bigint,text),cb_decide(uuid,text,uuid,text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION cb_submit(uuid,uuid,text,text,bigint,integer,integer,integer,integer,bigint,text),cb_decide(uuid,text,uuid,text,text) TO velora_runtime;
GRANT SELECT ON cb_summary,cb_public_history,cb_bank_monitor,cb_members,cb_proposals TO velora_runtime;
