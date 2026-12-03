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

ROOT=Path(__file__).resolve().parents[1]
BANK='bank.example.test'
PAY='pay.example.test'
MERCHANT='merchant.example.test'
TERMINAL='terminal.example.test'
DEV='dev.example.test'

@contextmanager
def server():
    with tempfile.TemporaryDirectory(prefix='velora-host-qa-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port=sock.getsockname()[1]
        binary=Path(os.environ.get('VELORA_HOST_TEST_BINARY',ROOT/'target/debug/velora-server'))
        env=dict(PATH=os.environ['PATH'],APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',
                 SQLITE_PATH=str(Path(tmp)/'qa.sqlite3'),ALLOWED_HOSTS=','.join(['example.test',BANK,PAY,MERCHANT,TERMINAL,DEV]),
                 BANK_HOST=BANK,LANDING_HOST='example.test',PAY_HOST=PAY,MERCHANT_HOST=MERCHANT,
                 TERMINAL_HOST=TERMINAL,DEVELOPERS_HOST=DEV,VELORA_LOG_HTTP='false')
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

def request(port,host,method,path):
    conn=http.client.HTTPConnection('127.0.0.1',port,timeout=3)
    try:
        conn.request(method,path,headers={'Host':host})
        r=conn.getresponse()
        return r.status,r.getheader('Location'),r.read()
    finally:conn.close()

def main():
    with server() as port:
        r=lambda host,method,path:request(port,host,method,path)
        assert r(BANK,'GET','/pay/test?secret=do-not-forward')[:2]==(307,'https://'+PAY+'/pay/test')
        for host,path in [(PAY,'/pay'),(MERCHANT,'/merchant'),(TERMINAL,'/terminal'),(DEV,'/developers')]:
            assert r(host,'GET','/')[:2]==(307,path)
            assert r(host,'GET',path)[0]==200
            assert r(host,'GET','/mini')[0]==404
        assert r(PAY,'GET','/pay/test')[0]==200
        assert r(MERCHANT,'GET','/assets/merchant.js')[0]==200
        assert r(MERCHANT,'POST','/api/v1/transfers')[0]==404
        assert r(MERCHANT,'POST','/api/v1/network/payments/771762cb-5f8c-4365-9866-e9865436e2eb/authorize-card')[0]==404
        status,_,terminal=r(TERMINAL,'GET','/terminal')
        assert status==200 and b'/assets/terminal.css' in terminal and b'velora-preloader' not in terminal
        assert r(TERMINAL,'GET','/assets/terminal.css')[0]==200
        assert r(TERMINAL,'GET','/assets/terminal.js')[0]==200
        assert r(TERMINAL,'GET','/terminal/register')[0]==404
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
        spec=json.loads(doc)
        assert spec['servers'][0]['url']=='https://'+BANK+'/api/v1'
        assert spec['paths']['/device/info']['servers'][0]['url']=='https://'+TERMINAL+'/api/v1'
        assert spec['paths']['/pay/test/sessions']['servers'][0]['url']=='https://'+PAY+'/api/v1'
    print('Split service host HTTP QA passed')

if __name__=='__main__':main()
