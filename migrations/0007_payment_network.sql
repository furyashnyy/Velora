-- Single-bank simulation network. All holds are ledger liabilities, not mutable balances.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund'));
ALTER TABLE institution_licenses DROP CONSTRAINT institution_licenses_kind_check;
ALTER TABLE institution_licenses ADD CONSTRAINT institution_licenses_kind_check CHECK(kind IN ('deposit','card_issuance','acquiring'));
INSERT INTO institution_licenses(institution_id,kind,status) VALUES ('velora','acquiring','active');
INSERT INTO settings VALUES ('merchant_fee_minor',10000),('terminal_fee_minor',5000),('network_tariff_version',1);
CREATE TABLE merchants (
 id uuid PRIMARY KEY, company_id uuid NOT NULL UNIQUE REFERENCES companies(id), idem uuid NOT NULL, fee bigint NOT NULL CHECK(fee>0), tariff_version bigint NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE payment_terminals (
 id uuid PRIMARY KEY, merchant_id uuid NOT NULL REFERENCES merchants(id), idem uuid NOT NULL, name text NOT NULL CHECK(char_length(name) BETWEEN 1 AND 64), fee bigint NOT NULL CHECK(fee>0), tariff_version bigint NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(merchant_id,idem)
);
CREATE TABLE payment_intents (
 id uuid PRIMARY KEY, terminal_id uuid NOT NULL REFERENCES payment_terminals(id), idem uuid NOT NULL,
 amount bigint NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000), description text NOT NULL CHECK(char_length(description) BETWEEN 1 AND 120),
 status text NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','authorized','captured','cancelled','expired','refunded')),
 card_id uuid REFERENCES virtual_cards(id), buyer uuid REFERENCES users(id), hold_account uuid UNIQUE REFERENCES accounts(id),
 created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz NOT NULL DEFAULT (now()+interval '15 minutes'), changed_at timestamptz NOT NULL DEFAULT now(), UNIQUE(terminal_id,idem),
 CHECK((card_id IS NULL)=(buyer IS NULL) AND (buyer IS NULL)=(hold_account IS NULL)),
 CHECK(status NOT IN ('authorized','captured','refunded') OR buyer IS NOT NULL)
);
CREATE INDEX payment_intents_expiry ON payment_intents(expires_at) WHERE status IN ('pending','authorized');
CREATE INDEX payment_intents_buyer ON payment_intents(buyer);
CREATE TABLE payment_events (
 id uuid PRIMARY KEY, payment_id uuid NOT NULL REFERENCES payment_intents(id), action text NOT NULL, actor uuid REFERENCES users(id), journal_id uuid UNIQUE REFERENCES journal(id), created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(payment_id,action)
);
GRANT SELECT ON merchants,payment_terminals,payment_intents,payment_events TO velora_runtime;
-- Internal helper, never granted to runtime. Caller validates ownership and state under the global ledger lock.
CREATE FUNCTION network_post(j uuid,e text,corr uuid,u uuid,src uuid,dst uuid,n bigint) RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 IF n NOT BETWEEN 1 AND 1000000000000 OR src=dst OR NOT EXISTS(SELECT 1 FROM account_balances WHERE id=src AND book='velora' AND currency='SIM:VLR' AND kind IN ('deposit','fund') AND balance>=n) OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=dst AND book='velora' AND currency='SIM:VLR' AND kind IN ('deposit','fund')) THEN RAISE EXCEPTION 'invalid network posting'; END IF;
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(j,'velora','SIM:VLR',e,corr,u);
 INSERT INTO postings(journal_id,account_id,book,currency,amount) VALUES(j,src,'velora','SIM:VLR',-n),(j,dst,'velora','SIM:VLR',n);
END $$;
REVOKE ALL ON FUNCTION network_post(uuid,text,uuid,uuid,uuid,uuid,bigint) FROM PUBLIC;
CREATE FUNCTION network_register(u uuid,k uuid,target uuid,v bigint,n text,typ text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE ca uuid; fee bigint; current_v bigint; mid uuid; old_m merchants%ROWTYPE; old_t payment_terminals%ROWTYPE; rid uuid:=gen_random_uuid(); jid uuid:=gen_random_uuid();
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF typ='merchant' THEN
  SELECT account_id INTO ca FROM companies WHERE id=target AND founder=u;
  IF ca IS NULL THEN RETURN jsonb_build_object('error','company_not_found'); END IF;
  SELECT * INTO old_m FROM merchants WHERE company_id=target;
  IF FOUND THEN
   IF old_m.idem=k AND old_m.tariff_version=v THEN RETURN jsonb_build_object('id',old_m.id,'replayed',true); END IF;
   RETURN jsonb_build_object('error','merchant_exists');
  END IF;
 ELSIF typ='terminal' THEN
  SELECT c.account_id,m.id INTO ca,mid FROM merchants m JOIN companies c ON c.id=m.company_id WHERE m.id=target AND c.founder=u;
  IF ca IS NULL THEN RETURN jsonb_build_object('error','merchant_not_found'); END IF;
  IF n IS NULL OR char_length(n) NOT BETWEEN 1 AND 64 OR n<>btrim(n) OR n ~ '[[:cntrl:]]' THEN RETURN jsonb_build_object('error','invalid_name'); END IF;
  SELECT * INTO old_t FROM payment_terminals WHERE merchant_id=mid AND idem=k;
  IF FOUND THEN
   IF old_t.name<>n OR old_t.tariff_version<>v THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
   RETURN jsonb_build_object('id',old_t.id,'replayed',true);
  END IF;
  IF (SELECT count(*) FROM payment_terminals WHERE merchant_id=mid)>=50 THEN RETURN jsonb_build_object('error','terminal_limit'); END IF;
 ELSE RETURN jsonb_build_object('error','invalid_action'); END IF;
 SELECT value INTO current_v FROM settings WHERE key='network_tariff_version';
 SELECT value INTO fee FROM settings WHERE key=typ||'_fee_minor';
 IF v IS DISTINCT FROM current_v THEN RETURN jsonb_build_object('error','tariff_changed'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 IF (SELECT balance FROM account_balances WHERE id=ca)<fee THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 PERFORM network_post(jid,typ||'_fee',rid,u,ca,'00000000-0000-4000-8000-000000000005',fee);
 IF typ='merchant' THEN INSERT INTO merchants(id,company_id,idem,fee,tariff_version) VALUES(rid,target,k,fee,v);
 ELSE INSERT INTO payment_terminals(id,merchant_id,idem,name,fee,tariff_version) VALUES(rid,mid,k,n,fee,v); END IF;
 INSERT INTO outbox(id,event_type,payload) VALUES(jid,typ||'_registered',jsonb_build_object('id',rid));
 RETURN jsonb_build_object('id',rid,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION network_register(uuid,uuid,uuid,bigint,text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION network_register(uuid,uuid,uuid,bigint,text,text) TO velora_runtime;
CREATE FUNCTION create_payment(u uuid,k uuid,t uuid,n bigint,d text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old payment_intents%ROWTYPE; pid uuid:=gen_random_uuid(); eid uuid:=gen_random_uuid();
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF NOT EXISTS(SELECT 1 FROM payment_terminals pt JOIN merchants m ON m.id=pt.merchant_id JOIN companies c ON c.id=m.company_id WHERE pt.id=t AND c.founder=u) THEN RETURN jsonb_build_object('error','terminal_not_found'); END IF;
 IF n IS NULL OR n NOT BETWEEN 1 AND 1000000000000 OR d IS NULL OR char_length(d) NOT BETWEEN 1 AND 120 OR d ~ '[[:cntrl:]]' THEN RETURN jsonb_build_object('error','invalid_payment'); END IF;
 SELECT * INTO old FROM payment_intents WHERE terminal_id=t AND idem=k;
 IF FOUND THEN
  IF old.amount<>n OR old.description<>d THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status',old.status,'replayed',true);
 END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='acquiring' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 INSERT INTO payment_intents(id,terminal_id,idem,amount,description) VALUES(pid,t,k,n,d);
 INSERT INTO payment_events(id,payment_id,action,actor) VALUES(eid,pid,'created',u);
 INSERT INTO outbox(id,event_type,payload) VALUES(eid,'payment_created',jsonb_build_object('payment_id',pid));
 RETURN jsonb_build_object('id',pid,'status','pending','replayed',false);
END $$;
REVOKE ALL ON FUNCTION create_payment(uuid,uuid,uuid,bigint,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION create_payment(uuid,uuid,uuid,bigint,text) TO velora_runtime;
-- A payment may be authorized once. Explicit customer confirmation includes the immutable amount.
CREATE FUNCTION payment_step(u uuid,pid uuid,act text,card uuid,expected bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE p payment_intents%ROWTYPE; owner uuid; ca uuid; buyer_account uuid; hold uuid; jid uuid; eid uuid:=gen_random_uuid(); next_status text;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT * INTO p FROM payment_intents WHERE id=pid;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','payment_not_found'); END IF;
 SELECT c.founder,c.account_id INTO owner,ca FROM payment_terminals t JOIN merchants m ON m.id=t.merchant_id JOIN companies c ON c.id=m.company_id WHERE t.id=p.terminal_id;
 IF act='authorize' THEN
  IF u IS NULL OR expected IS DISTINCT FROM p.amount THEN RETURN jsonb_build_object('error','invalid_payment'); END IF;
  IF p.buyer=u AND p.card_id=card THEN RETURN jsonb_build_object('id',pid,'status',p.status,'replayed',true); END IF;
  IF p.status<>'pending' OR p.expires_at<=clock_timestamp() THEN RETURN jsonb_build_object('error','payment_unavailable'); END IF;
  SELECT a.id INTO buyer_account FROM virtual_cards vc JOIN accounts a ON a.id=vc.account_id WHERE vc.id=card AND vc.owner_id=u AND vc.status='active' AND vc.expires_at>clock_timestamp() AND a.owner_id=u AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR';
  IF buyer_account IS NULL THEN RETURN jsonb_build_object('error','card_unavailable'); END IF;
  IF (SELECT count(*) FROM institution_licenses WHERE institution_id='velora' AND kind IN ('acquiring','card_issuance') AND status='active')<>2 THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
  IF (SELECT balance FROM account_balances WHERE id=buyer_account)<p.amount THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
  hold:=gen_random_uuid(); jid:=gen_random_uuid();
  INSERT INTO accounts(id,book,currency,kind) VALUES(hold,'velora','SIM:VLR','fund');
  PERFORM network_post(jid,'payment_hold',pid,u,buyer_account,hold,p.amount);
  UPDATE payment_intents SET buyer=u,card_id=card,hold_account=hold WHERE id=pid;
  next_status:='authorized';
 ELSE
  IF act='expire' THEN
   IF u IS NOT NULL OR p.expires_at>clock_timestamp() OR p.status NOT IN ('pending','authorized') THEN RETURN jsonb_build_object('error','payment_unavailable'); END IF;
   next_status:='expired';
  ELSIF act='cancel' THEN
   IF u IS NULL OR (u IS DISTINCT FROM owner AND u IS DISTINCT FROM p.buyer) THEN RETURN jsonb_build_object('error','payment_not_found'); END IF;
   next_status:='cancelled';
  ELSIF act IN ('capture','refund') THEN
   IF u IS DISTINCT FROM owner THEN RETURN jsonb_build_object('error','payment_not_found'); END IF;
   next_status:=CASE WHEN act='capture' THEN 'captured' ELSE 'refunded' END;
  ELSE RETURN jsonb_build_object('error','invalid_action'); END IF;
  IF EXISTS(SELECT 1 FROM payment_events WHERE payment_id=pid AND action=next_status) THEN RETURN jsonb_build_object('id',pid,'status',p.status,'replayed',true); END IF;
  IF act='capture' AND (p.status<>'authorized' OR p.expires_at<=clock_timestamp()) OR act='refund' AND p.status<>'captured' OR act='cancel' AND p.status NOT IN ('pending','authorized') THEN RETURN jsonb_build_object('error','payment_unavailable'); END IF;
  IF p.buyer IS NOT NULL THEN SELECT account_id INTO buyer_account FROM virtual_cards WHERE id=p.card_id; END IF;
  IF act='capture' THEN jid:=gen_random_uuid(); PERFORM network_post(jid,'payment_capture',pid,u,p.hold_account,ca,p.amount);
  ELSIF act='refund' THEN
   IF (SELECT balance FROM account_balances WHERE id=ca)<p.amount THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
   jid:=gen_random_uuid(); PERFORM network_post(jid,'payment_refund',pid,u,ca,buyer_account,p.amount);
  ELSIF p.status='authorized' THEN jid:=gen_random_uuid(); PERFORM network_post(jid,'payment_release',pid,u,p.hold_account,buyer_account,p.amount); END IF;
 END IF;
 UPDATE payment_intents SET status=next_status,changed_at=clock_timestamp() WHERE id=pid;
 INSERT INTO payment_events(id,payment_id,action,actor,journal_id) VALUES(eid,pid,next_status,u,jid);
 INSERT INTO outbox(id,event_type,payload) VALUES(eid,'payment_'||next_status,jsonb_build_object('payment_id',pid));
 RETURN jsonb_build_object('id',pid,'status',next_status,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION payment_step(uuid,uuid,text,uuid,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION payment_step(uuid,uuid,text,uuid,bigint) TO velora_runtime;
CREATE FUNCTION expire_payments() RETURNS integer LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE pid uuid; n integer:=0;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 FOR pid IN SELECT id FROM payment_intents WHERE status IN ('pending','authorized') AND expires_at<=clock_timestamp() ORDER BY expires_at,id LIMIT 100 LOOP
  PERFORM payment_step(NULL,pid,'expire',NULL,NULL); n:=n+1;
 END LOOP;
 RETURN n;
END $$;
REVOKE ALL ON FUNCTION expire_payments() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION expire_payments() TO velora_runtime;
