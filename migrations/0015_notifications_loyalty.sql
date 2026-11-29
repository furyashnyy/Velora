-- A private read model over committed domain events. No financial operation depends on delivery.
CREATE INDEX journal_recent ON journal(created_at DESC,id);
CREATE VIEW inbox_events AS
 SELECT a.owner_id AS recipient,'ledger:'||j.id||':'||a.id AS event_id,'finance'::text AS category,j.event_type AS kind,j.created_at,p.amount::text AS amount_minor,j.currency,NULL::uuid AS ticket
 FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id IS NOT NULL
 UNION ALL
 SELECT t.owner_id,'support:'||m.id,'support','support_reply',m.created_at,NULL,NULL,t.id
 FROM support_messages m JOIN support_tickets t ON t.id=m.ticket WHERE m.sender_kind='agent';
CREATE TABLE inbox_read(recipient uuid NOT NULL REFERENCES users(id),event_id text NOT NULL CHECK(char_length(event_id)<=100),read_at timestamptz NOT NULL DEFAULT now(),PRIMARY KEY(recipient,event_id));
CREATE FUNCTION inbox_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('unread',(SELECT count(*) FROM inbox_events e WHERE e.recipient=u AND e.created_at>=now()-interval '30 days' AND NOT EXISTS(SELECT 1 FROM inbox_read r WHERE r.recipient=u AND r.event_id=e.event_id)), 'items',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC,x.event_id DESC) FROM (SELECT e.event_id,e.category,e.kind,e.created_at,e.amount_minor,e.currency,e.ticket,(r.event_id IS NOT NULL) AS read FROM inbox_events e LEFT JOIN inbox_read r ON r.recipient=u AND r.event_id=e.event_id WHERE e.recipient=u AND e.created_at>=now()-interval '30 days' ORDER BY e.created_at DESC,e.event_id DESC LIMIT 100)x),'[]'::jsonb))
$$;
CREATE FUNCTION inbox_mark(u uuid,eid text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
BEGIN
 IF eid IS NOT NULL AND NOT EXISTS(SELECT 1 FROM inbox_events e WHERE e.recipient=u AND e.event_id=eid AND e.created_at>=now()-interval '30 days') THEN RETURN jsonb_build_object('error','notification_not_found'); END IF;
 INSERT INTO inbox_read(recipient,event_id) SELECT u,e.event_id FROM inbox_events e WHERE e.recipient=u AND e.created_at>=now()-interval '30 days' AND (eid IS NULL OR e.event_id=eid) ON CONFLICT DO NOTHING;
 RETURN jsonb_build_object('ok',true);
END $$;
REVOKE ALL ON FUNCTION inbox_snapshot(uuid),inbox_mark(uuid,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION inbox_snapshot(uuid),inbox_mark(uuid,text) TO velora_runtime;
-- Cashback is an explicit, once-per-receipt claim. NPC merchant funds it from settled sales, not emission.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release','merchant_fee','terminal_fee','payment_hold','payment_capture','payment_release','payment_refund','progression_funding','daily_grant','bank_activation','rtgs','fx_funding','fx_hold','fx_release','fx_trade','savings_funding','savings_open','savings_interest_hold','savings_close','savings_interest','savings_interest_release','loan_issue','loan_principal','loan_interest','job_hold','job_pay','job_release','shop_purchase','cb_issue','cb_withdraw','share_listing_fee','share_primary','share_secondary','cashback'));
CREATE TABLE loyalty_policy(version bigint PRIMARY KEY CHECK(version>0),starts_at timestamptz UNIQUE NOT NULL,rate_bps integer NOT NULL CHECK(rate_bps BETWEEN 0 AND 1000),daily_cap bigint NOT NULL CHECK(daily_cap BETWEEN 1 AND 100000000));
INSERT INTO loyalty_policy VALUES(1,now(),200,1000);
CREATE TABLE cashback_claims(purchase uuid PRIMARY KEY REFERENCES shop_purchases(id),recipient uuid NOT NULL REFERENCES users(id),policy_version bigint NOT NULL REFERENCES loyalty_policy(version),amount bigint NOT NULL CHECK(amount>0),day date NOT NULL,created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX cashback_daily ON cashback_claims(recipient,day);
CREATE TRIGGER immutable_cashback BEFORE UPDATE OR DELETE ON cashback_claims FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE FUNCTION loyalty_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('rate_bps',p.rate_bps,'daily_cap_minor',p.daily_cap::text,'earned_today_minor',COALESCE((SELECT sum(c.amount) FROM cashback_claims c WHERE c.recipient=u AND c.day=(now() AT TIME ZONE 'UTC')::date),0)::text,'earned_total_minor',COALESCE((SELECT sum(c.amount) FROM cashback_claims c WHERE c.recipient=u),0)::text,'items',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.created_at DESC) FROM (SELECT s.id,s.product_label,s.created_at,(s.quantity*s.unit_price)::text AS total_minor,c.amount::text AS claimed_minor,CASE WHEN c.purchase IS NOT NULL THEN 'claimed' WHEN s.created_at<now()-interval '7 days' THEN 'expired' WHEN lp.version IS NULL THEN 'ineligible' WHEN (s.quantity*s.unit_price*lp.rate_bps/10000)=0 THEN 'ineligible' ELSE 'available' END AS status FROM shop_purchases s LEFT JOIN cashback_claims c ON c.purchase=s.id LEFT JOIN LATERAL (SELECT version,rate_bps FROM loyalty_policy WHERE starts_at<=s.created_at ORDER BY starts_at DESC LIMIT 1) lp ON true WHERE s.actor=u ORDER BY s.created_at DESC LIMIT 100)x),'[]'::jsonb)) FROM loyalty_policy p WHERE p.starts_at<=now() ORDER BY p.starts_at DESC LIMIT 1
$$;
CREATE FUNCTION loyalty_claim(u uuid,r uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE s shop_purchases%ROWTYPE; old cashback_claims%ROWTYPE; p loyalty_policy%ROWTYPE; today date; n bigint; dst uuid; src constant uuid:='00000000-0000-4000-8000-000000000008';
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT * INTO s FROM shop_purchases WHERE id=r AND actor=u;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','purchase_not_found'); END IF;
 SELECT * INTO old FROM cashback_claims WHERE purchase=r;
 IF FOUND THEN RETURN jsonb_build_object('amount_minor',old.amount::text,'replayed',true); END IF;
 SELECT * INTO p FROM loyalty_policy WHERE starts_at<=s.created_at ORDER BY starts_at DESC LIMIT 1;
 IF NOT FOUND OR s.created_at<clock_timestamp()-interval '7 days' THEN RETURN jsonb_build_object('error','cashback_unavailable'); END IF;
 today:=(clock_timestamp() AT TIME ZONE 'UTC')::date;
 n:=least(s.quantity*s.unit_price*p.rate_bps/10000,greatest(0,p.daily_cap-COALESCE((SELECT sum(amount) FROM cashback_claims WHERE recipient=u AND day=today),0)))::bigint;
 IF n<=0 THEN RETURN jsonb_build_object('error','cashback_limit'); END IF;
 SELECT id INTO dst FROM accounts WHERE owner_id=u AND book='velora' AND currency='SIM:VLR' AND kind='deposit';
 IF dst IS NULL OR (SELECT balance FROM account_balances WHERE id=src)<n THEN RETURN jsonb_build_object('error','cashback_unavailable'); END IF;
 PERFORM regulated_pair('velora','SIM:VLR','cashback',r,u,src,dst,n);
 INSERT INTO cashback_claims(purchase,recipient,policy_version,amount,day) VALUES(r,u,p.version,n,today);
 RETURN jsonb_build_object('amount_minor',n::text,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION loyalty_snapshot(uuid),loyalty_claim(uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION loyalty_snapshot(uuid),loyalty_claim(uuid,uuid) TO velora_runtime;
