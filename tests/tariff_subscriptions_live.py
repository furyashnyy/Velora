"""End-to-end subscription flow on the loopback server and a disposable SQLite DB."""
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import tempfile
import time
from uuid import uuid4

from control_center_live import TEST_TELEGRAM
from control_center_live import (BANK, DEV, MERCHANT, PAY, TERMINAL, PREFIX, ROOT, TEST_BOT,
    admin_step_up, api, attach_test_telegram, bank_cookie, ok, prepare_merchant, run, signed_telegram)
from mfa_smoke import totp


def test(binary,env):
    profile={'username':'qa_tariff_admin','password':secrets.token_hex(18)}
    with run(binary,env) as port:
        user=ok(api(port,'/api/v1/auth/register',profile))['token']
        auth={'Authorization':'Bearer '+user}
        mfa=ok(api(port,'/api/v1/security/mfa/begin',{'password':profile['password']},headers=auth))
        secret=mfa['secret']
        used=int(time.time())//30
        ok(api(port,'/api/v1/security/mfa/confirm',{'code':totp(secret,used)},headers=auth))

    path=env['SQLITE_PATH']
    owner=attach_test_telegram(path,profile['username'])
    with run(binary,{**env,'TELEGRAM_OWNER_ID': str(TEST_TELEGRAM)}) as port:
        mid,seller_auth=prepare_merchant(port,path,59)
        visitor=ok(api(port,'/api/v1/auth/register',{'username':'qa_tariff_visitor','password':secrets.token_hex(18)}))['token']
        step,_,cookie=admin_step_up(port,{'password':profile['password'],'code':totp(secret,used+1),'init_data':signed_telegram()})
        assert step==200 and cookie,step
        admin=cookie.split(';',1)[0].split('=',1)[1]
        boot=ok(api(port,PREFIX+'/bootstrap',cookie=admin))
        assert any(section['id']=='tariff-subscriptions' for section in boot['sections'])
        def admin_call(record,op,body,key=None):
            return api(port,f'{PREFIX}/resources/tariff-subscriptions/{record}/actions/{op}',
                {**body,'reason':'Подтверждённое действие испытания'},admin,
                {'X-CSRF-Token':boot['csrf'],'Idempotency-Key':key or str(uuid4())})
        name='Условия Velora QA'
        pid=ok(admin_call('new','publish',{'family':'qa-acquiring','title':name,
            'amount_minor':'1500','period_days':30,'card_bps':350}))['id']
        sub=ok(admin_call('new','offer',{'plan_id':pid,'merchant_id':mid}))['id']
        assert admin_call(sub,'charge',{'due_at':int(time.time())})[0] in (404,409)
        mpath=f'/api/v1/network/merchants/{mid}/subscriptions'
        seller=seller_auth['Authorization'].split(' ',1)[1]
        assert api(port,mpath,headers=seller_auth,host=MERCHANT)[0]==401
        assert api(port,mpath,headers=bank_cookie(visitor),host=MERCHANT)[0]==404
        offers=ok(api(port,mpath,headers=bank_cookie(seller),host=MERCHANT))['items']
        assert offers[0]['title']==name and offers[0]['amount_minor']=='1500' and offers[0]['status']=='offered'
        assert seller not in json.dumps(offers) and owner not in json.dumps(offers)
        consent={'subscription_id':sub,'operation':'accept','version':1,'confirmed':True}
        ch={**bank_cookie(seller),'Idempotency-Key':str(uuid4())}
        assert api(port,mpath,{**consent,'confirmed':False},headers=ch,host=MERCHANT)[0]==400
        assert api(port,mpath,consent,headers={**ch,'Origin':'https://example.test'},host=MERCHANT)[0]==403
        authorized=ok(api(port,mpath,consent,headers=ch,host=MERCHANT))
        assert authorized['status']=='accepted'
        assert ok(api(port,mpath,consent,headers=ch,host=MERCHANT))==authorized
        info=ok(api(port,f'{PREFIX}/resources/tariff-subscriptions/{sub}',cookie=admin))
        due=info['record']['due_at']
        key=str(uuid4())
        assert info['record']['paid_until'] is None and info['actions'][0]['id']=='charge'
        first=ok(admin_call(sub,'charge',{'due_at':due},key=key))
        assert ok(admin_call(sub,'charge',{'due_at':due},key=key))==first
        assert admin_call(sub,'charge',{'due_at':due})[0]==409
        with sqlite3.connect(path) as db:
            assert db.execute('SELECT count(*),sum(amount_minor) FROM tariff_subscription_charges').fetchone()==(1,1500)
            assert db.execute("SELECT count(*) FROM settlement_batches WHERE event_type='tariff_subscription_charge'").fetchone()==(1,)
            assert db.execute("SELECT count(*) FROM control_audit WHERE action='tariff-subscriptions.charge'").fetchone()==(1,)
        assert ok(api(port,mpath,{**consent,'operation':'cancel','confirmed':False},
                      headers={**ch,'Idempotency-Key':str(uuid4())},host=MERCHANT))['status']=='cancelled'
        assert admin_call(sub,'charge',{'due_at':due})[0] in (404,409)


def main():
    binary=Path(os.getenv('VELORA_HOST_TEST_BINARY',ROOT/'target/debug/velora-server'))
    with tempfile.TemporaryDirectory(prefix='velora-qa-tariff-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port=sock.getsockname()[1]
        env=dict(PATH=os.environ['PATH'],APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',
                 SQLITE_PATH=str(Path(tmp)/'control.sqlite3'),
                 ALLOWED_HOSTS=','.join(['example.test',BANK,PAY,TERMINAL,MERCHANT,DEV]),
                 BANK_HOST=BANK,LANDING_HOST='example.test',PAY_HOST=PAY,MERCHANT_HOST=MERCHANT,
                 TERMINAL_HOST=TERMINAL,DEVELOPERS_HOST=DEV,VELORA_LOG_HTTP='false',
                 VELORA_MFA_KEY=secrets.token_hex(32),TELEGRAM_BOT_TOKEN=TEST_BOT,
                 TELEGRAM_MINI_ORIGIN='https://'+BANK,VELORA_TELEGRAM_POLLING='0')
        subprocess.run([binary,'--init'],env=env,check=True,timeout=30)
        test(binary,env)
    print('PASS: Mini-only tariff administration, same-origin owner consent, audited due replay, cancellation')


if __name__=='__main__':
    main()
