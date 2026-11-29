-- Support is a scoped operational role, not the global owner console.
CREATE TABLE support_agents(user_id uuid PRIMARY KEY REFERENCES users(id));
CREATE TABLE support_tickets(id uuid PRIMARY KEY DEFAULT gen_random_uuid(), owner_id uuid NOT NULL REFERENCES users(id), agent_id uuid REFERENCES users(id), subject text NOT NULL CHECK(char_length(subject) BETWEEN 3 AND 100), status text NOT NULL CHECK(status IN ('open','closed')), created_at timestamptz NOT NULL DEFAULT now(), updated_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX support_owner ON support_tickets(owner_id,updated_at DESC);
CREATE INDEX support_queue ON support_tickets(updated_at) WHERE status='open' AND agent_id IS NULL;
CREATE TABLE support_messages(id uuid PRIMARY KEY DEFAULT gen_random_uuid(), ticket uuid NOT NULL REFERENCES support_tickets(id), sender uuid NOT NULL REFERENCES users(id), sender_kind text NOT NULL CHECK(sender_kind IN ('customer','agent')), body text NOT NULL CHECK(char_length(body) BETWEEN 1 AND 2000), created_at timestamptz NOT NULL DEFAULT now());
CREATE INDEX support_messages_ticket ON support_messages(ticket,created_at,id);
CREATE TRIGGER immutable_support_messages BEFORE UPDATE OR DELETE ON support_messages FOR EACH ROW EXECUTE FUNCTION immutable_ledger();
CREATE TABLE support_requests(actor uuid REFERENCES users(id), idem uuid, payload jsonb NOT NULL, response jsonb NOT NULL, PRIMARY KEY(actor,idem));
CREATE FUNCTION support_snapshot(u uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT jsonb_build_object('agent',EXISTS(SELECT 1 FROM support_agents WHERE user_id=u), 'items',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT t.id,t.subject,t.status,t.updated_at,t.owner_id=u AS mine,t.agent_id IS NOT NULL AS assigned,(SELECT count(*) FROM support_messages m WHERE m.ticket=t.id) AS messages FROM support_tickets t WHERE t.owner_id=u OR (t.agent_id=u AND EXISTS(SELECT 1 FROM support_agents WHERE user_id=u)) ORDER BY t.updated_at DESC LIMIT 100)x),'[]'::jsonb), 'queue',COALESCE((SELECT jsonb_agg(to_jsonb(x)) FROM (SELECT t.id,t.created_at FROM support_tickets t WHERE t.status='open' AND t.agent_id IS NULL AND t.owner_id<>u AND EXISTS(SELECT 1 FROM support_agents WHERE user_id=u) ORDER BY t.created_at LIMIT 50)x),'[]'::jsonb))
$$;
CREATE FUNCTION support_detail(u uuid,r uuid) RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
 SELECT COALESCE((SELECT jsonb_build_object('id',t.id,'subject',t.subject,'status',t.status,'mine',t.owner_id=u,'messages',COALESCE((SELECT jsonb_agg(to_jsonb(x) ORDER BY x.created_at,x.id) FROM (SELECT m.id,m.sender_kind,m.body,m.created_at FROM support_messages m WHERE m.ticket=t.id ORDER BY m.created_at,m.id LIMIT 200)x),'[]'::jsonb)) FROM support_tickets t WHERE t.id=r AND (t.owner_id=u OR (t.agent_id=u AND EXISTS(SELECT 1 FROM support_agents WHERE user_id=u)))) ,jsonb_build_object('error','support_not_found'))
$$;
CREATE FUNCTION support_mutate(u uuid,k uuid,op text,r uuid,s text,b text) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old support_requests%ROWTYPE; t support_tickets%ROWTYPE; data jsonb; response jsonb; tid uuid; agent boolean; role_name text;
BEGIN
 PERFORM pg_advisory_xact_lock(61002);
 IF u IS NULL OR k IS NULL OR op IS NULL OR op NOT IN ('create','reply','close','claim','release') THEN RETURN jsonb_build_object('error','invalid_support'); END IF;
 data:=jsonb_build_array(op,r,s,b);
 SELECT * INTO old FROM support_requests WHERE actor=u AND idem=k;
 IF FOUND THEN IF old.payload<>data THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF; RETURN old.response||jsonb_build_object('replayed',true); END IF;
 agent:=EXISTS(SELECT 1 FROM support_agents WHERE user_id=u);
 IF op='create' THEN
  IF r IS NOT NULL OR s IS NULL OR char_length(btrim(s)) NOT BETWEEN 3 AND 100 OR s~'[[:cntrl:]]' OR b IS NULL OR char_length(btrim(b)) NOT BETWEEN 1 AND 2000 THEN RETURN jsonb_build_object('error','invalid_support'); END IF;
  IF (SELECT count(*) FROM support_tickets WHERE owner_id=u AND status='open')>=10 THEN RETURN jsonb_build_object('error','support_limit'); END IF;
  INSERT INTO support_tickets(owner_id,subject,status) VALUES(u,btrim(s),'open') RETURNING id INTO tid;
  INSERT INTO support_messages(ticket,sender,sender_kind,body) VALUES(tid,u,'customer',btrim(b));
 ELSE
  IF r IS NULL OR s IS NOT NULL OR (op<>'reply' AND b IS NOT NULL) THEN RETURN jsonb_build_object('error','invalid_support'); END IF;
  SELECT * INTO t FROM support_tickets WHERE id=r FOR UPDATE;
  IF NOT FOUND THEN RETURN jsonb_build_object('error','support_not_found'); END IF;
  tid:=t.id;
  IF op='claim' THEN
   IF NOT agent OR t.owner_id=u OR t.agent_id IS NOT NULL OR t.status<>'open' THEN RETURN jsonb_build_object('error','support_not_found'); END IF;
   UPDATE support_tickets SET agent_id=u,updated_at=now() WHERE id=tid;
  ELSE
   IF t.owner_id<>u AND NOT (agent AND t.agent_id IS NOT DISTINCT FROM u) THEN RETURN jsonb_build_object('error','support_not_found'); END IF;
   IF t.status<>'open' THEN RETURN jsonb_build_object('error','support_final'); END IF;
   IF op='release' THEN
    IF NOT agent OR t.agent_id IS DISTINCT FROM u THEN RETURN jsonb_build_object('error','forbidden'); END IF;
    UPDATE support_tickets SET agent_id=NULL,updated_at=now() WHERE id=tid;
   ELSIF op='close' THEN UPDATE support_tickets SET status='closed',updated_at=now() WHERE id=tid;
   ELSE
    IF b IS NULL OR char_length(btrim(b)) NOT BETWEEN 1 AND 2000 THEN RETURN jsonb_build_object('error','invalid_support'); END IF;
    IF (SELECT count(*) FROM support_messages WHERE ticket=tid)>=200 THEN RETURN jsonb_build_object('error','support_limit'); END IF;
    role_name:=CASE WHEN t.owner_id=u THEN 'customer' ELSE 'agent' END;
    INSERT INTO support_messages(ticket,sender,sender_kind,body) VALUES(tid,u,role_name,btrim(b));
    UPDATE support_tickets SET updated_at=now() WHERE id=tid;
   END IF;
  END IF;
 END IF;
 response:=jsonb_build_object('id',tid,'status',CASE WHEN op='close' THEN 'closed' ELSE 'open' END);
 INSERT INTO support_requests VALUES(u,k,data,response);
 RETURN response||jsonb_build_object('replayed',false);
END $$;
REVOKE ALL ON FUNCTION support_snapshot(uuid),support_detail(uuid,uuid),support_mutate(uuid,uuid,text,uuid,text,text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION support_snapshot(uuid),support_detail(uuid,uuid),support_mutate(uuid,uuid,text,uuid,text,text) TO velora_runtime;
