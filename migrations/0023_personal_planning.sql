-- Personal metadata only: no postings, holds, balances, or money creation.
CREATE TABLE personal_budgets (
 user_id uuid NOT NULL REFERENCES users(id), id uuid NOT NULL DEFAULT gen_random_uuid(),
 label text NOT NULL CHECK(length(btrim(label)) BETWEEN 1 AND 48 AND label !~ '[[:cntrl:]]'),
 currency text NOT NULL REFERENCES currencies(code), event_type text NOT NULL CHECK(event_type IN ('shop_purchase','transfer','rtgs','money_request','insurance_premium','loan_interest')),
 limit_minor bigint NOT NULL CHECK(limit_minor BETWEEN 1 AND 1000000000000),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(), PRIMARY KEY(user_id,id), UNIQUE(user_id,currency,event_type)
);
CREATE TABLE personal_contacts (
 user_id uuid NOT NULL REFERENCES users(id), account_id uuid NOT NULL REFERENCES accounts(id),
 label text NOT NULL CHECK(length(btrim(label)) BETWEEN 1 AND 48 AND label !~ '[[:cntrl:]]'),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(), PRIMARY KEY(user_id,account_id)
);
CREATE TABLE personal_posting_notes (
 user_id uuid NOT NULL REFERENCES users(id), journal_id uuid NOT NULL, account_id uuid NOT NULL,
 category text NOT NULL CHECK(length(category)<=48 AND category !~ '[[:cntrl:]]'),
 note text NOT NULL CHECK(length(note)<=240 AND note !~ '[[:cntrl:]]'),
 updated_at timestamptz NOT NULL DEFAULT clock_timestamp(), PRIMARY KEY(user_id,journal_id,account_id),
 FOREIGN KEY(journal_id,account_id) REFERENCES postings(journal_id,account_id)
);
REVOKE ALL ON personal_budgets,personal_contacts,personal_posting_notes FROM PUBLIC,velora_runtime;
CREATE FUNCTION personal_snapshot(h bytea) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; month_start timestamptz:=date_trunc('month',now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'; month_end timestamptz;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 month_end:=((month_start AT TIME ZONE 'UTC')+interval '1 month') AT TIME ZONE 'UTC';
 RETURN jsonb_build_object('simulation',true,'month',to_char(month_start AT TIME ZONE 'UTC','YYYY-MM'),
 'budgets',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.currency,x.event_type) FROM (
  SELECT b.id,b.label,b.currency,b.event_type,b.limit_minor::text AS limit_minor,
   COALESCE((SELECT sum(-p.amount::numeric) FROM accounts a JOIN postings p ON p.account_id=a.id JOIN journal j ON j.id=p.journal_id
   WHERE a.owner_id=u AND p.amount<0 AND j.currency=b.currency AND j.event_type=b.event_type AND j.created_at>=month_start AND j.created_at<month_end),0)::text AS used_minor
  FROM personal_budgets b WHERE b.user_id=u)x),'[]'::jsonb),
 'contacts',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.label,x.account_id) FROM (SELECT c.account_id,c.label, a.book AS bank,a.currency FROM personal_contacts c JOIN accounts a ON a.id=c.account_id WHERE c.user_id=u)x),'[]'::jsonb));
END $$;
CREATE FUNCTION personal_change(h bytea,op text,ref uuid,jid uuid,p_label text,cur text,ev text,n bigint,p_note text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; new_id uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>clock_timestamp();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF op='budget_set' THEN
  IF p_label IS NULL OR length(btrim(p_label)) NOT BETWEEN 1 AND 48 OR p_label ~ '[[:cntrl:]]' OR cur IS NULL OR ev IS NULL OR ev NOT IN ('shop_purchase','transfer','rtgs','money_request','insurance_premium','loan_interest') OR n IS NULL OR n NOT BETWEEN 1 AND 1000000000000 OR NOT EXISTS(SELECT 1 FROM accounts WHERE owner_id=u AND currency=cur) THEN RETURN jsonb_build_object('error','planning_invalid'); END IF;
  IF ref IS NULL THEN
   IF EXISTS(SELECT 1 FROM personal_budgets b WHERE b.user_id=u AND b.currency=cur AND b.event_type=ev) THEN RETURN jsonb_build_object('error','budget_exists'); END IF;
   IF (SELECT count(*) FROM personal_budgets WHERE user_id=u)>=30 THEN RETURN jsonb_build_object('error','planning_limit'); END IF;
   INSERT INTO personal_budgets(user_id,label,currency,event_type,limit_minor) VALUES(u,btrim(p_label),cur,ev,n) RETURNING id INTO new_id;
  ELSE
   UPDATE personal_budgets b SET label=btrim(p_label),limit_minor=n WHERE b.user_id=u AND b.id=ref AND b.currency=cur AND b.event_type=ev RETURNING id INTO new_id;
   IF NOT FOUND THEN RETURN jsonb_build_object('error','planning_not_found'); END IF;
  END IF;
  RETURN jsonb_build_object('id',new_id);
 ELSIF op='budget_delete' THEN
  DELETE FROM personal_budgets WHERE user_id=u AND id=ref;
 ELSIF op='contact_set' THEN
  IF p_label IS NULL OR length(btrim(p_label)) NOT BETWEEN 1 AND 48 OR p_label ~ '[[:cntrl:]]' OR NOT EXISTS(SELECT 1 FROM accounts WHERE id=ref AND kind='deposit' AND book='velora' AND currency='SIM:VLR' AND owner_id<>u) THEN RETURN jsonb_build_object('error','recipient_unavailable'); END IF;
  IF NOT EXISTS(SELECT 1 FROM personal_contacts WHERE user_id=u AND account_id=ref) AND (SELECT count(*) FROM personal_contacts WHERE user_id=u)>=50 THEN RETURN jsonb_build_object('error','planning_limit'); END IF;
  INSERT INTO personal_contacts(user_id,account_id,label) VALUES(u,ref,btrim(p_label)) ON CONFLICT(user_id,account_id) DO UPDATE SET label=EXCLUDED.label;
 ELSIF op='contact_delete' THEN
  DELETE FROM personal_contacts WHERE user_id=u AND account_id=ref;
 ELSIF op='note_set' OR op='note_delete' THEN
  IF NOT EXISTS(SELECT 1 FROM postings p JOIN accounts a ON a.id=p.account_id WHERE p.journal_id=jid AND p.account_id=ref AND a.owner_id=u) THEN RETURN jsonb_build_object('error','planning_not_found'); END IF;
  IF op='note_delete' THEN DELETE FROM personal_posting_notes p WHERE p.user_id=u AND p.journal_id=jid AND p.account_id=ref;
  ELSE
   IF p_label IS NULL OR p_note IS NULL OR length(p_label)>48 OR length(p_note)>240 OR p_label ~ '[[:cntrl:]]' OR p_note ~ '[[:cntrl:]]' OR (btrim(p_label)='' AND btrim(p_note)='') THEN RETURN jsonb_build_object('error','planning_invalid'); END IF;
   IF NOT EXISTS(SELECT 1 FROM personal_posting_notes p WHERE p.user_id=u AND p.journal_id=jid AND p.account_id=ref) AND (SELECT count(*) FROM personal_posting_notes WHERE user_id=u)>=2000 THEN RETURN jsonb_build_object('error','planning_limit'); END IF;
   INSERT INTO personal_posting_notes(user_id,journal_id,account_id,category,note) VALUES(u,jid,ref,btrim(p_label),btrim(p_note)) ON CONFLICT(user_id,journal_id,account_id) DO UPDATE SET category=EXCLUDED.category,note=EXCLUDED.note,updated_at=clock_timestamp();
  END IF;
 ELSE RETURN jsonb_build_object('error','planning_invalid'); END IF;
 RETURN jsonb_build_object('ok',true);
END $$;
-- Batch lookups bounded by report page size; only session-owned entries.
CREATE FUNCTION personal_notes(h bytea,refs jsonb) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 IF jsonb_typeof(refs) IS DISTINCT FROM 'array' THEN RETURN jsonb_build_object('error','planning_invalid'); END IF;
 IF jsonb_array_length(refs)>100 THEN RETURN jsonb_build_object('error','planning_invalid'); END IF;
 RETURN jsonb_build_object('items',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT p.journal_id,p.account_id,p.category,p.note FROM personal_posting_notes p WHERE p.user_id=u AND EXISTS(SELECT 1 FROM jsonb_array_elements(refs) r WHERE r->>'journal_id'=p.journal_id::text AND r->>'account_id'=p.account_id::text))x),'[]'::jsonb));
END $$;
REVOKE ALL ON FUNCTION personal_snapshot(bytea),personal_change(bytea,text,uuid,uuid,text,text,text,bigint,text),personal_notes(bytea,jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION personal_snapshot(bytea),personal_change(bytea,text,uuid,uuid,text,text,text,bigint,text),personal_notes(bytea,jsonb) TO velora_runtime;
-- Exact-recipient validation; does not expose identity, balance or transaction history.
CREATE FUNCTION personal_recipient(h bytea,ref uuid) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; data jsonb;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 SELECT jsonb_build_object('account_id',a.id,'bank',a.book,'currency',a.currency,'label',c.label,'simulation',true) INTO data FROM accounts a LEFT JOIN personal_contacts c ON c.account_id=a.id AND c.user_id=u WHERE a.id=ref AND a.kind='deposit' AND a.book='velora' AND a.currency='SIM:VLR' AND a.owner_id<>u;
 RETURN COALESCE(data,jsonb_build_object('error','recipient_unavailable'));
END $$;
REVOKE ALL ON FUNCTION personal_recipient(bytea,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION personal_recipient(bytea,uuid) TO velora_runtime;
-- Categories are user annotations, not mutually exclusive financial event classes.
CREATE FUNCTION personal_category_summary(h bytea) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid; start_at timestamptz:=date_trunc('month',now() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC';
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 RETURN jsonb_build_object('month',to_char(start_at AT TIME ZONE 'UTC','YYYY-MM'),'simulation',true,'items',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.currency,x.category) FROM (
  SELECT n.category,p.currency,count(*) AS count,COALESCE(sum(p.amount) FILTER(WHERE p.amount>0),0)::text AS credit_minor,COALESCE(sum(-p.amount::numeric) FILTER(WHERE p.amount<0),0)::text AS debit_minor
  FROM personal_posting_notes n JOIN postings p ON p.journal_id=n.journal_id AND p.account_id=n.account_id JOIN accounts a ON a.id=p.account_id JOIN journal j ON j.id=p.journal_id
  WHERE n.user_id=u AND a.owner_id=u AND n.category<>'' AND j.created_at>=start_at AND j.created_at<(((start_at AT TIME ZONE 'UTC')+interval '1 month') AT TIME ZONE 'UTC')
  GROUP BY n.category,p.currency)x),'[]'::jsonb));
END $$;
REVOKE ALL ON FUNCTION personal_category_summary(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION personal_category_summary(bytea) TO velora_runtime;
-- Bounded personal metadata portability, not a full GDPR/account export.
CREATE FUNCTION personal_export(h bytea) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE u uuid;
BEGIN
 SELECT user_id INTO u FROM sessions WHERE token_hash=h AND expires_at>now();
 IF NOT FOUND THEN RETURN jsonb_build_object('error','unauthorized'); END IF;
 RETURN jsonb_build_object('simulation',true,'schema_version',1,'exported_at',now(),'planning',personal_snapshot(h),
 'notes',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.updated_at,x.journal_id,x.account_id) FROM (SELECT p.journal_id,p.account_id,p.category,p.note,p.updated_at FROM personal_posting_notes p WHERE p.user_id=u)x),'[]'::jsonb));
END $$;
REVOKE ALL ON FUNCTION personal_export(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION personal_export(bytea) TO velora_runtime;
