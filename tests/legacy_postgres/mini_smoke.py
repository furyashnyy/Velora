#!/usr/bin/env python3
"""Disposable PostgreSQL integration + disabled public HTTP boundaries. No real Telegram credentials.
SQL proof inputs are synthetic trusted-verifier outputs, NOT evidence of Telegram signature validation.
"""
import os,hashlib,secrets
from smoke import req,ok,make
from regulation_smoke import sql

def hx(s):return hashlib.sha256(s.encode()).hexdigest()
def d(s):return "decode('"+s+"','hex')"
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MINI_TEST')=='1'
    a,aa,ca=make();b,bb,cb=make();before=ok('/me',token=a)
    t=123456789;t2=987654321
    assert req('/telegram/mini')[0]==401
    assert ok('/telegram/mini',token=a)['configured'] is False
    assert req('/telegram/mini',{'action':'enable','password':ca['password']},a)[0]==503
    assert req('/mini/exchange',{'init_data':'forged'})[0]==503
    assert req('/mini/view/home',token=a)[0]==503
    mini='vmini_'+secrets.token_hex(32);mh=d(hx(mini));ah=d(hx(a));bh=d(hx(b));p=d(secrets.token_hex(32))
    # Provision a linked pair in disposable DB only. Role checks still execute as velora_runtime.
    sql(f"INSERT INTO telegram_links(user_id,telegram_id) SELECT id,{t} FROM users WHERE username='{ca['username']}'; INSERT INTO telegram_links(user_id,telegram_id) SELECT id,{t2} FROM users WHERE username='{cb['username']}';")
    sql(f"""SET ROLE velora_runtime;
DO $$ DECLARE expected text; v jsonb; i integer;
BEGIN
 IF has_table_privilege(current_user,'mini_sessions','SELECT') OR has_table_privilege(current_user,'mini_proofs','INSERT') OR has_table_privilege(current_user,'mini_consents','UPDATE') THEN RAISE EXCEPTION 'raw mini privileges'; END IF;
 IF mini_exchange({t},{p},{mh})->>'error' IS DISTINCT FROM 'mini_not_enabled' THEN RAISE EXCEPTION 'consent bypass'; END IF;
 IF mfa_mini_consent({ah},'enable','wrong',NULL,NULL,NULL)->>'error' IS DISTINCT FROM 'password_incorrect' THEN RAISE EXCEPTION 'password check'; END IF;
 SELECT password_hash INTO expected FROM users WHERE username='{ca['username']}';
 IF mfa_mini_consent({ah},'enable',expected,NULL,NULL,NULL)->>'enabled' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'enable'; END IF;
 IF mini_exchange({t},{p},{mh})->>'ok' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'exchange'; END IF;
 IF mini_exchange({t},{p},{d(secrets.token_hex(32))})->>'error' IS DISTINCT FROM 'mini_replay' THEN RAISE EXCEPTION 'proof replay'; END IF;
 v:=mini_read({mh},'home'); IF v->>'username' IS DISTINCT FROM '{ca['username']}' OR v->>'simulation' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'wrong actor'; END IF;
 IF mini_read({ah},'home')->>'error' IS DISTINCT FROM 'unauthorized' THEN RAISE EXCEPTION 'bank token accepted'; END IF;
 IF mini_settings({mh})->>'error' IS DISTINCT FROM 'unauthorized' THEN RAISE EXCEPTION 'mini token accepted as bank'; END IF;
 IF mini_read({mh},'transfers')->>'error' IS DISTINCT FROM 'mini_invalid' THEN RAISE EXCEPTION 'unknown scope'; END IF;
 IF mini_read({mh},'history')->'items'->0->>'account_id' IS DISTINCT FROM '{aa['id']}' THEN RAISE EXCEPTION 'history actor'; END IF;
 IF mini_read({mh},'notifications')->>'simulation' IS DISTINCT FROM 'true' OR mini_read({mh},'cards')->>'simulation' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'views'; END IF;
 IF mini_settings({bh})->>'enabled' IS DISTINCT FROM 'false' THEN RAISE EXCEPTION 'cross user settings'; END IF;
 FOR i IN 1..4 LOOP
  IF mini_exchange({t},decode(md5('proof'||i)||md5('extra'||i),'hex'),decode(md5('token'||i)||md5('extra'||i),'hex'))->>'ok' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'session insert'; END IF;
 END LOOP;
 IF mini_settings({ah})->>'active_sessions' IS DISTINCT FROM '3' THEN RAISE EXCEPTION 'session cap'; END IF;
 IF mini_read({mh},'home')->>'error' IS DISTINCT FROM 'unauthorized' THEN RAISE EXCEPTION 'old session active'; END IF;
 IF mfa_mini_consent({ah},'revoke',NULL,NULL,NULL,NULL)->>'active_sessions' IS DISTINCT FROM '0' THEN RAISE EXCEPTION 'revoke'; END IF;
 IF mini_exchange({t},{p},{mh})->>'error' IS DISTINCT FROM 'mini_replay' THEN RAISE EXCEPTION 'replay after revoke'; END IF;
 IF mini_exchange({t},{d(secrets.token_hex(32))},{mh})->>'ok' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'new exchange'; END IF;
 IF NOT mini_logout({mh}) OR mini_read({mh},'home')->>'error' IS DISTINCT FROM 'unauthorized' THEN RAISE EXCEPTION 'logout'; END IF;
 IF mini_exchange({t},{d(secrets.token_hex(32))},{mh})->>'ok' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'reopen'; END IF;
END $$; RESET ROLE;""")
    assert req('/me',token=mini)[0]==401
    assert ok('/telegram/mini',token=a)['active_sessions']==1
    # Password replacement must revoke Mini App consent too (real HTTP command, disabled bot).
    ok('/security/password',{'current_password':ca['password'],'new_password':secrets.token_hex(24)},a)
    sql(f"""SET ROLE velora_runtime; DO $$ BEGIN IF mini_read({mh},'home')->>'error' IS DISTINCT FROM 'unauthorized' THEN RAISE EXCEPTION 'password reset did not revoke'; END IF; END $$; RESET ROLE;""")
    # Verify unlink cascade separately for user B. Explicitly enabled in the disposable DB.
    sql(f"""SET ROLE velora_runtime; DO $$ DECLARE expected text; BEGIN SELECT password_hash INTO expected FROM users WHERE username='{cb['username']}'; IF mfa_mini_consent({bh},'enable',expected,NULL,NULL,NULL)->>'enabled' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'enable B'; END IF; IF mini_exchange({t2},{d(secrets.token_hex(32))},{mh})->>'ok' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'B exchange'; END IF; END $$; RESET ROLE; DELETE FROM telegram_links WHERE telegram_id={t2}; SET ROLE velora_runtime; DO $$ BEGIN IF mini_read({mh},'home')->>'error' IS DISTINCT FROM 'unauthorized' THEN RAISE EXCEPTION 'unlink cascade'; END IF; END $$; RESET ROLE;""")
    assert ok('/me',token=b)['accounts'][0]['balance_minor']==bb['balance_minor']
    # Compare balances via disposable fixture, no new journal events are expected.
    sql(f"DO $$ BEGIN IF (SELECT balance FROM account_balances WHERE id='{aa['id']}') IS DISTINCT FROM {int(before['accounts'][0]['balance_minor'])}::bigint THEN RAISE EXCEPTION 'balance changed'; END IF; END $$;")
    print('PASS: Mini App SQL consent/replay/session cap/revoke/namespace/ownership/password/unlink; public Mini API disabled. Real Telegram NOT RUN.')
if __name__=='__main__':main()
