-- v0.6: funded, same-bank spot market; whole base lots, integer quote minor price per lot.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade'));
CREATE TABLE currency_reference (currency text PRIMARY KEY REFERENCES currencies(code), reference_note text NOT NULL);
INSERT INTO currency_reference VALUES ('SIM:VLR','Игровой ценовой ориентир: 1 VLR имеет примерно покупательную способность 1 USD. Не курс, не привязка, не конвертация.');
CREATE TABLE fx_reserves (currency text PRIMARY KEY REFERENCES currencies(code),asset uuid UNIQUE NOT NULL REFERENCES accounts(id),liability uuid UNIQUE NOT NULL REFERENCES accounts(id));
CREATE TABLE fx_markets (id text PRIMARY KEY,base text NOT NULL REFERENCES currencies(code),quote text NOT NULL REFERENCES currencies(code),active boolean NOT NULL DEFAULT true, CHECK(base<>quote), UNIQUE(base,quote));
INSERT INTO fx_markets(id,base,quote) VALUES ('NVA-VLR','SIM:NVA','SIM:VLR'),('ELN-VLR','SIM:ELN','SIM:VLR');
CREATE TABLE fx_orders (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), seq bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
 actor uuid REFERENCES users(id), idem uuid NOT NULL, market text NOT NULL REFERENCES fx_markets(id),
 side text NOT NULL CHECK(side IN ('buy','sell')), tif text NOT NULL CHECK(tif IN ('GTC','IOC')),
 price bigint NOT NULL CHECK(price BETWEEN 1 AND 100000000), lots bigint NOT NULL CHECK(lots BETWEEN 1 AND 1000000),
 remaining bigint NOT NULL CHECK(remaining BETWEEN 0 AND lots),
 source uuid NOT NULL REFERENCES accounts(id), destination uuid NOT NULL REFERENCES accounts(id), hold uuid UNIQUE NOT NULL REFERENCES accounts(id),
 status text NOT NULL CHECK(status IN ('open','filled','cancelled')), created_at timestamptz NOT NULL DEFAULT now(),
 UNIQUE(actor,idem), CHECK((status='filled')=(remaining=0)), CHECK(source<>destination)
);
CREATE INDEX fx_order_priority ON fx_orders(market,side,price,seq) WHERE status='open';
CREATE TABLE fx_trades (id uuid PRIMARY KEY,seq bigint GENERATED ALWAYS AS IDENTITY UNIQUE, market text NOT NULL REFERENCES fx_markets(id),maker uuid NOT NULL REFERENCES fx_orders(id),taker uuid NOT NULL REFERENCES fx_orders(id),price bigint NOT NULL CHECK(price>0),lots bigint NOT NULL CHECK(lots>0),created_at timestamptz NOT NULL DEFAULT now(),CHECK(maker<>taker));
GRANT SELECT ON currency_reference,fx_reserves,fx_markets,fx_orders,fx_trades TO velora_runtime;
-- New monetary bases are issued exactly once by their own central banks. NPC inventory is funded, not fictional volume.
DO $$ DECLARE c text; cb text; eq uuid; asset uuid; liability uuid; inventory uuid; vlr uuid; h uuid; market_id text; p bigint; side_name text; src uuid; dst uuid; n bigint; corr uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 FOR c,cb,market_id,p IN SELECT * FROM (VALUES ('SIM:NVA','cb-nva','NVA-VLR',200::bigint),('SIM:ELN','cb-eln','ELN-VLR',500::bigint)) t LOOP
  eq:=gen_random_uuid();asset:=gen_random_uuid();liability:=gen_random_uuid();inventory:=gen_random_uuid();vlr:=gen_random_uuid();corr:=gen_random_uuid();
  INSERT INTO accounts(id,book,currency,kind) VALUES(eq,cb,c,'equity'),(liability,cb,c,'reserve_liability'),(asset,'velora',c,'reserve_asset'),(inventory,'velora',c,'fund'),(vlr,'velora','SIM:VLR','fund');
  INSERT INTO fx_reserves VALUES(c,asset,liability);
  PERFORM regulated_pair(cb,c,'genesis',corr,NULL,eq,liability,100000000);
  PERFORM regulated_pair('velora',c,'genesis',corr,NULL,asset,inventory,100000000);
  n:=least(10000000,(SELECT balance/100 FROM account_balances WHERE id='00000000-0000-4000-8000-000000000004'));
  IF n>0 THEN PERFORM regulated_pair('velora','SIM:VLR','fx_funding',corr,NULL,'00000000-0000-4000-8000-000000000004',vlr,n); END IF;
  -- 10,000 lots on the ask; bid inventory limited to available VLR. Quotes are real orders, no synthetic trades.
  FOR side_name IN SELECT unnest(ARRAY['buy','sell']) LOOP
   IF side_name='buy' THEN src:=vlr;dst:=inventory;n:=least(10000,(SELECT balance/(p-5) FROM account_balances WHERE id=vlr)); ELSE src:=inventory;dst:=vlr;n:=10000; END IF;
   IF n>0 THEN
    h:=gen_random_uuid();corr:=gen_random_uuid();
    INSERT INTO accounts(id,book,currency,kind) SELECT h,'velora',currency,'fund' FROM accounts WHERE id=src;
    INSERT INTO fx_orders(id,actor,idem,market,side,tif,price,lots,remaining,source,destination,hold,status) VALUES(corr,NULL,gen_random_uuid(),market_id,side_name,'GTC',CASE WHEN side_name='buy' THEN p-5 ELSE p+5 END,n,n,src,dst,h,'open');
    PERFORM regulated_pair('velora',CASE WHEN side_name='buy' THEN 'SIM:VLR' ELSE c END,'fx_hold',corr,NULL,src,h,n*CASE WHEN side_name='buy' THEN p-5 ELSE 100 END);
   END IF;
  END LOOP;
 END LOOP;
END $$;
CREATE FUNCTION open_fx_wallet(u uuid,c text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE a uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF c IS NULL OR c NOT IN ('SIM:VLR','SIM:NVA','SIM:ELN') THEN RETURN jsonb_build_object('error','invalid_currency'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT id INTO a FROM accounts WHERE owner_id=u AND book='velora' AND currency=c AND kind='deposit';
 IF FOUND THEN RETURN jsonb_build_object('id',a,'currency',c,'replayed',true); END IF;
 a:=gen_random_uuid(); INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(a,'velora',c,u,'deposit');
 RETURN jsonb_build_object('id',a,'currency',c,'replayed',false);
END $$;
-- Only private domain functions can use holds. A cancelled order retains remaining lots for audit.
CREATE FUNCTION fx_release_order(o fx_orders,u uuid) RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE n bigint; c text;
BEGIN
 SELECT balance,currency INTO n,c FROM account_balances WHERE id=o.hold;
 IF n>0 THEN PERFORM regulated_pair('velora',c,'fx_release',o.id,u,o.hold,o.source,n); END IF;
 UPDATE fx_orders SET status='cancelled' WHERE id=o.id AND status='open';
END $$;
REVOKE ALL ON FUNCTION fx_release_order(fx_orders,uuid) FROM PUBLIC;
CREATE FUNCTION place_fx_order(u uuid,k uuid,m text,s text,t text,p bigint,q bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE market_row fx_markets%ROWTYPE; o fx_orders%ROWTYPE; maker_order fx_orders%ROWTYPE; buyer fx_orders%ROWTYPE; seller fx_orders%ROWTYPE; sc text; dc text; src uuid; dst uuid; h uuid:=gen_random_uuid(); oid uuid:=gen_random_uuid(); trade_id uuid; n bigint; cost bigint; improvement bigint; reserve_n bigint; self_block boolean:=false;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR s IS NULL OR s NOT IN ('buy','sell') OR t IS NULL OR t NOT IN ('GTC','IOC') OR p IS NULL OR p NOT BETWEEN 1 AND 100000000 OR q IS NULL OR q NOT BETWEEN 1 AND 1000000 OR p*q>1000000000000 THEN RETURN jsonb_build_object('error','invalid_order'); END IF;
 SELECT * INTO o FROM fx_orders WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF (o.market,o.side,o.tif,o.price,o.lots) IS DISTINCT FROM (m,s,t,p,q) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',o.id,'status',o.status,'remaining_lots',o.remaining::text,'replayed',true);
 END IF;
 SELECT * INTO market_row FROM fx_markets WHERE id=m AND active;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','market_unavailable'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 IF (SELECT count(*) FROM fx_orders WHERE actor=u AND status='open')>=50 OR (SELECT count(*) FROM fx_orders WHERE market=m AND status='open')>=500 THEN RETURN jsonb_build_object('error','order_limit'); END IF;
 sc:=CASE WHEN s='buy' THEN market_row.quote ELSE market_row.base END;dc:=CASE WHEN s='buy' THEN market_row.base ELSE market_row.quote END;
 SELECT id INTO src FROM accounts WHERE owner_id=u AND book='velora' AND currency=sc AND kind='deposit';
 SELECT id INTO dst FROM accounts WHERE owner_id=u AND book='velora' AND currency=dc AND kind='deposit';
 IF src IS NULL OR dst IS NULL THEN RETURN jsonb_build_object('error','wallet_required'); END IF;
 reserve_n:=q*CASE WHEN s='buy' THEN p ELSE 100 END;
 IF (SELECT balance FROM account_balances WHERE id=src)<reserve_n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 INSERT INTO accounts(id,book,currency,kind) VALUES(h,'velora',sc,'fund');
 INSERT INTO fx_orders(id,actor,idem,market,side,tif,price,lots,remaining,source,destination,hold,status) VALUES(oid,u,k,m,s,t,p,q,q,src,dst,h,'open') RETURNING * INTO o;
 PERFORM regulated_pair('velora',sc,'fx_hold',oid,u,src,h,reserve_n);
 WHILE o.remaining>0 LOOP
  SELECT * INTO maker_order FROM fx_orders f WHERE f.market=m AND f.side<>s AND f.status='open' AND (CASE WHEN s='buy' THEN f.price<=p ELSE f.price>=p END) ORDER BY CASE WHEN s='buy' THEN f.price ELSE -f.price END,f.seq LIMIT 1;
  EXIT WHEN NOT FOUND;
  IF maker_order.actor=u THEN self_block:=true;EXIT; END IF;
  n:=least(o.remaining,maker_order.remaining);cost:=n*maker_order.price;trade_id:=gen_random_uuid();
  IF s='buy' THEN buyer:=o;seller:=maker_order; ELSE buyer:=maker_order;seller:=o; END IF;
  -- Both legs and any price improvement commit together; each currency balances independently.
  PERFORM regulated_pair('velora',market_row.base,'fx_trade',trade_id,u,seller.hold,buyer.destination,n*100);
  PERFORM regulated_pair('velora',market_row.quote,'fx_trade',trade_id,u,buyer.hold,seller.destination,cost);
  improvement:=n*(buyer.price-maker_order.price);
  IF improvement>0 THEN PERFORM regulated_pair('velora',market_row.quote,'fx_release',trade_id,u,buyer.hold,buyer.source,improvement); END IF;
  UPDATE fx_orders SET remaining=remaining-n,status=CASE WHEN remaining=n THEN 'filled' ELSE 'open' END WHERE id=maker_order.id;
  UPDATE fx_orders SET remaining=remaining-n,status=CASE WHEN remaining=n THEN 'filled' ELSE 'open' END WHERE id=o.id RETURNING * INTO o;
  INSERT INTO fx_trades(id,market,maker,taker,price,lots) VALUES(trade_id,m,maker_order.id,oid,maker_order.price,n);
  INSERT INTO outbox(id,event_type,payload) VALUES(trade_id,'fx_trade',jsonb_build_object('trade_id',trade_id,'market',m));
 END LOOP;
 IF o.remaining>0 AND (t='IOC' OR self_block) THEN PERFORM fx_release_order(o,u);o.status:='cancelled'; END IF;
 INSERT INTO outbox(id,event_type,payload) VALUES(oid,'fx_order',jsonb_build_object('id',oid,'status',o.status));
 RETURN jsonb_build_object('id',oid,'status',o.status,'remaining_lots',o.remaining::text,'replayed',false);
END $$;
CREATE FUNCTION cancel_fx_order(u uuid,oid uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE o fx_orders%ROWTYPE;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT * INTO o FROM fx_orders WHERE id=oid AND actor=u;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','order_not_found'); END IF;
 IF o.status='cancelled' THEN RETURN jsonb_build_object('id',oid,'status','cancelled','replayed',true); END IF;
 IF o.status<>'open' THEN RETURN jsonb_build_object('error','order_final'); END IF;
 PERFORM fx_release_order(o,u);
 INSERT INTO outbox(id,event_type,payload) VALUES(gen_random_uuid(),'fx_cancel',jsonb_build_object('id',oid));
 RETURN jsonb_build_object('id',oid,'status','cancelled','replayed',false);
END $$;
-- Deferred consistency check for per-order collateral and foreign monetary bases.
CREATE FUNCTION check_fx_hold() RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE o fx_orders%ROWTYPE; b bigint;
BEGIN
 IF TG_TABLE_NAME='fx_orders' THEN SELECT * INTO o FROM fx_orders WHERE id=NEW.id; ELSE SELECT * INTO o FROM fx_orders WHERE hold=NEW.account_id; END IF;
 IF NOT FOUND THEN RETURN NULL; END IF;
 SELECT balance INTO b FROM account_balances WHERE id=o.hold;
 IF b IS DISTINCT FROM (CASE WHEN o.status='open' THEN o.remaining*CASE WHEN o.side='buy' THEN o.price ELSE 100 END ELSE 0 END) THEN RAISE EXCEPTION 'fx collateral mismatch'; END IF;
 RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER fx_hold_posting AFTER INSERT ON postings DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_fx_hold();
CREATE CONSTRAINT TRIGGER fx_hold_order AFTER INSERT OR UPDATE ON fx_orders DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_fx_hold();
REVOKE ALL ON FUNCTION open_fx_wallet(uuid,text),place_fx_order(uuid,uuid,text,text,text,bigint,bigint),cancel_fx_order(uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION open_fx_wallet(uuid,text),place_fx_order(uuid,uuid,text,text,text,bigint,bigint),cancel_fx_order(uuid,uuid) TO velora_runtime;
CREATE FUNCTION check_foreign_reserve() RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r record;
BEGIN
 FOR r IN SELECT a.balance AS asset,l.balance AS liability FROM fx_reserves f JOIN account_balances a ON a.id=f.asset JOIN account_balances l ON l.id=f.liability WHERE NEW.account_id IN (f.asset,f.liability) LOOP
  IF r.asset>0 OR r.liability<0 OR r.asset::numeric+r.liability::numeric<>0 THEN RAISE EXCEPTION 'foreign reserve mismatch'; END IF;
 END LOOP;
 RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER foreign_reserve_integrity AFTER INSERT ON postings DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION check_foreign_reserve();
-- Price calibration examples only; not live quotes or a store. Maintain in data, not the UI.
CREATE TABLE price_benchmarks (id text PRIMARY KEY, label text NOT NULL, currency text NOT NULL REFERENCES currencies(code), amount_minor bigint NOT NULL CHECK(amount_minor>0));
INSERT INTO price_benchmarks VALUES ('coffee','Кофе (виртуальный)','SIM:VLR',450),('meal','Обед (виртуальный)','SIM:VLR',1200),('transport','Поездка (виртуальная)','SIM:VLR',250),('electronics','Бюджетное устройство (виртуальное)','SIM:VLR',30000);
GRANT SELECT ON price_benchmarks TO velora_runtime;
