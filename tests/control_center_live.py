"""Live control tests: real HTTP with two isolated bank identities and SQLite."""
import concurrent.futures
import hashlib
import hmac
import http.client
from contextlib import contextmanager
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
from urllib.parse import urlencode

from mfa_smoke import totp
from service_hosts_live import BANK, DEV, MERCHANT, PAY, TERMINAL, request

PREFIX = '/api/v1/control'
SESSION = '__Host-velora_control'
BANK_SESSION = '__Host-velora_session'
TEST_BOT = '123456789:' + 'A' * 40
TEST_TELEGRAM = 123456789
ROOT = Path(__file__).resolve().parents[1]


def api(port, path, body=None, cookie=None, headers=None, host=BANK):
    base = {'Origin': 'https://' + host}
    if cookie:
        base['Cookie'] = SESSION + '=' + cookie
    if body is not None:
        base['Content-Type'] = 'application/json'
    status, _, raw = request(port, host, 'POST' if body is not None else 'GET',
                             path, json.dumps(body) if body is not None else None,
                             {**base, **(headers or {})})
    try:
        return status, json.loads(raw)
    except ValueError:
        return status, raw


def signed_telegram(tid=TEST_TELEGRAM, age=0):
    fields={'auth_date':str(int(time.time())-age),'query_id':uuid4().hex,
            'user':json.dumps({'id':tid,'first_name':'Synthetic'},separators=(',',':'))}
    data='\n'.join(f'{key}={value}' for key,value in sorted(fields.items()))
    key=hmac.new(b'WebAppData',TEST_BOT.encode(),hashlib.sha256).digest()
    fields['hash']=hmac.new(key,data.encode(),hashlib.sha256).hexdigest()
    return urlencode(fields)


def admin_step_up(port,body,origin=None,host=BANK):
    conn=http.client.HTTPConnection('127.0.0.1',port,timeout=10)
    try:
        conn.request('POST',PREFIX+'/step-up',body=json.dumps(body),headers={
            'Host':host,'Origin':origin or 'https://'+host,'Content-Type':'application/json'})
        response=conn.getresponse()
        return response.status,json.loads(response.read()),response.getheader('Set-Cookie')
    finally:
        conn.close()


def attach_test_telegram(db_path,username,tid=TEST_TELEGRAM):
    with sqlite3.connect(db_path) as db:
        identity=db.execute('SELECT id FROM users WHERE username=?',(username,)).fetchone()[0]
        db.execute('UPDATE users SET email=?,email_verified=1 WHERE id=?',(username+'@fixture.invalid',identity))
        db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,?)',(identity,tid))
        db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(identity,))
    return identity


def bank_cookie(token):
    return {'Cookie':BANK_SESSION+'='+token}


def ok(result):
    assert result[0] == 200, result
    return result[1]


@contextmanager
def run(binary, env):
    with subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL) as proc:
        try:
            port = int(env['APP_BIND'].split(':')[1])
            for _ in range(120):
                if proc.poll() is not None:
                    raise RuntimeError(f'test server exited: {proc.returncode}')
                try:
                    if request(port, BANK, 'GET', '/healthz')[0] == 200:
                        break
                except OSError:
                    pass
                time.sleep(.1)
            else:
                raise RuntimeError('test server did not start')
            yield port
        finally:
            proc.terminate()
            proc.wait(10)


def prepare_merchant(port,db_path,index):
    username=f"qa_mass_merchant_{index}"
    seller=ok(api(port,'/api/v1/auth/register',{'username':username,'password':secrets.token_hex(18)}))['token']
    seller_auth={'Authorization':'Bearer '+seller}
    card=ok(api(port,'/api/v1/cards',{'design':'azure','network':'velora','currency':'SIM:VLR'},
                headers={**seller_auth,'Idempotency-Key':str(uuid4())}))['id']
    with sqlite3.connect(db_path) as db:
        number=db.execute('SELECT number FROM virtual_card_numbers WHERE card_id=?',(card,)).fetchone()[0]
    for i in range(2):
        donor=ok(api(port,'/api/v1/auth/register',{'username':f'qa_mass_donor_{index}_{i}','password':secrets.token_hex(18)}))['token']
        auth={'Authorization':'Bearer '+donor}
        account=ok(api(port,'/api/v1/me',headers=auth))['accounts'][0]
        quote=ok(api(port,'/api/v1/transfers/quote',{'from_id':account['id'],'card_number':number,'amount_minor':account['balance_minor']},headers=auth))
        ok(api(port,'/api/v1/transfers',{'quote_id':quote['options'][0]['quote_id']},headers={**auth,'Idempotency-Key':str(uuid4())}))
    terms=ok(api(port,'/api/v1/companies/quote',headers=seller_auth))
    company=ok(api(port,'/api/v1/companies',{'name':f'Payout Fixture {index}','tariff_version':terms['version']},
                   headers={**seller_auth,'Idempotency-Key':str(uuid4())}))['id']
    terms=ok(api(port,'/api/v1/network/quote',headers=seller_auth))
    merchant=ok(api(port,'/api/v1/network/merchants',{'company_id':company,'tariff_version':terms['version']},
                    headers={**seller_auth,'Idempotency-Key':str(uuid4())}))['id']
    return merchant, seller_auth


def test_control(binary, env):
    db_path = env['SQLITE_PATH']
    owner = {'username': 'qa_console_owner', 'password': secrets.token_hex(18)}
    visitor = {'username': 'qa_console_visitor', 'password': secrets.token_hex(18)}
    with run(binary, env) as port:
        owner_token = ok(api(port, '/api/v1/auth/register', owner))['token']
        visitor_token = ok(api(port, '/api/v1/auth/register', visitor))['token']
        assert len(visitor_token) == 64
        assert api(port, PREFIX + '/bootstrap', headers=bank_cookie(visitor_token))[0] == 403
        assert api(port, PREFIX + '/bootstrap', headers={'Authorization': 'Bearer ' + owner_token})[0] == 403
        auth = {'Authorization': 'Bearer ' + owner_token}
        mfa = ok(api(port, '/api/v1/security/mfa/begin', {'password': owner['password']}, headers=auth))
        secret = mfa['secret']
        counter = int(time.time()) // 30
        activate = totp(secret, counter)
        enabled = ok(api(port, '/api/v1/security/mfa/confirm', {'code': activate}, headers=auth))
        ordinary_token = ok(api(port, '/api/v1/auth/login', {**owner, 'code': enabled['recovery_codes'][0]}))['token']

    owner_id = attach_test_telegram(db_path,owner['username'])
    visitor_id = attach_test_telegram(db_path,visitor['username'],TEST_TELEGRAM+1)
    with run(binary, {**env, 'TELEGRAM_OWNER_ID': str(TEST_TELEGRAM)}) as port:
        assert api(port, '/control')[0] == 404
        missing, not_found = api(port, '/mini/control')
        assert missing == 404 and 'Страница не найдена'.encode() in not_found and b'control-mini-entry.js' not in not_found
        assert api(port, '/mini/control', headers=bank_cookie(ordinary_token))[0] == 404
        assert request(port, BANK, 'HEAD', '/mini/control') == (404,None,b'')
        assert api(port, '/some-ordinary-404', headers={'Accept':'text/html'})[1] == not_found.replace(b'href="/mini"',b'href="/"')
        assert api(port, '/api/v1/some-ordinary-404', headers={'Accept':'text/html'})[1] == b''
        def enter(tid, origin=None):
            conn = http.client.HTTPConnection('127.0.0.1', port, timeout=10)
            try:
                conn.request('POST', PREFIX+'/enter', json.dumps({'init_data':signed_telegram(tid)}), {
                    'Host':BANK, 'Origin':origin or 'https://'+BANK, 'Content-Type':'application/json'})
                r = conn.getresponse()
                return r.status, r.getheader('Set-Cookie')
            finally:
                conn.close()
        assert enter(TEST_TELEGRAM+1) == (404,None)
        assert enter(TEST_TELEGRAM, 'https://other.invalid') == (404,None)
        code, entry = enter(TEST_TELEGRAM)
        assert code == 204 and all(flag in entry for flag in ('HttpOnly','Secure','Partitioned'))
        ticket = entry.split(';',1)[0]
        assert api(port, PREFIX+'/bootstrap', headers={'Cookie':ticket})[0] == 403
        assert api(port, '/mini/control', headers={'Cookie':ticket+'a'})[0] == 404
        code, html = api(port, '/mini/control', headers={'Cookie':ticket})
        assert code == 200 and b'/assets/control-mini-entry.js' in html and b'https://telegram.org/js/telegram-web-app.js' in html
        assert api(port, '/assets/control-center.js')[0] == 200
        assert api(port, '/assets/control-center.css')[0] == 200
        assert api(port, '/bank')[0] == api(port, '/mini')[0] == 200
        bank_html=api(port, '/bank')[1]
        mini_html=api(port, '/mini/bank')[1]
        assert b'/assets/control-mini-menu.js' in mini_html and b'/assets/control-mini-menu.js' not in bank_html
        def menu(tid=TEST_TELEGRAM, age=0, **kwargs):
            return api(port, PREFIX + '/menu', {'init_data':signed_telegram(tid, age)}, **kwargs)
        assert ok(menu()) == {'visible':True,'setup':None}
        assert ok(menu(TEST_TELEGRAM+1)) == {'visible':False}
        with sqlite3.connect(db_path) as db:
            db.execute("DELETE FROM mini_consents WHERE user_id=?", (owner_id,))
        assert ok(menu()) == {'visible':True,'setup':'enable_mini'}
        assert api(port, '/mini/control', headers={'Cookie':ticket})[0] == 404
        with sqlite3.connect(db_path) as db:
            db.execute("INSERT INTO mini_consents(user_id) VALUES(?)", (owner_id,))
        assert menu(age=301)[0] == 403
        assert menu(headers={'Origin':'https://example.test'})[0] == 403
        assert api(port,PREFIX+'/menu',{'init_data':'unsigned'},headers=bank_cookie(ordinary_token))[0] == 403
        assert api(port, '/admin')[0] == api(port, '/api/v1/mini/admin')[0] == 404
        for host in ('example.test', PAY, TERMINAL, MERCHANT, DEV):
            for path in ('/control', '/mini/control', '/assets/control-center.js', PREFIX + '/bootstrap'):
                assert api(port, path, headers=bank_cookie(ordinary_token),host=host)[0] == 404,(host,path)
        assert api(port, PREFIX + '/bootstrap')[0] == 403
        assert api(port, PREFIX + '/bootstrap', headers={'Authorization':'Bearer '+ordinary_token})[0] == 403
        assert api(port, PREFIX + '/bootstrap', headers=bank_cookie(ordinary_token))[1]['error']=='control_step_up_required'
        proof={'password':owner['password'],'code':totp(secret,counter+1),'init_data':signed_telegram()}
        assert admin_step_up(port,proof,origin='https://example.test')[0]==403
        assert admin_step_up(port,{**proof,'init_data':signed_telegram(age=301)})[0] in (401,403,409)
        assert admin_step_up(port,{**proof,'init_data':signed_telegram(tid=TEST_TELEGRAM+1)})[0] in (401,403,409)
        if proof['code'] == activate:
            time.sleep(31)
            proof['code'] = totp(secret, counter + 2)
        proof['init_data']=signed_telegram()
        status,grant,cookie=admin_step_up(port,proof)
        assert status==200 and grant['expires_at']>int(time.time()), (status,grant)
        assert cookie and all(flag in cookie for flag in ('Secure','HttpOnly','SameSite=None','Partitioned','Path=/','Max-Age=300'))
        token=cookie.split(';',1)[0].split('=',1)[1]
        assert len(token)==64 and token not in json.dumps(grant)
        assert admin_step_up(port,proof)[0] in (403,409)
        assert api(port,PREFIX+'/bootstrap',headers={'Authorization':'Bearer '+token})[0]==403
        assert api(port,'/api/v1/me',cookie=token)[0]==401
        bootstrap = ok(api(port, PREFIX + '/bootstrap', cookie=token))
        sections = {s['id']:s for s in bootstrap['sections']}
        assert {'users','merchants','audit','incidents'} <= sections.keys(), sorted(sections)
        assert bootstrap['csrf'] and bootstrap['expires_at']==grant['expires_at'] and owner['password'] not in json.dumps(bootstrap)
        assert api(port, PREFIX + '/bootstrap', headers=bank_cookie(visitor_token))[0] == 403
        users = ok(api(port, PREFIX + '/resources/users?q=qa_console&page=1', cookie=token))
        assert users['total'] == 2 and users['page'] == 1
        assert {r['id'] for r in users['rows']} >= {owner_id}
        assert api(port, PREFIX + '/resources/users?sort=not_a_column', cookie=token)[0] == 400
        assert api(port, PREFIX + '/resources/users?page=0', cookie=token)[0] == 400
        record = ok(api(port, PREFIX + '/resources/users/' + owner_id, cookie=token))['record']
        assert record['id'] == owner_id
        for value in (owner['password'],visitor['password'],token,visitor_token,secret):
            assert value not in json.dumps(record)
        matches = ok(api(port, PREFIX + '/search?q=qa_console_visitor', cookie=token))['groups']
        assert any(g['section'] == 'users' and g['rows'] for g in matches)
        assert api(port, PREFIX + '/search?q=a', cookie=token)[0] == 400
        assert api(port, PREFIX + '/resources/processing?status=unknown', cookie=token)[0] == 400
        filtered = ok(api(port, PREFIX + '/resources/processing?status=authorized', cookie=token))
        assert filtered['total'] == 0 and filtered['rows'] == []
        export = ok(api(port, PREFIX + '/resources/reports/export', cookie=token))
        head=export.split(b'\r\n',1)[0].split(b',')
        assert head[:5]==[b'day_utc',b'currency',b'captures',b'refunds',b'chargebacks']
        assert b'fees_returned_minor' in head and b'net_recognized_minor' in head
        assert api(port, PREFIX + '/resources/reports/export', headers=bank_cookie(visitor_token))[0] == 403

        action = next(a for a in sections['incidents']['actions'] if a['id'] == 'register')
        incident = {'reason':'Проверка безопасного повтора'}
        examples = {'title':'Прервано тестовое уведомление','summary':'Проверка локального сервера',
                    'severity':'major','description':'Изолированный сценарий','details':'Изолированный сценарий',
                    'service':'bank','affected_services':'bank'}
        for field in action.get('fields',[]):
            if field['key'] == 'reason':
                continue
            choices = field.get('options') if isinstance(field.get('options'),list) else None
            if field["key"] == "severity":
                incident["severity"] = "major"
            elif choices:
                first = choices[0]
                incident[field['key']] = first['value'] if isinstance(first,dict) else first
            elif field['key'] in examples:
                incident[field['key']] = examples[field['key']]
            else:
                assert not field.get('required'), field
        path = PREFIX + '/resources/incidents/new/actions/register'
        req_headers = {'X-CSRF-Token':bootstrap['csrf'],'Idempotency-Key':str(uuid4())}
        assert api(port, path, incident, token, {'Idempotency-Key':str(uuid4())})[0] == 403
        assert api(port, path, incident, visitor_token, req_headers)[0] == 403
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            writes = list(pool.map(lambda _:api(port,path,incident,token,req_headers),range(2)))
        assert writes[0] == writes[1], writes
        incident_id = ok(writes[0])['id']
        assert api(port,path,{**incident,'reason':'отличающееся основание'},token,req_headers)[0] == 409
        with sqlite3.connect(db_path) as db:
            assert db.execute('SELECT COUNT(*) FROM control_operation_receipts WHERE actor_id=?',(owner_id,)).fetchone() == (1,)
        audit = ok(api(port, PREFIX + '/resources/audit', cookie=token))
        assert any(incident_id in json.dumps(item) for item in audit['rows'])
        updated_bootstrap = ok(api(port, PREFIX + '/bootstrap', cookie=token))
        assert any(e['section'] == 'incidents' and e['id'] == incident_id for e in updated_bootstrap['attention'])

        # Users are not limited to those on the first page; a batch is all-or-nothing.
        extra_name = 'qa_console_second_member'
        extra = ok(api(port, '/api/v1/auth/register', {'username':extra_name,'password':secrets.token_hex(18)}))['token']
        with sqlite3.connect(db_path) as db:
            ids = [row[0] for row in db.execute('SELECT id FROM users WHERE username IN (?,?)',
                                                (visitor['username'],extra_name)).fetchall()]
        assert len(ids) == 2
        batch_path = PREFIX + '/resources/users/bulk/revoke-sessions'
        assert any(a['id']=='revoke-sessions' for a in sections['users']['bulk_actions'])
        bulk_headers = {**req_headers,'Idempotency-Key':str(uuid4())}
        invalid_batch = {'ids':[ids[0],str(uuid4())], 'reason':'Сценарий полного отката'}
        assert api(port,batch_path,invalid_batch,token,bulk_headers)[0] != 200
        assert api(port,'/api/v1/me',headers=bank_cookie(visitor_token))[0] == 200
        assert api(port,'/api/v1/me',headers=bank_cookie(extra))[0] == 200
        assert api(port,batch_path,{**invalid_batch,'ids':[ids[0],ids[0]]},token,bulk_headers)[0] == 400
        batch = {'ids':ids,'reason':'Одновременный отзыв сессий'}
        result = ok(api(port,batch_path,batch,token,bulk_headers))
        assert result['updated']==2 and set(result['ids'])==set(ids)
        assert ok(api(port,batch_path,{**batch,'ids':list(reversed(ids))},token,bulk_headers)) == result
        assert api(port,batch_path,{**batch,'reason':'Другой запрос'},token,bulk_headers)[0] == 409
        assert api(port,'/api/v1/me',headers=bank_cookie(visitor_token))[0] == 401
        assert api(port,'/api/v1/me',headers=bank_cookie(extra))[0] == 401
        assert api(port,'/api/v1/me',headers=bank_cookie(ordinary_token))[0] == 200
        with sqlite3.connect(db_path) as db:
            assert db.execute('SELECT COUNT(*) FROM control_operation_receipts WHERE actor_id=?',(owner_id,)).fetchone() == (2,)
            assert db.execute("SELECT COUNT(*) FROM control_audit WHERE action='users.revoke-sessions'").fetchone() == (2,)

        # Virtual funds are created through the normal bank/product routes.
        merchants=[prepare_merchant(port,db_path,i) for i in range(2)]
        merchant_ids=[m[0] for m in merchants]
        balance=lambda headers:int(ok(api(port,'/api/v1/me',headers=headers))['accounts'][0]['balance_minor'])
        balances=[balance(auth) for _,auth in merchants]
        schedule_path=PREFIX + '/resources/scheduled-payouts/new/actions/configure'
        for mid in merchant_ids:
            ok(api(port,schedule_path,{'merchant_id':mid,'enabled':False,'interval_seconds':3600,
                 'minimum_minor':'10','maximum_minor':'5000','retained_minor':'0','reason':'График тестовой выплаты'},
                 token,{**req_headers,'Idempotency-Key':str(uuid4())}))
        payroll_section=next(s for s in updated_bootstrap['sections'] if s['id']=='scheduled-payouts')
        assert any(a['id']=='payout' and a['fields'][0]['key']=='amount_minor' for a in payroll_section['bulk_actions'])
        payroll_path=PREFIX+'/resources/scheduled-payouts/bulk/payout'
        payroll_headers={**req_headers,'Idempotency-Key':str(uuid4())}
        payroll={'ids':merchant_ids,'amount_minor':'1250','reason':'Пакетная выплата виртуальной валюты'}
        assert api(port,payroll_path,{**payroll,'ids':[merchant_ids[0],str(uuid4())]},token,payroll_headers)[0] == 409
        assert [balance(auth) for _,auth in merchants] == balances
        payment=ok(api(port,payroll_path,payroll,token,payroll_headers))
        assert payment['updated']==2 and payment['amount_minor']=='1250' and len(set(payment['payout_ids']))==2
        assert ok(api(port,payroll_path,{**payroll,'ids':list(reversed(merchant_ids))},token,payroll_headers))==payment
        assert api(port,payroll_path,{**payroll,'amount_minor':'1251'},token,payroll_headers)[0] == 409
        assert [balance(auth) for _,auth in merchants] == [value+1250 for value in balances]
        # Commission policy is tied to this real merchant and applies only to
        # future payment authorization snapshots, never to existing payouts.
        policies=ok(api(port,PREFIX+'/resources/commission-policies',cookie=token))
        assert {row['id'] for row in policies['rows']}>=set(merchant_ids)
        policy_path=PREFIX+'/resources/commission-policies/'+merchant_ids[0]
        record=ok(api(port,policy_path,cookie=token))['record']
        assert record['version']==0 and record['issuer_bps']==record['operations_bps']==0
        config={'issuer_bps':2500,'operations_bps':750,'version':0,'reason':'Распределение виртуальных комиссий'}
        cfg_headers={**req_headers,'Idempotency-Key':str(uuid4())}
        result=ok(api(port,policy_path+'/actions/configure',config,token,cfg_headers))
        assert result['version']==1
        assert ok(api(port,policy_path+'/actions/configure',config,token,cfg_headers))==result
        assert api(port,policy_path+'/actions/configure',config,token,{**cfg_headers,'Idempotency-Key':str(uuid4())})[0]==409
        record=ok(api(port,policy_path,cookie=token))['record']
        assert record['issuer_bps']==2500 and record['operations_bps']==750
        assert api(port,PREFIX+'/resources/reconciliation/bank:nonexistent/actions/open-case',
                   {'reason':'Не создаём фиктивное расхождение'},token,
                   {**req_headers,'Idempotency-Key':str(uuid4())}) == (409,{'error':'reconciliation_discrepancy_not_present'})
        with sqlite3.connect(db_path) as db:
            assert db.execute("SELECT COUNT(*) FROM control_reconciliation_cases").fetchone()==(0,)
            assert db.execute("SELECT COUNT(*) FROM control_audit WHERE action='reconciliation.open-case'").fetchone()==(0,)
            assert db.execute("SELECT COUNT(*) FROM control_audit WHERE action='scheduled-payouts.payout'").fetchone()==(2,)
        assert api(port,PREFIX+'/logout',{},token,{'X-CSRF-Token':bootstrap['csrf']})[0]==200
        assert api(port,PREFIX+'/bootstrap',cookie=token)[1]['error']=='control_step_up_required'
    # Changing the configured ID after bootstrap cannot add a second owner.
    with run(binary, {**env, 'TELEGRAM_OWNER_ID': str(TEST_TELEGRAM+1)}) as port:
        assert ok(api(port,PREFIX+'/menu',{'init_data':signed_telegram()})) == {'visible':True,'setup':None}
        assert ok(api(port,PREFIX+'/menu',{'init_data':signed_telegram(TEST_TELEGRAM+1)})) == {'visible':False}
        with sqlite3.connect(db_path) as db:
            roles = db.execute("SELECT user_id,role FROM control_memberships").fetchall()
            assert (owner_id,'owner') in roles and (visitor_id,'owner') not in roles



def main():
    binary = Path(os.getenv('VELORA_HOST_TEST_BINARY', ROOT/'target/debug/velora-server'))
    with tempfile.TemporaryDirectory(prefix='velora-qa-control-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        env = dict(PATH=os.environ['PATH'],APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',
                   SQLITE_PATH=str(Path(tmp)/'control.sqlite3'),
                   ALLOWED_HOSTS=','.join(['example.test',BANK,PAY,TERMINAL,MERCHANT,DEV]),
                   BANK_HOST=BANK,LANDING_HOST='example.test',PAY_HOST=PAY,MERCHANT_HOST=MERCHANT,
                   TERMINAL_HOST=TERMINAL,DEVELOPERS_HOST=DEV,VELORA_LOG_HTTP='false',
                   VELORA_MFA_KEY=secrets.token_hex(32),TELEGRAM_BOT_TOKEN=TEST_BOT,
                   TELEGRAM_MINI_ORIGIN='https://'+BANK,VELORA_TELEGRAM_POLLING='0')
        subprocess.run([binary,'--init'],env=env,check=True,timeout=30)
        test_control(binary,env)
    print('PASS: new control console routing, isolated identities, step-up, RBAC, search, CSRF, parallel replay and audit')


if __name__ == '__main__':
    main()
