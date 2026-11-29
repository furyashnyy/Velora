-- Personal payment drafts and authorized references. No money or ledger mutations.
CREATE TABLE payment_templates (
 user_id uuid NOT NULL REFERENCES users(id), id uuid NOT NULL DEFAULT gen_random_uuid(),
 label text NOT NULL CHECK(length(btrim(label)) BETWEEN 1 AND 48 AND label !~ '[[:cntrl:]]'),
 recipient uuid NOT NULL REFERENCES accounts(id), amount bigint NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
 updated_at timestamptz NOT NULL DEFAULT clock_timestamp(), PRIMARY KEY(user_id,id), UNIQUE(user_id,label)
);
CREATE TABLE market_watchlist (
 user_id uuid NOT NULL REFERENCES users(id), market text NOT NULL REFERENCES fx_markets(id),
 PRIMARY KEY(user_id,market)
);
REVOKE ALL ON payment_templates,market_watchlist FROM PUBLIC,velora_runtime;
CREATE FUNCTION payment_workspace(h bytea) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 RETURN jsonb_build_object('simulation',true,'templates',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.label,x.id) FROM (SELECT id,label,recipient,amount::text AS amount_minor,updated_at FROM payment_templates WHERE user_id=u)x),'[]'::jsonb),
 'watchlist',COALESCE((SELECT jsonb_agg(market ORDER BY market) FROM market_watchlist WHERE user_id=u),'[]'::jsonb));
END $$;
CREATE FUNCTION payment_workspace_change(h bytea,op text,ref uuid,p_label text,dst uuid,n bigint,m text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; saved uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp() FOR SHARE;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF op='template_set' THEN
  IF p_label IS NULL OR length(btrim(p_label)) NOT BETWEEN 1 AND 48 OR p_label ~ '[[:cntrl:]]' OR n IS NULL OR n NOT BETWEEN 1 AND 1000000000000 OR m IS NOT NULL THEN RETURN jsonb_build_object('error','workspace_invalid'); END IF;
  IF ref IS NOT NULL AND NOT EXISTS(SELECT 1 FROM payment_templates WHERE user_id=u AND id=ref) THEN RETURN jsonb_build_object('error','workspace_not_found'); END IF;
  IF NOT EXISTS(SELECT 1 FROM accounts WHERE id=dst AND owner_id<>u AND kind='deposit' AND book='velora' AND currency='SIM:VLR') THEN RETURN jsonb_build_object('error','recipient_unavailable'); END IF;
  IF EXISTS(SELECT 1 FROM payment_templates WHERE user_id=u AND label=btrim(p_label) AND id IS DISTINCT FROM ref) THEN RETURN jsonb_build_object('error','template_exists'); END IF;
  IF ref IS NULL THEN
   IF (SELECT count(*) FROM payment_templates WHERE user_id=u)>=30 THEN RETURN jsonb_build_object('error','workspace_limit'); END IF;
   INSERT INTO payment_templates(user_id,label,recipient,amount) VALUES(u,btrim(p_label),dst,n) RETURNING id INTO saved;
  ELSE
   UPDATE payment_templates SET label=btrim(p_label),recipient=dst,amount=n,updated_at=clock_timestamp() WHERE user_id=u AND id=ref RETURNING id INTO saved;
  END IF;
  RETURN jsonb_build_object('id',saved);
 ELSIF op='template_delete' AND ref IS NOT NULL AND p_label IS NULL AND dst IS NULL AND n IS NULL AND m IS NULL THEN
  DELETE FROM payment_templates WHERE user_id=u AND id=ref;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','workspace_not_found'); END IF;
 ELSIF op IN ('watch_add','watch_remove') AND ref IS NULL AND p_label IS NULL AND dst IS NULL AND n IS NULL AND m IS NOT NULL THEN
  IF op='watch_add' THEN
   IF NOT EXISTS(SELECT 1 FROM fx_markets WHERE id=m AND active) THEN RETURN jsonb_build_object('error','workspace_not_found'); END IF;
   IF NOT EXISTS(SELECT 1 FROM market_watchlist WHERE user_id=u AND market=m) AND (SELECT count(*) FROM market_watchlist WHERE user_id=u)>=30 THEN RETURN jsonb_build_object('error','workspace_limit'); END IF;
   INSERT INTO market_watchlist VALUES(u,m) ON CONFLICT DO NOTHING;
  ELSE DELETE FROM market_watchlist WHERE user_id=u AND market=m; END IF;
 ELSE RETURN jsonb_build_object('error','workspace_invalid'); END IF;
 RETURN jsonb_build_object('ok',true);
END $$;
CREATE FUNCTION personal_receipt(h bytea,jid uuid,aid uuid) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; data jsonb;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 SELECT jsonb_build_object('simulation',true,'document_type','posting_receipt','journal_id',j.id,'account_id',a.id,'bank',a.book,'currency',p.currency,'amount_minor',p.amount::text,'event_type',j.event_type,'created_at',j.created_at) INTO data
 FROM postings p JOIN accounts a ON a.id=p.account_id JOIN journal j ON j.id=p.journal_id WHERE a.owner_id=u AND a.id=aid AND j.id=jid;
 RETURN COALESCE(data,jsonb_build_object('error','workspace_not_found'));
END $$;
CREATE FUNCTION personal_request_detail(h bytea,rid uuid) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; data jsonb;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 SELECT jsonb_build_object('simulation',true,'id',r.id,'outgoing',r.requester=u,'counterpart',CASE WHEN r.requester=u THEN p.username ELSE q.username END,'amount_minor',r.amount::text,'currency','SIM:VLR','note',r.note,'status',CASE WHEN r.status='pending' AND r.expires_at<=now() THEN 'expired' ELSE r.status END,'expires_at',r.expires_at,'created_at',r.created_at) INTO data
 FROM money_requests r JOIN users p ON p.id=r.payer JOIN users q ON q.id=r.requester WHERE r.id=rid AND (r.requester=u OR r.payer=u);
 RETURN COALESCE(data,jsonb_build_object('error','workspace_not_found'));
END $$;
REVOKE ALL ON FUNCTION payment_workspace(bytea),payment_workspace_change(bytea,text,uuid,text,uuid,bigint,text),personal_receipt(bytea,uuid,uuid),personal_request_detail(bytea,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION payment_workspace(bytea),payment_workspace_change(bytea,text,uuid,text,uuid,bigint,text),personal_receipt(bytea,uuid,uuid),personal_request_detail(bytea,uuid) TO velora_runtime;
