-- v0.10.0: fixed-price simulated company shares; no public-market claims or real assets.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade','savings_funding','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','job_hold','job_pay','job_release','shop_purchase','cb_issue','cb_withdraw','share_listing_fee','share_primary','share_secondary'));
INSERT INTO settings VALUES ('share_listing_fee_minor',200000),('share_tariff_version',1);
CREATE TABLE share_issuers (
 company uuid PRIMARY KEY REFERENCES companies(id), supply bigint NOT NULL CHECK(supply BETWEEN 1 AND 1000000),
 fee bigint NOT NULL CHECK(fee>0), tariff_version bigint NOT NULL, created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE share_holdings (
 company uuid REFERENCES share_issuers(company), holder uuid REFERENCES users(id), units bigint NOT NULL CHECK(units BETWEEN 0 AND 1000000), PRIMARY KEY(company,holder)
);
CREATE INDEX share_holdings_holder ON share_holdings(holder,company);
CREATE TABLE share_offers (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), company uuid NOT NULL REFERENCES share_issuers(company), seller uuid NOT NULL REFERENCES users(id),
 kind text NOT NULL CHECK(kind IN ('primary','secondary')), price bigint NOT NULL CHECK(price BETWEEN 1 AND 100000000),
 quantity bigint NOT NULL CHECK(quantity BETWEEN 1 AND 1000000), remaining bigint NOT NULL CHECK(remaining BETWEEN 0 AND quantity),
 status text NOT NULL CHECK(status IN ('open','filled','cancelled')), created_at timestamptz NOT NULL DEFAULT now(),
 CHECK((status='filled')=(remaining=0))
);
CREATE INDEX share_offers_open ON share_offers(company,price,created_at) WHERE status='open';
CREATE INDEX share_offers_seller ON share_offers(seller,company) WHERE status='open';
CREATE TABLE share_trades (
 id uuid PRIMARY KEY, offer uuid NOT NULL REFERENCES share_offers(id), company uuid NOT NULL REFERENCES share_issuers(company),
 buyer uuid NOT NULL REFERENCES users(id), seller uuid NOT NULL REFERENCES users(id), kind text NOT NULL CHECK(kind IN ('primary','secondary')),
 quantity bigint NOT NULL CHECK(quantity>0), price bigint NOT NULL CHECK(price>0), total bigint NOT NULL CHECK(total=quantity*price),
 created_at timestamptz NOT NULL DEFAULT now(), CHECK(buyer<>seller)
);
CREATE INDEX share_trade_buyer ON share_trades(buyer,created_at DESC);
CREATE INDEX share_trade_seller ON share_trades(seller,created_at DESC);
CREATE TRIGGER immutable_share_trades BEFORE UPDATE OR DELETE ON share_trades FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE TABLE share_requests(actor uuid REFERENCES users(id), idem uuid, payload jsonb NOT NULL, response jsonb NOT NULL, PRIMARY KEY(actor,idem));
CREATE FUNCTION share_available(c uuid,u uuid) RETURNS bigint LANGUAGE sql STABLE SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT COALESCE((SELECT units FROM share_holdings WHERE company=c AND holder=u),0)-COALESCE((SELECT sum(remaining)::bigint FROM share_offers WHERE company=c AND seller=u AND status='open'),0)
$$;
REVOKE ALL ON FUNCTION share_available(uuid,uuid) FROM PUBLIC;
CREATE FUNCTION check_share_supply() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE c uuid;
BEGIN
 IF TG_OP='DELETE' THEN c:=OLD.company; ELSE c:=NEW.company; END IF;
 IF (SELECT supply FROM share_issuers WHERE company=c) IS DISTINCT FROM (SELECT COALESCE(sum(units),0)::bigint FROM share_holdings WHERE company=c) THEN RAISE EXCEPTION 'share supply mismatch'; END IF;
 IF EXISTS(SELECT 1 FROM share_offers o WHERE o.company=c AND o.status='open' AND share_available(c,o.seller)<0) THEN RAISE EXCEPTION 'share reservation mismatch'; END IF;
 RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER share_supply_issue AFTER INSERT ON share_issuers DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_share_supply();
CREATE CONSTRAINT TRIGGER share_supply_holdings AFTER INSERT OR UPDATE OR DELETE ON share_holdings DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_share_supply();
CREATE CONSTRAINT TRIGGER share_supply_offers AFTER INSERT OR UPDATE OR DELETE ON share_offers DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_share_supply();
REVOKE ALL ON FUNCTION check_share_supply() FROM PUBLIC;
CREATE FUNCTION share_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object(
 'fee_minor',(SELECT value::text FROM settings WHERE key='share_listing_fee_minor'), 'tariff_version',(SELECT value FROM settings WHERE key='share_tariff_version'),
 'companies',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT c.id,c.name,i.supply, i.company IS NOT NULL AS issued FROM companies c LEFT JOIN share_issuers i ON i.company=c.id WHERE c.founder=u ORDER BY c.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'issuers',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT c.id,c.name,i.supply,i.created_at FROM share_issuers i JOIN companies c ON c.id=i.company ORDER BY i.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'holdings',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT h.company,c.name,h.units,share_available(h.company,u) AS available,(c.founder=u) AS founder FROM share_holdings h JOIN companies c ON c.id=h.company WHERE h.holder=u AND h.units>0 ORDER BY c.name LIMIT 100)x),'[]'::jsonb),
 'offers',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT o.id,o.company,c.name,o.kind,o.price::text AS price_minor,o.quantity,o.remaining,o.status,(o.seller=u) AS mine,o.created_at FROM share_offers o JOIN companies c ON c.id=o.company WHERE o.status='open' OR o.seller=u ORDER BY (o.status='open') DESC,o.created_at DESC LIMIT 100)x),'[]'::jsonb),
 'trades',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT t.id,t.company,c.name,t.kind,t.quantity,t.price::text AS price_minor,t.total::text AS total_minor,(t.buyer=u) AS bought,t.created_at FROM share_trades t JOIN companies c ON c.id=t.company WHERE t.buyer=u OR t.seller=u ORDER BY t.created_at DESC LIMIT 100)x),'[]'::jsonb))
$$;
CREATE FUNCTION share_mutate(u uuid,k uuid,op text,ref uuid,q bigint,p bigint,v bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old share_requests%ROWTYPE; o share_offers%ROWTYPE; c companies%ROWTYPE; data jsonb; response jsonb; fee bigint; ver bigint; src uuid; dst uuid; id uuid:=gen_random_uuid(); total bigint;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR ref IS NULL OR op IS NULL OR op NOT IN ('issue','primary','sell','buy','cancel') THEN RETURN jsonb_build_object('error','invalid_share'); END IF;
 data:=jsonb_build_array(op,ref,q,p,v);
 SELECT * INTO old FROM share_requests WHERE actor=u AND idem=k;
 IF FOUND THEN IF old.payload<>data THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF; RETURN old.response||jsonb_build_object('replayed',true); END IF;
 IF op<>'cancel' AND NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 IF op='issue' THEN
  IF q IS NULL OR q NOT BETWEEN 1 AND 1000000 OR p IS NOT NULL OR v IS NULL THEN RETURN jsonb_build_object('error','invalid_share'); END IF;
  SELECT * INTO c FROM companies WHERE companies.id=ref AND founder=u;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  IF EXISTS(SELECT 1 FROM share_issuers WHERE company=ref) THEN RETURN jsonb_build_object('error','share_final'); END IF;
  SELECT value INTO fee FROM settings WHERE key='share_listing_fee_minor'; SELECT value INTO ver FROM settings WHERE key='share_tariff_version';
  IF v IS DISTINCT FROM ver THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
  IF (SELECT balance FROM account_balances WHERE account_balances.id=c.account_id)<fee THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
  PERFORM regulated_pair('velora','SIM:VLR','share_listing_fee',id,u,c.account_id,'00000000-0000-4000-8000-000000000005',fee);
  INSERT INTO share_issuers(company,supply,fee,tariff_version) VALUES(ref,q,fee,ver);
  INSERT INTO share_holdings VALUES(ref,u,q);
  response:=jsonb_build_object('id',ref,'status','issued');
 ELSIF op IN ('primary','sell') THEN
  IF q IS NULL OR q NOT BETWEEN 1 AND 1000000 OR p IS NULL OR p NOT BETWEEN 1 AND 100000000 OR q*p>1000000000000 OR v IS NOT NULL THEN RETURN jsonb_build_object('error','invalid_share'); END IF;
  SELECT * INTO c FROM companies WHERE companies.id=ref;
  IF NOT FOUND OR NOT EXISTS(SELECT 1 FROM share_issuers WHERE company=ref) THEN RETURN jsonb_build_object('error','share_not_found'); END IF;
  IF op='primary' AND c.founder<>u THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  IF share_available(ref,u)<q THEN RETURN jsonb_build_object('error','insufficient_shares'); END IF;
  IF (SELECT count(*) FROM share_offers WHERE seller=u AND status='open')>=50 THEN RETURN jsonb_build_object('error','share_limit'); END IF;
  INSERT INTO share_offers(id,company,seller,kind,price,quantity,remaining,status) VALUES(id,ref,u,CASE WHEN op='primary' THEN 'primary' ELSE 'secondary' END,p,q,q,'open');
  response:=jsonb_build_object('id',id,'status','open');
 ELSE
  SELECT * INTO o FROM share_offers WHERE share_offers.id=ref;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','share_not_found'); END IF;
  IF op='cancel' THEN
   IF q IS NOT NULL OR p IS NOT NULL OR v IS NOT NULL THEN RETURN jsonb_build_object('error','invalid_share'); END IF;
   IF o.seller<>u THEN RETURN jsonb_build_object('error','forbidden'); END IF;
   IF o.status<>'open' THEN RETURN jsonb_build_object('error','share_final'); END IF;
   UPDATE share_offers SET status='cancelled' WHERE share_offers.id=ref;
   response:=jsonb_build_object('id',ref,'status','cancelled');
  ELSE
   IF q IS NULL OR q NOT BETWEEN 1 AND 1000000 OR p IS NULL OR p NOT BETWEEN 1 AND 100000000 OR q*p>1000000000000 OR v IS NOT NULL THEN RETURN jsonb_build_object('error','invalid_share'); END IF;
   IF o.seller=u THEN RETURN jsonb_build_object('error','self_trade'); END IF;
   IF o.status<>'open' OR q>o.remaining OR p<>o.price THEN RETURN jsonb_build_object('error','share_final'); END IF;
   SELECT account_balances.id INTO src FROM account_balances WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
   IF o.kind='primary' THEN SELECT account_id INTO dst FROM companies WHERE companies.id=o.company;
   ELSE SELECT account_balances.id INTO dst FROM account_balances WHERE owner_id=o.seller AND book='velora' AND currency='SIM:VLR' AND kind='deposit'; END IF;
   total:=q*p;
   IF src IS NULL OR dst IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
   IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
   IF (SELECT balance FROM account_balances WHERE account_balances.id=src)<total THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
   PERFORM regulated_pair('velora','SIM:VLR',CASE WHEN o.kind='primary' THEN 'share_primary' ELSE 'share_secondary' END,id,u,src,dst,total);
   UPDATE share_holdings SET units=units-q WHERE company=o.company AND holder=o.seller;
   INSERT INTO share_holdings(company,holder,units) VALUES(o.company,u,q) ON CONFLICT(company,holder) DO UPDATE SET units=share_holdings.units+EXCLUDED.units;
   UPDATE share_offers SET remaining=remaining-q,status=CASE WHEN remaining=q THEN 'filled' ELSE 'open' END WHERE share_offers.id=ref;
   INSERT INTO share_trades VALUES(id,ref,o.company,u,o.seller,o.kind,q,p,total,now());
   response:=jsonb_build_object('id',id,'status','settled','total_minor',total::text);
  END IF;
 END IF;
 INSERT INTO share_requests VALUES(u,k,data,response);
 INSERT INTO outbox(id,event_type,payload) VALUES(gen_random_uuid(),'share_'||op,jsonb_build_object('ref',ref,'actor',u,'result',response));
 RETURN response||jsonb_build_object('replayed',false);
END $$;
REVOKE ALL ON FUNCTION share_snapshot(uuid),share_mutate(uuid,uuid,text,uuid,bigint,bigint,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION share_snapshot(uuid),share_mutate(uuid,uuid,text,uuid,bigint,bigint,bigint) TO velora_runtime;
