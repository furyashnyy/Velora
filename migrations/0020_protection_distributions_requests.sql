ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade','savings_funding','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','job_hold','job_pay','job_release','shop_purchase','cb_issue','cb_withdraw','share_listing_fee','share_primary','share_secondary','cashback','atm_withdraw','atm_deposit','insurance_funding','insurance_premium','insurance_hold','insurance_release','insurance_payout','share_distribution','money_request'));
-- A bounded, pre-funded simulation insurance facility; no external assets or real claims.
CREATE TABLE protection_terms(id integer PRIMARY KEY CHECK(id=1),version bigint NOT NULL CHECK(version>0),premium_bps integer NOT NULL CHECK(premium_bps BETWEEN 1 AND 10000),coverage_bps integer NOT NULL CHECK(coverage_bps BETWEEN 1 AND 10000),cap bigint NOT NULL CHECK(cap>0),days integer NOT NULL CHECK(days BETWEEN 1 AND 365));
INSERT INTO protection_terms VALUES(1,1,1000,8000,10000,30);
INSERT INTO accounts(id,book,currency,kind) VALUES('00000000-0000-4000-8000-000000000009','velora','SIM:VLR','fund');
DO $$ DECLARE n bigint; BEGIN
 SELECT least(balance/100,1000000) INTO n FROM account_balances WHERE id='00000000-0000-4000-8000-000000000004';
 IF n>0 THEN PERFORM regulated_pair('velora','SIM:VLR','insurance_funding',gen_random_uuid(),NULL,'00000000-0000-4000-8000-000000000004','00000000-0000-4000-8000-000000000009',n); END IF;
END $$;
CREATE TABLE product_recalls(id uuid PRIMARY KEY,product text NOT NULL REFERENCES shop_products(id),product_version bigint NOT NULL,proposer uuid NOT NULL REFERENCES users(id),reviewer uuid REFERENCES users(id),reason text NOT NULL CHECK(char_length(reason) BETWEEN 5 AND 240),status text NOT NULL CHECK(status IN ('pending','approved','rejected')),created_at timestamptz NOT NULL DEFAULT clock_timestamp(),decided_at timestamptz,CHECK(reviewer IS DISTINCT FROM proposer),CHECK((status='pending')=(reviewer IS NULL)),CHECK((status='pending')=(decided_at IS NULL)));
CREATE UNIQUE INDEX one_live_recall ON product_recalls(product,product_version) WHERE status IN ('pending','approved');
CREATE TABLE protection_policies(id uuid PRIMARY KEY,owner_id uuid NOT NULL REFERENCES users(id),purchase uuid NOT NULL UNIQUE REFERENCES shop_purchases(id),hold uuid NOT NULL UNIQUE REFERENCES accounts(id),source uuid NOT NULL REFERENCES accounts(id),term_version bigint NOT NULL,premium bigint NOT NULL CHECK(premium>0),coverage bigint NOT NULL CHECK(coverage>0),opened_at timestamptz NOT NULL,expires_at timestamptz NOT NULL,status text NOT NULL CHECK(status IN ('active','paid','expired')),recall uuid REFERENCES product_recalls(id),closed_at timestamptz,CHECK(expires_at>opened_at),CHECK((status='paid')=(recall IS NOT NULL)),CHECK((status='active')=(closed_at IS NULL)));
CREATE INDEX protection_due ON protection_policies(expires_at) WHERE status='active';
CREATE TABLE extension_requests(actor uuid REFERENCES users(id),idem uuid,payload jsonb NOT NULL,response jsonb NOT NULL,PRIMARY KEY(actor,idem));
CREATE TABLE share_distributions(id uuid PRIMARY KEY,company uuid NOT NULL REFERENCES share_issuers(company),actor uuid NOT NULL REFERENCES users(id),per_unit bigint NOT NULL CHECK(per_unit>0),total bigint NOT NULL CHECK(total>0),created_at timestamptz NOT NULL DEFAULT now());
CREATE TABLE share_distribution_lines(distribution uuid REFERENCES share_distributions(id),holder uuid REFERENCES users(id),units bigint NOT NULL CHECK(units>0),amount bigint NOT NULL CHECK(amount>0),PRIMARY KEY(distribution,holder));
CREATE TRIGGER immutable_distribution BEFORE UPDATE OR DELETE ON share_distributions FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE TRIGGER immutable_distribution_line BEFORE UPDATE OR DELETE ON share_distribution_lines FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE TABLE money_requests(id uuid PRIMARY KEY,requester uuid NOT NULL REFERENCES users(id),payer uuid NOT NULL REFERENCES users(id),source uuid NOT NULL REFERENCES accounts(id),destination uuid NOT NULL REFERENCES accounts(id),amount bigint NOT NULL CHECK(amount BETWEEN 1 AND 1000000000),note text NOT NULL CHECK(char_length(note)<=120),status text NOT NULL CHECK(status IN ('pending','paid','declined','cancelled')),created_at timestamptz NOT NULL DEFAULT clock_timestamp(),expires_at timestamptz NOT NULL,closed_at timestamptz,CHECK(requester<>payer),CHECK(source<>destination),CHECK((status='pending')=(closed_at IS NULL)));
CREATE INDEX money_requests_payer ON money_requests(payer,created_at DESC);
CREATE INDEX money_requests_requester ON money_requests(requester,created_at DESC);

CREATE FUNCTION extension_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('simulation',true,'regulator',EXISTS(SELECT 1 FROM regulator_members WHERE user_id=u),
 'terms',(SELECT jsonb_build_object('version',version,'premium_bps',premium_bps,'coverage_bps',coverage_bps,'cap_minor',cap::text,'days',days) FROM protection_terms WHERE id=1),
 'eligible',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT p.id,p.product_label,p.created_at,(p.quantity*p.unit_price)::text AS total_minor, greatest(1,(p.quantity*p.unit_price*t.premium_bps+9999)/10000)::text AS premium_minor,least(t.cap,p.quantity*p.unit_price*t.coverage_bps/10000)::text AS coverage_minor FROM shop_purchases p CROSS JOIN protection_terms t WHERE p.actor=u AND p.created_at>now()-interval '24 hours' AND least(t.cap,p.quantity*p.unit_price*t.coverage_bps/10000)>greatest(1,(p.quantity*p.unit_price*t.premium_bps+9999)/10000) AND NOT EXISTS(SELECT 1 FROM protection_policies s WHERE s.purchase=p.id) AND NOT EXISTS(SELECT 1 FROM product_recalls r WHERE r.product=p.product AND r.product_version=p.version AND r.status IN ('pending','approved')) ORDER BY p.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'policies',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT s.id,p.product_label,s.premium::text AS premium_minor,s.coverage::text AS coverage_minor,s.status,s.expires_at,EXISTS(SELECT 1 FROM product_recalls r WHERE r.product=p.product AND r.product_version=p.version AND r.status='approved' AND r.created_at>=s.opened_at AND r.decided_at BETWEEN s.opened_at AND s.expires_at AND r.decided_at+interval '7 days'>now() AND r.proposer<>u AND r.reviewer<>u) AND s.status='active' AS claimable FROM protection_policies s JOIN shop_purchases p ON p.id=s.purchase WHERE s.owner_id=u ORDER BY s.opened_at DESC LIMIT 100)x),'[]'::jsonb),
 'products',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',p.id,'label',p.label,'version',p.version)) FROM shop_products p WHERE EXISTS(SELECT 1 FROM regulator_members WHERE user_id=u)),'[]'::jsonb),
 'recalls',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT r.id,p.label,r.product_version,r.reason,r.status,(r.proposer=u) AS mine,r.created_at FROM product_recalls r JOIN shop_products p ON p.id=r.product WHERE r.status='approved' OR EXISTS(SELECT 1 FROM regulator_members WHERE user_id=u) ORDER BY r.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'companies',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT c.id,c.name,i.supply, greatest(0,b.balance-c.capital)::text AS distributable_minor FROM companies c JOIN share_issuers i ON i.company=c.id JOIN account_balances b ON b.id=c.account_id WHERE c.founder=u ORDER BY c.name LIMIT 100)x),'[]'::jsonb),
 'distributions',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT d.id,c.name,d.created_at,d.per_unit::text AS per_unit_minor,d.total::text AS total_minor,l.units,l.amount::text AS received_minor FROM share_distributions d JOIN companies c ON c.id=d.company LEFT JOIN share_distribution_lines l ON l.distribution=d.id AND l.holder=u WHERE d.actor=u OR l.holder=u ORDER BY d.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'requests',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT r.id,(r.requester=u) AS outgoing,CASE WHEN r.requester=u THEN p.username ELSE q.username END AS counterpart,r.amount::text AS amount_minor,r.note,CASE WHEN r.status='pending' AND r.expires_at<=now() THEN 'expired' ELSE r.status END AS status,r.expires_at,r.created_at FROM money_requests r JOIN users p ON p.id=r.payer JOIN users q ON q.id=r.requester WHERE r.requester=u OR r.payer=u ORDER BY r.created_at DESC LIMIT 100)x),'[]'::jsonb))
$$;
CREATE FUNCTION extension_action(u uuid,k uuid,op text,ref uuid,n bigint,v bigint,txt text,product_arg text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old extension_requests%ROWTYPE; data jsonb; response jsonb; iid uuid:=gen_random_uuid(); src uuid; dst uuid; h uuid; pool uuid:='00000000-0000-4000-8000-000000000009'; t protection_terms%ROWTYPE; p shop_purchases%ROWTYPE; s protection_policies%ROWTYPE; r product_recalls%ROWTYPE; c companies%ROWTYPE; z record; units_total bigint; total bigint; premium bigint; coverage bigint; now_at timestamptz; mr money_requests%ROWTYPE; other uuid; newstatus text;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 now_at:=clock_timestamp();
 IF u IS NULL OR k IS NULL OR op IS NULL THEN RETURN jsonb_build_object('error','extension_invalid'); END IF;
 data:=jsonb_build_array(op,ref,n,v,txt,product_arg);
 SELECT * INTO old FROM extension_requests WHERE actor=u AND idem=k;
 IF FOUND THEN IF old.payload<>data THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF; RETURN old.response||jsonb_build_object('replayed',true); END IF;
 IF op IN ('protect','claim','distribute','request','pay') AND NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 IF op='protect' THEN
  SELECT * INTO p FROM shop_purchases WHERE id=ref AND actor=u;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','extension_not_found'); END IF;
  SELECT * INTO t FROM protection_terms WHERE id=1;
  IF v IS DISTINCT FROM t.version THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
  IF p.created_at<=now_at-interval '24 hours' OR EXISTS(SELECT 1 FROM protection_policies WHERE purchase=ref) OR EXISTS(SELECT 1 FROM product_recalls WHERE product_recalls.product=p.product AND product_version=p.version AND status IN ('pending','approved')) THEN RETURN jsonb_build_object('error','protection_unavailable'); END IF;
  premium:=greatest(1,(p.quantity*p.unit_price*t.premium_bps+9999)/10000); coverage:=least(t.cap,p.quantity*p.unit_price*t.coverage_bps/10000);
  IF coverage<=0 OR premium>=coverage THEN RETURN jsonb_build_object('error','protection_unavailable'); END IF;
  SELECT id INTO src FROM accounts WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
  IF src IS NULL OR (SELECT balance FROM account_balances WHERE id=src)<premium THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
  IF (SELECT balance FROM account_balances WHERE id=pool)<coverage THEN RETURN jsonb_build_object('error','protection_capacity'); END IF;
  IF (SELECT count(*) FROM protection_policies WHERE owner_id=u AND status='active')>=20 THEN RETURN jsonb_build_object('error','extension_limit'); END IF;
  h:=gen_random_uuid(); INSERT INTO accounts(id,book,currency,kind) VALUES(h,'velora','SIM:VLR','fund');
  PERFORM regulated_pair('velora','SIM:VLR','insurance_premium',iid,u,src,pool,premium);
  PERFORM regulated_pair('velora','SIM:VLR','insurance_hold',iid,u,pool,h,coverage);
  INSERT INTO protection_policies VALUES(iid,u,ref,h,src,t.version,premium,coverage,now_at,now_at+make_interval(days=>t.days),'active',NULL,NULL);
  response:=jsonb_build_object('id',iid,'status','active');
 ELSIF op='recall' THEN
  IF NOT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=u) THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  IF txt IS NULL OR char_length(btrim(txt)) NOT BETWEEN 5 AND 240 OR v IS NULL OR NOT EXISTS(SELECT 1 FROM shop_products sp WHERE sp.id=product_arg AND sp.version=v) THEN RETURN jsonb_build_object('error','extension_invalid'); END IF;
  IF EXISTS(SELECT 1 FROM product_recalls x WHERE x.product=product_arg AND x.product_version=v AND x.status IN ('pending','approved')) THEN RETURN jsonb_build_object('error','extension_final'); END IF;
  IF EXISTS(SELECT 1 FROM protection_policies x JOIN shop_purchases y ON y.id=x.purchase WHERE x.owner_id=u AND y.product=product_arg AND y.version=v AND x.status='active') THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  INSERT INTO product_recalls(id,product,product_version,proposer,reason,status) VALUES(iid,product_arg,v,u,btrim(txt),'pending'); response:=jsonb_build_object('id',iid,'status','pending');
 ELSIF op IN ('approve_recall','reject_recall') THEN
  IF NOT EXISTS(SELECT 1 FROM regulator_members WHERE user_id=u) THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  SELECT * INTO r FROM product_recalls WHERE id=ref;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','extension_not_found'); END IF;
  IF r.proposer=u OR EXISTS(SELECT 1 FROM protection_policies x JOIN shop_purchases y ON y.id=x.purchase WHERE x.owner_id=u AND y.product=r.product AND y.version=r.product_version AND x.status='active') THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  IF r.status<>'pending' THEN RETURN jsonb_build_object('error','extension_final'); END IF;
  newstatus:=CASE WHEN op='approve_recall' THEN 'approved' ELSE 'rejected' END;
  UPDATE product_recalls SET status=newstatus,reviewer=u,decided_at=now_at WHERE id=ref;
  response:=jsonb_build_object('id',ref,'status',newstatus);
 ELSIF op='claim' THEN
  SELECT * INTO s FROM protection_policies WHERE id=ref AND owner_id=u;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','extension_not_found'); END IF;
  IF s.status<>'active' THEN RETURN jsonb_build_object('error','extension_final'); END IF;
  SELECT * INTO p FROM shop_purchases WHERE id=s.purchase;
  SELECT * INTO r FROM product_recalls x WHERE x.product=p.product AND x.product_version=p.version AND x.status='approved' AND x.created_at>=s.opened_at AND x.decided_at BETWEEN s.opened_at AND s.expires_at AND x.decided_at+interval '7 days'>now_at AND x.proposer<>u AND x.reviewer<>u;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','claim_unavailable'); END IF;
  PERFORM regulated_pair('velora','SIM:VLR','insurance_payout',s.id,u,s.hold,s.source,s.coverage);
  UPDATE protection_policies SET status='paid',recall=r.id,closed_at=now_at WHERE id=ref;
  response:=jsonb_build_object('id',ref,'status','paid','amount_minor',s.coverage::text);
 ELSIF op='distribute' THEN
  IF n IS NULL OR n NOT BETWEEN 1 AND 1000000 THEN RETURN jsonb_build_object('error','extension_invalid'); END IF;
  SELECT * INTO c FROM companies WHERE id=ref AND founder=u;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','extension_not_found'); END IF;
  SELECT supply INTO units_total FROM share_issuers WHERE company=ref;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','extension_not_found'); END IF;
  total:=n*units_total;
  IF (SELECT count(*) FROM share_holdings WHERE company=ref AND units>0)>100 THEN RETURN jsonb_build_object('error','extension_limit'); END IF;
  IF (SELECT balance FROM account_balances WHERE id=c.account_id)-c.capital<total THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
  IF EXISTS(SELECT 1 FROM share_holdings sh WHERE sh.company=ref AND sh.units>0 AND NOT EXISTS(SELECT 1 FROM accounts a WHERE a.owner_id=sh.holder AND a.book='velora' AND a.currency='SIM:VLR' AND a.kind='deposit')) THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
  INSERT INTO share_distributions(id,company,actor,per_unit,total) VALUES(iid,ref,u,n,total);
  FOR z IN SELECT sh.holder,sh.units,a.id AS destination FROM share_holdings sh JOIN accounts a ON a.owner_id=sh.holder AND a.book='velora' AND a.currency='SIM:VLR' AND a.kind='deposit' WHERE sh.company=ref AND sh.units>0 ORDER BY sh.holder LOOP
   PERFORM regulated_pair('velora','SIM:VLR','share_distribution',iid,u,c.account_id,z.destination,z.units*n);
   INSERT INTO share_distribution_lines VALUES(iid,z.holder,z.units,z.units*n);
  END LOOP;
  response:=jsonb_build_object('id',iid,'status','paid','total_minor',total::text);
 ELSIF op='request' THEN
  IF n IS NULL OR n NOT BETWEEN 1 AND 1000000000 OR txt IS NULL OR char_length(txt)>120 THEN RETURN jsonb_build_object('error','extension_invalid'); END IF;
  SELECT owner_id INTO other FROM accounts WHERE id=ref AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
  SELECT id INTO dst FROM accounts WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
  IF other IS NULL OR dst IS NULL OR other=u THEN RETURN jsonb_build_object('error','extension_invalid'); END IF;
  IF (SELECT count(*) FROM money_requests WHERE requester=u AND status='pending' AND expires_at>now_at)>=20 OR (SELECT count(*) FROM money_requests WHERE payer=other AND requester=u AND created_at>now_at-interval '1 day')>=5 THEN RETURN jsonb_build_object('error','extension_limit'); END IF;
  INSERT INTO money_requests(id,requester,payer,source,destination,amount,note,status,expires_at) VALUES(iid,u,other,ref,dst,n,txt,'pending',now_at+interval '7 days');
  response:=jsonb_build_object('id',iid,'status','pending');
 ELSIF op IN ('pay','decline','cancel_request') THEN
  SELECT * INTO mr FROM money_requests WHERE id=ref AND (CASE WHEN op='cancel_request' THEN requester=u ELSE payer=u END);
  IF NOT FOUND THEN RETURN jsonb_build_object('error','extension_not_found'); END IF;
  IF mr.status<>'pending' OR mr.expires_at<=now_at THEN RETURN jsonb_build_object('error','extension_final'); END IF;
  IF op='pay' THEN
   IF n IS DISTINCT FROM mr.amount THEN RETURN jsonb_build_object('error','extension_invalid'); END IF;
   IF (SELECT balance FROM account_balances WHERE id=mr.source)<mr.amount THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
   PERFORM regulated_pair('velora','SIM:VLR','money_request',mr.id,u,mr.source,mr.destination,mr.amount);
  END IF;
  newstatus:=CASE op WHEN 'pay' THEN 'paid' WHEN 'decline' THEN 'declined' ELSE 'cancelled' END;
  UPDATE money_requests SET status=newstatus,closed_at=now_at WHERE id=ref;
  response:=jsonb_build_object('id',ref,'status',newstatus);
 ELSE RETURN jsonb_build_object('error','extension_invalid'); END IF;
 INSERT INTO extension_requests VALUES(u,k,data,response);
 INSERT INTO outbox(id,event_type,payload) VALUES(gen_random_uuid(),'extension_'||op,jsonb_build_object('id',response->>'id','status',response->>'status'));
 RETURN response;
END $$;
CREATE FUNCTION expire_protection() RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE s protection_policies%ROWTYPE; n integer:=0;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 FOR s IN SELECT * FROM protection_policies WHERE status='active' AND expires_at+interval '7 days'<=clock_timestamp() ORDER BY expires_at,id LIMIT 50 LOOP
  PERFORM regulated_pair('velora','SIM:VLR','insurance_release',s.id,NULL,s.hold,'00000000-0000-4000-8000-000000000009',s.coverage);
  UPDATE protection_policies SET status='expired',closed_at=clock_timestamp() WHERE id=s.id; n:=n+1;
 END LOOP; RETURN n;
END $$;
REVOKE ALL ON FUNCTION extension_snapshot(uuid),extension_action(uuid,uuid,text,uuid,bigint,bigint,text,text),expire_protection() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION extension_snapshot(uuid),extension_action(uuid,uuid,text,uuid,bigint,bigint,text,text),expire_protection() TO velora_runtime;

-- Recalled versions cannot be purchased. Existing receipts and inventory remain intact.
CREATE OR REPLACE FUNCTION shop_buy(u uuid,k uuid,p text,v bigint,q integer) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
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
 IF EXISTS(SELECT 1 FROM product_recalls pr WHERE pr.product=r.id AND pr.product_version=r.version AND pr.status='approved') THEN RETURN jsonb_build_object('error','product_recalled'); END IF;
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
CREATE VIEW available_shop_products AS SELECT p.id,p.label,p.price,p.version,CASE WHEN EXISTS(SELECT 1 FROM product_recalls r WHERE r.product=p.id AND r.product_version=p.version AND r.status='approved') THEN 0::bigint ELSE p.stock END AS stock FROM shop_products p;
GRANT SELECT ON available_shop_products TO velora_runtime;
-- Request notifications are scoped to participants and do not depend on external delivery.
CREATE OR REPLACE VIEW inbox_events AS
 SELECT a.owner_id AS recipient,'ledger:'||j.id||':'||a.id AS event_id,'finance'::text AS category,j.event_type AS kind,j.created_at,p.amount::text AS amount_minor,j.currency,NULL::uuid AS ticket
 FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id IS NOT NULL
 UNION ALL SELECT t.owner_id,'support:'||m.id,'support','support_reply',m.created_at,NULL,NULL,t.id FROM support_messages m JOIN support_tickets t ON t.id=m.ticket WHERE m.sender_kind='agent'
 UNION ALL SELECT payer,'request:'||id,'request','money_requested',created_at,amount::text,'SIM:VLR',NULL::uuid FROM money_requests
 UNION ALL SELECT requester,'request-final:'||id,'request','money_request_'||status,closed_at,amount::text,'SIM:VLR',NULL::uuid FROM money_requests WHERE status IN ('paid','declined')
 UNION ALL SELECT payer,'request-final:'||id,'request','money_request_cancelled',closed_at,amount::text,'SIM:VLR',NULL::uuid FROM money_requests WHERE status='cancelled';
