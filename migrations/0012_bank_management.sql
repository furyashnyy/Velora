-- Bank management is scoped to an activated bank; founder status derives from its approved application.
CREATE TABLE bank_staff (
 bank text REFERENCES institutions(id), user_id uuid REFERENCES users(id),
 role text NOT NULL CHECK(role IN ('analyst','product_manager')),
 status text NOT NULL CHECK(status IN ('invited','active','revoked','declined')),
 version bigint NOT NULL CHECK(version>0), updated_at timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(bank,user_id)
);
CREATE TABLE bank_management_events (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(), bank text NOT NULL REFERENCES institutions(id),
 actor uuid NOT NULL REFERENCES users(id), kind text NOT NULL, payload jsonb NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER immutable_bank_management_events BEFORE UPDATE OR DELETE ON bank_management_events FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE TABLE bank_product_drafts (
 bank text REFERENCES institutions(id), id uuid NOT NULL, version bigint NOT NULL CHECK(version>0),
 kind text NOT NULL CHECK(kind IN ('saving','loan')), name text NOT NULL CHECK(char_length(name) BETWEEN 3 AND 80),
 rate_bps integer NOT NULL CHECK(rate_bps BETWEEN 0 AND 10000), days integer NOT NULL CHECK(days BETWEEN 1 AND 365),
 min_minor bigint NOT NULL CHECK(min_minor>0), max_minor bigint NOT NULL CHECK(max_minor BETWEEN min_minor AND 1000000000),
 archived boolean NOT NULL DEFAULT false, PRIMARY KEY(bank,id)
);
CREATE TABLE bank_management_requests (
 actor uuid REFERENCES users(id), idem uuid, payload jsonb NOT NULL, response jsonb NOT NULL,
 PRIMARY KEY(actor,idem)
);
CREATE FUNCTION bank_management_role(u uuid,b text) RETURNS text LANGUAGE sql STABLE SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT CASE WHEN EXISTS(SELECT 1 FROM bank_applications WHERE institution_id=b AND founder=u AND status='active') THEN 'owner'
 ELSE (SELECT role FROM bank_staff WHERE bank=b AND user_id=u AND status='active') END
$$;
REVOKE ALL ON FUNCTION bank_management_role(uuid,text) FROM PUBLIC;
CREATE FUNCTION managed_banks(u uuid) RETURNS jsonb LANGUAGE sql SECURITY DEFINER STABLE SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('items',coalesce((SELECT jsonb_agg(jsonb_build_object('id',i.id,'name',i.name,'role',bank_management_role(u,i.id)) ORDER BY i.name) FROM institutions i WHERE bank_management_role(u,i.id) IS NOT NULL),'[]'::jsonb),
 'invitations',coalesce((SELECT jsonb_agg(jsonb_build_object('bank',s.bank,'name',i.name,'role',s.role,'version',s.version) ORDER BY i.name) FROM bank_staff s JOIN institutions i ON i.id=s.bank WHERE s.user_id=u AND s.status='invited'),'[]'::jsonb))
$$;
CREATE FUNCTION managed_bank_detail(u uuid,b text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER STABLE SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r text:=bank_management_role(u,b); report jsonb; staff jsonb; drafts jsonb; events jsonb;
BEGIN
 IF r IS NULL THEN RETURN jsonb_build_object('error','forbidden'); END IF;
 IF r IN ('owner','analyst') THEN
  SELECT jsonb_build_object('assets_minor',coalesce(-sum(balance) FILTER(WHERE kind IN ('reserve_asset','loan_asset')),0)::text,'liabilities_minor',coalesce(sum(balance) FILTER(WHERE kind IN ('deposit','fund','reserve_liability')),0)::text,'equity_minor',coalesce(sum(balance) FILTER(WHERE kind='equity'),0)::text,'trial_balance_minor',coalesce(sum(balance),0)::text,'deposit_minor',coalesce(sum(balance) FILTER(WHERE kind='deposit'),0)::text,'reserve_minor',coalesce(-sum(balance) FILTER(WHERE kind='reserve_asset'),0)::text,'customer_count',count(*) FILTER(WHERE kind='deposit')) INTO report FROM account_balances WHERE book=b AND currency='SIM:VLR';
 END IF;
 IF r='owner' THEN
  SELECT coalesce(jsonb_agg(jsonb_build_object('username',v.username,'role',s.role,'status',s.status,'version',s.version) ORDER BY v.username),'[]'::jsonb) INTO staff FROM bank_staff s JOIN users v ON v.id=s.user_id WHERE s.bank=b;
  SELECT coalesce(jsonb_agg(to_jsonb(q) ORDER BY q.created_at DESC),'[]'::jsonb) INTO events FROM (SELECT ev.kind,ev.payload,ev.created_at,usr.username AS actor FROM bank_management_events ev JOIN users usr ON usr.id=ev.actor WHERE ev.bank=b ORDER BY ev.created_at DESC LIMIT 50) q;
 END IF;
 IF r IN ('owner','product_manager') THEN
  SELECT coalesce(jsonb_agg(jsonb_build_object('id',d.id,'version',d.version,'kind',d.kind,'name',d.name,'rate_bps',d.rate_bps,'days',d.days,'min_minor',d.min_minor::text,'max_minor',d.max_minor::text,'archived',d.archived) ORDER BY d.name,d.id),'[]'::jsonb) INTO drafts FROM bank_product_drafts d WHERE d.bank=b;
 END IF;
 RETURN jsonb_build_object('role',r,'name',(SELECT name FROM institutions WHERE id=b),'report',report,'staff',staff,'drafts',drafts,'events',events,'capital_registry',(SELECT jsonb_build_object('founder',v.username,'initial_capital_minor',a.capital::text,'share_bps',10000) FROM bank_applications a JOIN users v ON v.id=a.founder WHERE a.institution_id=b AND a.status='active'),'licenses',(SELECT coalesce(jsonb_agg(jsonb_build_object('kind',kind,'status',status) ORDER BY kind),'[]'::jsonb) FROM institution_licenses WHERE institution_id=b));
END $$;
CREATE FUNCTION bank_management_mutate(u uuid,k uuid,b text,op text,p jsonb) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE r text; old bank_management_requests%ROWTYPE; req jsonb:=jsonb_build_object('bank',b,'op',op,'data',p); target uuid; s bank_staff%ROWTYPE; d bank_product_drafts%ROWTYPE; newrole text; nextstatus text; ver bigint; draft_id uuid; n text; typ text; rate integer; duration integer; lo bigint; hi bigint; reply jsonb; archived boolean;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF k IS NULL OR p IS NULL OR jsonb_typeof(p)<>'object' THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
 r:=bank_management_role(u,b);
 SELECT * INTO old FROM bank_management_requests WHERE actor=u AND idem=k;
 IF FOUND THEN IF old.payload<>req THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF; RETURN old.response||jsonb_build_object('replayed',true); END IF;
 BEGIN ver:=(p->>'version')::bigint; EXCEPTION WHEN invalid_text_representation OR numeric_value_out_of_range THEN RETURN jsonb_build_object('error','invalid_management'); END;
 IF ver IS NULL OR ver<0 OR ver>=1000000000 THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
 IF op IN ('invite','revoke','accept','decline') THEN
  IF op IN ('invite','revoke') THEN
   IF r IS DISTINCT FROM 'owner' THEN RETURN jsonb_build_object('error','forbidden'); END IF;
   SELECT id INTO target FROM users WHERE username=p->>'username';
   IF target IS NULL OR target=u THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
  ELSE target:=u; END IF;
  SELECT * INTO s FROM bank_staff WHERE bank=b AND user_id=target;
  IF coalesce(s.version,0)<>ver THEN RETURN jsonb_build_object('error','management_version'); END IF;
  IF op='invite' THEN
   newrole:=p->>'role'; IF newrole IS NULL OR newrole NOT IN ('analyst','product_manager') OR coalesce(s.status,'none') IN ('invited','active') THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
   IF ver=0 AND (SELECT count(*) FROM bank_staff WHERE bank=b)>=200 THEN RETURN jsonb_build_object('error','management_limit'); END IF;
   nextstatus:='invited';
  ELSIF op='revoke' THEN
   IF s.status IS NULL OR s.status NOT IN ('invited','active') THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
   newrole:=s.role;nextstatus:='revoked';
  ELSE
   IF s.status IS DISTINCT FROM 'invited' THEN RETURN jsonb_build_object('error','forbidden'); END IF;
   newrole:=s.role;nextstatus:=CASE WHEN op='accept' THEN 'active' ELSE 'declined' END;
  END IF;
  INSERT INTO bank_staff(bank,user_id,role,status,version) VALUES(b,target,newrole,nextstatus,ver+1)
   ON CONFLICT(bank,user_id) DO UPDATE SET role=excluded.role,status=excluded.status,version=excluded.version,updated_at=now();
  reply:=jsonb_build_object('status',nextstatus,'version',ver+1);
 ELSIF op IN ('draft','archive') THEN
  IF r IS NULL OR r NOT IN ('owner','product_manager') THEN RETURN jsonb_build_object('error','forbidden'); END IF;
  BEGIN draft_id:=(p->>'id')::uuid; EXCEPTION WHEN invalid_text_representation THEN RETURN jsonb_build_object('error','invalid_management'); END;
  IF draft_id IS NULL THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
  SELECT * INTO d FROM bank_product_drafts WHERE bank=b AND id=draft_id;
  IF coalesce(d.version,0)<>ver THEN RETURN jsonb_build_object('error','management_version'); END IF;
  IF op='archive' THEN
   IF d.version IS NULL OR d.archived THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
   UPDATE bank_product_drafts SET archived=true,version=ver+1 WHERE bank=b AND id=draft_id;
   archived:=true;
  ELSE
   IF d.archived THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
   n:=btrim(p->>'name');typ:=p->>'kind';
   BEGIN rate:=(p->>'rate_bps')::integer;duration:=(p->>'days')::integer;lo:=(p->>'min_minor')::bigint;hi:=(p->>'max_minor')::bigint;
   EXCEPTION WHEN invalid_text_representation OR numeric_value_out_of_range THEN RETURN jsonb_build_object('error','invalid_management'); END;
   IF n IS NULL OR char_length(n) NOT BETWEEN 3 AND 80 OR n ~ '[[:cntrl:]]' OR typ IS NULL OR typ NOT IN ('saving','loan') OR rate IS NULL OR rate NOT BETWEEN 0 AND 10000 OR duration IS NULL OR duration NOT BETWEEN 1 AND 365 OR lo IS NULL OR hi IS NULL OR lo<1 OR hi<lo OR hi>1000000000 THEN RETURN jsonb_build_object('error','invalid_management'); END IF;
   IF ver=0 AND (SELECT count(*) FROM bank_product_drafts WHERE bank=b)>=100 THEN RETURN jsonb_build_object('error','management_limit'); END IF;
   INSERT INTO bank_product_drafts(bank,id,version,kind,name,rate_bps,days,min_minor,max_minor) VALUES(b,draft_id,ver+1,typ,n,rate,duration,lo,hi)
    ON CONFLICT(bank,id) DO UPDATE SET version=excluded.version,kind=excluded.kind,name=excluded.name,rate_bps=excluded.rate_bps,days=excluded.days,min_minor=excluded.min_minor,max_minor=excluded.max_minor;
   archived:=false;
  END IF;
  reply:=jsonb_build_object('id',draft_id,'version',ver+1,'archived',archived);
 ELSE RETURN jsonb_build_object('error','invalid_management'); END IF;
 INSERT INTO bank_management_events(bank,actor,kind,payload) VALUES(b,u,op,req->'data');
 INSERT INTO bank_management_requests VALUES(u,k,req,reply);
 RETURN reply||jsonb_build_object('replayed',false);
END $$;
REVOKE ALL ON FUNCTION managed_banks(uuid),managed_bank_detail(uuid,text),bank_management_mutate(uuid,uuid,text,text,jsonb) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION managed_banks(uuid),managed_bank_detail(uuid,text),bank_management_mutate(uuid,uuid,text,text,jsonb) TO velora_runtime;
