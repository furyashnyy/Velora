-- v0.14: internal cash vouchers, never physical or central-bank cash.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade','savings_funding','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','job_hold','job_pay','job_release','shop_purchase','cb_issue','cb_withdraw','share_listing_fee','share_primary','share_secondary','cashback','atm_withdraw','atm_deposit'));
CREATE TABLE atm_machines (
 id text PRIMARY KEY, label text NOT NULL, capacity bigint NOT NULL CHECK(capacity>0),
 daily_limit bigint NOT NULL CHECK(daily_limit>0), active boolean NOT NULL DEFAULT true
);
INSERT INTO atm_machines VALUES('velora-demo','Velora ATM · демонстрационный',5000000,100000,true);
CREATE TABLE atm_wallets (
 user_id uuid PRIMARY KEY REFERENCES users(id), account_id uuid NOT NULL UNIQUE REFERENCES accounts(id)
);
CREATE TABLE atm_moves (
 id uuid PRIMARY KEY, actor uuid NOT NULL REFERENCES users(id), idem uuid NOT NULL,
 machine text NOT NULL REFERENCES atm_machines(id), direction text NOT NULL CHECK(direction IN ('withdraw','deposit')),
 amount bigint NOT NULL CHECK(amount BETWEEN 100 AND 100000000 AND amount%100=0),
 day date NOT NULL, created_at timestamptz NOT NULL DEFAULT clock_timestamp(), UNIQUE(actor,idem)
);
CREATE INDEX atm_moves_actor_time ON atm_moves(actor,created_at DESC);
CREATE INDEX atm_moves_machine ON atm_moves(machine);
CREATE INDEX atm_moves_daily ON atm_moves(actor,day) WHERE direction='withdraw';
CREATE TRIGGER immutable_atm_moves BEFORE UPDATE OR DELETE ON atm_moves FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE FUNCTION atm_stock(m text) RETURNS bigint LANGUAGE sql STABLE SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT a.capacity-COALESCE((SELECT sum(CASE WHEN x.direction='withdraw' THEN x.amount ELSE -x.amount END)::bigint FROM atm_moves x WHERE x.machine=a.id),0) FROM atm_machines a WHERE a.id=m
$$;
REVOKE ALL ON FUNCTION atm_stock(text) FROM PUBLIC;
CREATE FUNCTION atm_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('simulation',true,'currency','SIM:VLR',
 'wallet_minor',COALESCE((SELECT b.balance FROM atm_wallets w JOIN account_balances b ON b.id=w.account_id WHERE w.user_id=u),0)::text,
 'account_minor',(SELECT balance::text FROM account_balances WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit'),
 'withdrawn_today_minor',COALESCE((SELECT sum(amount) FROM atm_moves WHERE actor=u AND direction='withdraw' AND day=(now() AT TIME ZONE 'UTC')::date),0)::text,
 'machines',COALESCE((SELECT jsonb_agg(jsonb_build_object('id',id,'label',label,'stock_minor',atm_stock(id)::text,'daily_limit_minor',daily_limit::text) ORDER BY id) FROM atm_machines WHERE active),'[]'::jsonb),
 'items',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC,x.id DESC) FROM (SELECT id,machine,direction,amount::text AS amount_minor,created_at FROM atm_moves WHERE actor=u ORDER BY created_at DESC,id DESC LIMIT 100)x),'[]'::jsonb))
$$;
CREATE FUNCTION atm_move(u uuid,k uuid,m text,d text,n bigint) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old atm_moves%ROWTYPE; machine_row atm_machines%ROWTYPE; deposit_id uuid; wallet_id uuid; available bigint; stock bigint; today date; iid uuid:=gen_random_uuid();
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF u IS NULL OR k IS NULL OR m IS NULL OR d IS NULL OR d NOT IN ('withdraw','deposit') OR n IS NULL OR n NOT BETWEEN 100 AND 100000000 OR n%100<>0 THEN RETURN jsonb_build_object('error','invalid_atm_amount'); END IF;
 SELECT * INTO old FROM atm_moves WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF (old.machine,old.direction,old.amount) IS DISTINCT FROM (m,d,n) THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status','settled','replayed',true);
 END IF;
 SELECT * INTO machine_row FROM atm_machines WHERE id=m AND active;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','atm_unavailable'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='deposit' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 SELECT id,balance INTO deposit_id,available FROM account_balances WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF NOT FOUND THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 SELECT account_id INTO wallet_id FROM atm_wallets WHERE user_id=u;
 stock:=atm_stock(m); today:=(clock_timestamp() AT TIME ZONE 'UTC')::date;
 IF d='withdraw' THEN
  IF n>available THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
  IF n>stock THEN RETURN jsonb_build_object('error','atm_stock'); END IF;
  IF n+COALESCE((SELECT sum(amount) FROM atm_moves WHERE actor=u AND direction='withdraw' AND day=today),0)>machine_row.daily_limit THEN RETURN jsonb_build_object('error','atm_daily_limit'); END IF;
  IF wallet_id IS NULL THEN
   wallet_id:=gen_random_uuid(); INSERT INTO accounts(id,book,currency,kind) VALUES(wallet_id,'velora','SIM:VLR','fund');
   INSERT INTO atm_wallets VALUES(u,wallet_id);
  END IF;
  PERFORM regulated_pair('velora','SIM:VLR','atm_withdraw',iid,u,deposit_id,wallet_id,n);
 ELSE
  IF wallet_id IS NULL OR COALESCE((SELECT balance FROM account_balances WHERE id=wallet_id),0)<n THEN RETURN jsonb_build_object('error','insufficient_cash'); END IF;
  IF n>machine_row.capacity-stock THEN RETURN jsonb_build_object('error','atm_capacity'); END IF;
  PERFORM regulated_pair('velora','SIM:VLR','atm_deposit',iid,u,wallet_id,deposit_id,n);
 END IF;
 INSERT INTO atm_moves(id,actor,idem,machine,direction,amount,day) VALUES(iid,u,k,m,d,n,today);
 INSERT INTO outbox(id,event_type,payload) VALUES(iid,'atm_'||d,jsonb_build_object('id',iid,'amount_minor',n::text,'machine',m));
 RETURN jsonb_build_object('id',iid,'status','settled','replayed',false);
END $$;
REVOKE ALL ON FUNCTION atm_snapshot(uuid),atm_move(uuid,uuid,text,text,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION atm_snapshot(uuid),atm_move(uuid,uuid,text,text,bigint) TO velora_runtime;
ALTER TABLE session_events DROP CONSTRAINT session_events_kind_check;
ALTER TABLE session_events ADD CONSTRAINT session_events_kind_check CHECK(kind IN ('login','ended','password_changed'));
-- Compare-and-swap password and revoke sessions/API keys under the same access lock.
-- Login must also check the verified hash under this lock, preventing old-password races.
CREATE FUNCTION login_verified(u uuid,expected text,t bytea) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 IF NOT EXISTS(SELECT 1 FROM users WHERE id=u AND password_hash=expected) OR t IS NULL OR octet_length(t)<>32 THEN RETURN false; END IF;
 INSERT INTO sessions(token_hash,user_id,expires_at) VALUES(t,u,clock_timestamp()+interval '1 hour'); RETURN true;
END $$;
CREATE FUNCTION password_replace(u uuid,h bytea,expected text,replacement text) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE sid uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 IF replacement IS NULL OR replacement=expected OR replacement NOT LIKE '$argon2id$%' OR length(replacement)>256 THEN RETURN false; END IF;
 SELECT id INTO sid FROM sessions WHERE token_hash=h AND user_id=u AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN false; END IF;
 UPDATE users SET password_hash=replacement WHERE id=u AND password_hash=expected;
 IF NOT FOUND THEN RETURN false; END IF;
 DELETE FROM sessions WHERE user_id=u;
 UPDATE developer_keys SET revoked_at=clock_timestamp() WHERE user_id=u AND revoked_at IS NULL;
 INSERT INTO session_events(user_id,session_id,kind) VALUES(u,sid,'password_changed');
 RETURN true;
END $$;
REVOKE ALL ON FUNCTION login_verified(uuid,text,bytea),password_replace(uuid,bytea,text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION login_verified(uuid,text,bytea),password_replace(uuid,bytea,text,text) TO velora_runtime;
