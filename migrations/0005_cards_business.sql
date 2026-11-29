-- Additive migration: preserve all existing journal entries and account IDs.
ALTER TABLE journal DROP CONSTRAINT journal_event_type_check;
ALTER TABLE journal ADD CONSTRAINT journal_event_type_check CHECK(event_type IN ('genesis','grant','transfer','company_fee','company_capital','company_contribution','company_payment','bank_application_fee','bank_capital_hold','bank_collateral_hold','bank_capital_release','bank_collateral_release'));
CREATE TABLE institution_licenses (
 institution_id text NOT NULL REFERENCES institutions(id), kind text NOT NULL CHECK(kind IN ('deposit','card_issuance')),
 status text NOT NULL CHECK(status IN ('active','suspended','revoked')), issued_at timestamptz NOT NULL DEFAULT now(), PRIMARY KEY(institution_id,kind)
);
INSERT INTO institution_licenses(institution_id,kind,status) VALUES ('velora','deposit','active'),('velora','card_issuance','active');
GRANT SELECT ON institution_licenses TO velora_runtime;
CREATE TABLE virtual_cards (
 id uuid PRIMARY KEY, owner_id uuid NOT NULL REFERENCES users(id), account_id uuid NOT NULL REFERENCES accounts(id),
 issue_key uuid NOT NULL, design text NOT NULL CHECK(design IN ('azure','midnight','lilac')),
 status text NOT NULL DEFAULT 'active' CHECK(status IN ('active','frozen','closed')),
 version bigint NOT NULL DEFAULT 1, created_at timestamptz NOT NULL DEFAULT now(), expires_at timestamptz NOT NULL DEFAULT (now()+interval '3 years'), UNIQUE(owner_id,issue_key)
);
CREATE TABLE card_events (
 id uuid PRIMARY KEY, card_id uuid NOT NULL REFERENCES virtual_cards(id), actor uuid NOT NULL REFERENCES users(id), action text NOT NULL, version bigint NOT NULL, created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(card_id,version)
);
GRANT SELECT ON virtual_cards,card_events TO velora_runtime;
CREATE FUNCTION issue_virtual_card(u uuid,k uuid,d text,cid uuid,eid uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old virtual_cards%ROWTYPE; a uuid;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 IF d NOT IN ('azure','midnight','lilac') OR d IS NULL THEN RETURN jsonb_build_object('error','invalid_design'); END IF;
 SELECT * INTO old FROM virtual_cards WHERE owner_id=u AND issue_key=k;
 IF FOUND THEN
  IF old.design<>d THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'replayed',true);
 END IF;
 SELECT id INTO a FROM accounts WHERE owner_id=u AND kind='deposit' AND book='velora' AND currency='SIM:VLR';
 IF a IS NULL THEN RETURN jsonb_build_object('error','account_not_found'); END IF;
 IF NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active') THEN RETURN jsonb_build_object('error','license_unavailable'); END IF;
 IF (SELECT count(*) FROM virtual_cards WHERE owner_id=u AND status<>'closed')>=5 THEN RETURN jsonb_build_object('error','card_limit'); END IF;
 INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design) VALUES(cid,u,a,k,d);
 INSERT INTO card_events(id,card_id,actor,action,version) VALUES(eid,cid,u,'issued',1);
 INSERT INTO outbox(id,event_type,payload) VALUES(eid,'card_issued',jsonb_build_object('card_id',cid));
 RETURN jsonb_build_object('id',cid,'replayed',false);
END $$;
REVOKE ALL ON FUNCTION issue_virtual_card(uuid,uuid,text,uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION issue_virtual_card(uuid,uuid,text,uuid,uuid) TO velora_runtime;
CREATE FUNCTION change_virtual_card(u uuid,cid uuid,v bigint,s text,eid uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old virtual_cards%ROWTYPE;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT * INTO old FROM virtual_cards WHERE id=cid AND owner_id=u;
 IF NOT FOUND THEN RETURN jsonb_build_object('error','card_not_found'); END IF;
 IF s IS NULL OR s NOT IN ('active','frozen','closed') THEN RETURN jsonb_build_object('error','invalid_card_status'); END IF;
 IF old.version<>v THEN RETURN jsonb_build_object('error','card_version_changed'); END IF;
 IF old.status=s THEN RETURN jsonb_build_object('id',cid,'status',s,'version',v); END IF;
 IF old.status='closed' OR (s='active' AND (old.expires_at<=now() OR NOT EXISTS(SELECT 1 FROM institution_licenses WHERE institution_id='velora' AND kind='card_issuance' AND status='active'))) THEN RETURN jsonb_build_object('error','card_unavailable'); END IF;
 UPDATE virtual_cards SET status=s,version=v+1 WHERE id=cid;
 INSERT INTO card_events(id,card_id,actor,action,version) VALUES(eid,cid,u,s,v+1);
 INSERT INTO outbox(id,event_type,payload) VALUES(eid,'card_status_changed',jsonb_build_object('card_id',cid,'status',s,'version',v+1));
 RETURN jsonb_build_object('id',cid,'status',s,'version',v+1);
END $$;
REVOKE ALL ON FUNCTION change_virtual_card(uuid,uuid,bigint,text,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION change_virtual_card(uuid,uuid,bigint,text,uuid) TO velora_runtime;
CREATE TABLE company_movements (
 id uuid PRIMARY KEY, company_id uuid NOT NULL REFERENCES companies(id), actor uuid NOT NULL REFERENCES users(id), idem uuid NOT NULL,
 direction text NOT NULL CHECK(direction IN ('contribution','payment')), counterparty uuid NOT NULL REFERENCES accounts(id), amount bigint NOT NULL CHECK(amount BETWEEN 1 AND 1000000000000),
 journal_id uuid UNIQUE NOT NULL REFERENCES journal(id), created_at timestamptz NOT NULL DEFAULT now(), UNIQUE(actor,idem)
);
GRANT SELECT ON company_movements TO velora_runtime;
CREATE FUNCTION move_company_funds(u uuid,k uuid,cid uuid,d text,p uuid,n bigint,mid uuid,jid uuid) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public,pg_temp AS $$
DECLARE old company_movements%ROWTYPE; ca uuid; src uuid; dst uuid; et text;
BEGIN
 PERFORM pg_advisory_xact_lock(61001);
 SELECT account_id INTO ca FROM companies WHERE id=cid AND founder=u;
 IF ca IS NULL THEN RETURN jsonb_build_object('error','company_not_found'); END IF;
 IF n IS NULL OR n NOT BETWEEN 1 AND 1000000000000 OR d IS NULL OR d NOT IN ('contribution','payment') THEN RETURN jsonb_build_object('error','invalid_amount'); END IF;
 SELECT * INTO old FROM company_movements WHERE actor=u AND idem=k;
 IF FOUND THEN
  IF old.company_id<>cid OR old.direction<>d OR old.counterparty<>p OR old.amount<>n THEN RETURN jsonb_build_object('error','idempotency_conflict'); END IF;
  RETURN jsonb_build_object('id',old.id,'status','settled','replayed',true);
 END IF;
 IF NOT EXISTS(SELECT 1 FROM accounts WHERE id=p AND kind='deposit' AND book='velora' AND currency='SIM:VLR' AND (d='payment' OR owner_id=u)) THEN RETURN jsonb_build_object('error','recipient_unavailable'); END IF;
 IF d='contribution' THEN src:=p; dst:=ca; et:='company_contribution'; ELSE src:=ca; dst:=p; et:='company_payment'; END IF;
 IF (SELECT balance FROM account_balances WHERE id=src)<n THEN RETURN jsonb_build_object('error','insufficient_funds'); END IF;
 INSERT INTO journal(id,book,currency,event_type,correlation,actor) VALUES(jid,'velora','SIM:VLR',et,mid,u);
 INSERT INTO postings(journal_id,account_id,book,currency,amount) VALUES(jid,src,'velora','SIM:VLR',-n),(jid,dst,'velora','SIM:VLR',n);
 INSERT INTO company_movements(id,company_id,actor,idem,direction,counterparty,amount,journal_id) VALUES(mid,cid,u,k,d,p,n,jid);
 INSERT INTO outbox(id,event_type,payload) VALUES(mid,et,jsonb_build_object('company_id',cid,'movement_id',mid));
 RETURN jsonb_build_object('id',mid,'status','settled','replayed',false);
END $$;
REVOKE ALL ON FUNCTION move_company_funds(uuid,uuid,uuid,text,uuid,bigint,uuid,uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION move_company_funds(uuid,uuid,uuid,text,uuid,bigint,uuid,uuid) TO velora_runtime;
