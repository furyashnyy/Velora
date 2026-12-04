"""Exercise split origin routing against a fresh SQLite test server."""
from contextlib import contextmanager
import http.client
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time
from uuid import uuid4

ROOT=Path(__file__).resolve().parents[1]
BANK='bank.example.test'
PAY='pay.example.test'
MERCHANT='merchant.example.test'
TERMINAL='terminal.example.test'
DEV='dev.example.test'

@contextmanager
def server(mode="split"):
    with tempfile.TemporaryDirectory(prefix='velora-host-qa-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port=sock.getsockname()[1]
        binary=Path(os.environ.get('VELORA_HOST_TEST_BINARY',ROOT/'target/debug/velora-server'))
        env=dict(PATH=os.environ['PATH'],APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',
                 SQLITE_PATH=str(Path(tmp)/'qa.sqlite3'),ALLOWED_HOSTS=','.join(['example.test',BANK,PAY,MERCHANT,TERMINAL,DEV]),
                 BANK_HOST=BANK,LANDING_HOST='example.test',PAY_HOST=PAY,MERCHANT_HOST=MERCHANT,
                 TERMINAL_HOST=TERMINAL,DEVELOPERS_HOST=DEV,VELORA_LOG_HTTP='false')
        if mode == 'shared':
            for key in ('BANK_HOST','LANDING_HOST','PAY_HOST','MERCHANT_HOST','TERMINAL_HOST','DEVELOPERS_HOST'):
                del env[key]
        elif mode == 'partial':
            del env['PAY_HOST']
        subprocess.run([binary,'--init'],env=env,check=True,timeout=30)
        with subprocess.Popen([binary],env=env,stdout=subprocess.DEVNULL) as proc:
            try:
                for _ in range(100):
                    if proc.poll() is not None: raise RuntimeError('test server exited')
                    try:
                        if request(port,BANK,'GET','/healthz')[0]==200:break
                    except OSError:pass
                    time.sleep(.1)
                else:raise RuntimeError('test server did not start')
                yield port
            finally:
                proc.terminate()
                proc.wait(10)

def request(port,host,method,path,body=None,headers=None):
    conn=http.client.HTTPConnection('127.0.0.1',port,timeout=3)
    try:
        conn.request(method,path,body=body,headers={'Host':host, **(headers or {})})
        r=conn.getresponse()
        return r.status,r.getheader('Location'),r.read()
    finally:conn.close()

def main():
    with server() as port:
        r=lambda host,method,path:request(port,host,method,path)
        pid=str(uuid4())
        assert r(BANK,'GET','/pay/test?secret=do-not-forward')[:2]==(307,'https://'+PAY+'/test')
        for host,path,asset in [(PAY,'/pay',b'pay-checkout.css'),(MERCHANT,'/merchant',b'merchant.css'),
                                (TERMINAL,'/terminal',b'terminal.css'),(DEV,'/developers',b'developers.css')]:
            status,location,html=r(host,'GET','/')
            assert (status,location)==(200,None) and asset in html
            assert b'/assets/interaction.css' in html
            css_status,_,css=r(host,'GET','/assets/interaction.css')
            assert css_status==200 and b'-webkit-tap-highlight-color: transparent' in css
            assert r(host,'HEAD','/')==(200,None,b'')
            assert r(host,'GET',path+'?tab=1')[:2]==(307,'/?tab=1')
            assert r(host,'GET','/mini')[0]==404
        assert b'href="https://pay.example.test/test"' in r(PAY,'GET','/')[2]
        assert b'href="https://bank.example.test/bank"' in r(MERCHANT,'GET','/')[2]
        assert b'href="https://dev.example.test/api-specification.json"' in r(DEV,'GET','/')[2]
        landing=r('example.test','GET','/')[2]
        assert b'href="https://pay.example.test/"' in landing and b'/assets/interaction.css' in landing
        for path in ('/bank','/mini'):
            assert b'/assets/interaction.css' in r(BANK,'GET',path)[2]
        assert r(BANK,'GET','/assets/interaction.css')[0]==200
        for clean,asset in [('/'+pid,b'pay-checkout.js'),('/test',b'pay-test.js'),('/test/'+pid,b'pay-test.js')]:
            assert r(PAY,'GET','/pay'+clean)[:2]==(307,clean)
            assert r(BANK,'HEAD','/pay'+clean)[:2]==(307,'https://'+PAY+clean)
            status,location,html=r(PAY,'GET',clean)
            assert (status,location)==(200,None) and asset in html
            assert r(DEV,'GET',clean)[0]==404
        assert r(PAY,'GET','/api/v1/pay/checkout/'+pid)[:2]==(404,None)
        assert r(PAY,'GET','/api/v1/pay/checkout/'+pid+'/qr.svg')[:2]==(503,None)
        assert r(PAY,'GET','/bank?checkout='+pid)[0]==404
        assert r(BANK,'GET','/bank?checkout='+pid)[:2]==(200,None)
        assert r(PAY,'POST','/pay/'+pid)[:2]==(405,None)
        assert r(PAY,'POST','/'+pid)[:2]==(404,None)
        assert r(PAY,'GET','/pay//other.test/view')[1] is None
        assert request(port,'untrusted.test','GET','/pay',headers={'X-Forwarded-Host':PAY})[:2]==(421,None)
        assert request(port,BANK,'GET','/pay',headers={'X-Forwarded-Host':'untrusted.test'})[:2]==(307,'https://'+PAY+'/')
        status,location,data=request(port,PAY,'POST','/api/v1/pay/test/sessions',
            json.dumps({'description':'test','amount_minor':'500'}),
            {'Content-Type':'application/json','Idempotency-Key':str(uuid4())})
        assert (status,location)==(200,None)
        invoice=json.loads(data)
        assert invoice['checkout_url']=='https://'+PAY+'/test/'+invoice['id']
        assert invoice['checkout_path']=='/pay/test/'+invoice['id']
        assert r(PAY,'GET','/api/v1/pay/test/sessions/'+invoice['id'])[0]==200
        assert r(MERCHANT,'GET','/assets/merchant.js')[0]==200
        assert r(MERCHANT,'GET','/assets/history-sheet.js')[0]==200
        assert r(BANK,'GET','/assets/history-sheet.js')[0]==200
        assert r(MERCHANT,'POST','/api/v1/transfers')[0]==404
        shop_setting='/api/v1/network/merchants/'+pid+'/card-authorization'
        assert r(MERCHANT,'GET',shop_setting)[0]==401
        code,_,_=request(port,MERCHANT,'POST',shop_setting,
           json.dumps({'enabled':True,'amount_minor':'200','version':0}),{'Content-Type':'application/json'})
        assert code==401
        assert r(PAY,'GET',shop_setting)[0]==404
        assert r(TERMINAL,'GET',shop_setting)[0]==404
        assert r(MERCHANT,'POST','/api/v1/network/payments/771762cb-5f8c-4365-9866-e9865436e2eb/authorize-card')[0]==404
        status,_,terminal=r(TERMINAL,'GET','/')
        assert status==200 and b'/assets/terminal.css' in terminal and b'velora-preloader' not in terminal
        assert r(TERMINAL,'GET','/assets/terminal.css')[0]==200
        assert r(TERMINAL,'GET','/assets/terminal.js')[0]==200
        assert r(TERMINAL,'GET','/terminal/register')[0]==404
        assert r(TERMINAL,'GET','/manage')[0]==200
        assert r(BANK,'GET','/terminal/manage')[1]=='https://'+TERMINAL+'/manage'
        assert r(TERMINAL,'GET','/api/v1/device/web/session')[0]==401
        assert r(PAY,'GET','/api/v1/device/web/session')[0]==404
        assert r(MERCHANT,'GET','/api/v1/device/web/session')[0]==404
        assert b'data-terminal-dev="false"' in terminal
        for part in ('receipt','devpad'):
            for ext in ('js','css'):
                asset=f'/assets/terminal-{part}.{ext}'
                assert r(TERMINAL,'GET',asset)[0]==200
                assert r(DEV,'GET',asset)[0]==404

        assert r(TERMINAL,'GET','/api/v1/device/info')[0]==401
        assert r('unknown.example.test','GET','/pay')[0]==421
        status,_,doc=r(DEV,'GET','/developers/api-specification.json')
        assert status==200
        old_status,_,old_doc=r(DEV,'GET','/developers/openapi.json')
        assert old_status==200 and json.loads(old_doc)==json.loads(doc)
        for path in ('/api-specification.json','/openapi.json'):
            assert r(DEV,'GET',path)==(200,None,doc)
        spec=json.loads(doc)
        assert spec['servers'][0]['url']=='https://'+BANK+'/api/v1'
        assert spec['paths']['/device/info']['servers'][0]['url']=='https://'+TERMINAL+'/api/v1'
        assert spec['paths']['/pay/test/sessions']['servers'][0]['url']=='https://'+PAY+'/api/v1'
    with server('shared') as port:
        status,location,data=request(port,BANK,'POST','/api/v1/pay/test/sessions',
            json.dumps({'description':'test','amount_minor':'500'}),
            {'Content-Type':'application/json','Idempotency-Key':str(uuid4())})
        assert (status,location)==(200,None)
        invoice=json.loads(data)
        assert invoice['checkout_url'] is None
        assert invoice['checkout_path']=='/pay/test/'+invoice['id']
        for path in ('/pay','/pay/'+pid,'/pay/test','/pay/test/'+pid,'/merchant','/terminal',
                     '/developers','/developers/api-specification.json','/developers/openapi.json'):
            assert request(port,BANK,'GET',path)[:2]==(200,None)
        for path in ('/'+pid,'/test','/test/'+pid,'/api-specification.json'):
            assert request(port,BANK,'GET',path)[:2]==(404,None)
        assert b'href="/pay/test"' in request(port,BANK,'GET','/pay')[2]
    with server('partial') as port:
        assert request(port,TERMINAL,'GET','/pay/'+pid)[:2]==(307,'https://'+BANK+'/pay/'+pid)
        assert request(port,BANK,'GET','/pay/'+pid)[:2]==(200,None)
        assert b'href="https://bank.example.test/pay/test"' in request(port,DEV,'GET','/')[2]
    print('Split, partially configured and shared service host HTTP QA passed')

if __name__=='__main__':main()
