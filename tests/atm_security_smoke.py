#!/usr/bin/env python3
"""Live integration tests, disposable deployment only. No actual cash or card data."""
import concurrent.futures, csv, io, os, uuid, urllib.request
from smoke import req, ok, make, BASE

def key(): return str(uuid.uuid4())
def amount(t): return int(ok('/me',token=t)['accounts'][0]['balance_minor'])
def wallet(t): return int(ok('/atm',token=t)['wallet_minor'])
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_ATM_TEST')=='1'
    a,aa,ca=make(); b,bb,cb=make(); start=amount(a)
    assert req('/atm')[0]==401 and req('/history/export')[0]==401
    assert wallet(a)==wallet(b)==0
    body={'machine':'velora-demo','direction':'withdraw','amount_minor':'10000'}; k=key()
    assert req('/atm/movements',body,a)[0]==400
    assert req('/atm/movements',{**body,'amount_minor':'101'},a,key())[0]==400
    assert req('/atm/movements',{**body,'machine':'missing'},a,key())[0]==404
    first=ok('/atm/movements',body,a,k)
    assert ok('/atm/movements',body,a,k)['id']==first['id']
    assert req('/atm/movements',{**body,'amount_minor':'20000'},a,k)[0]==409
    assert amount(a)==start-10000 and wallet(a)==10000 and wallet(b)==0
    assert not ok('/atm',token=b)['items']
    deposit={**body,'direction':'deposit','amount_minor':'4000'}
    assert req('/atm/movements',deposit,b,key())[0]==409
    ok('/atm/movements',deposit,a,key()); assert wallet(a)==6000 and amount(a)==start-6000
    assert req('/atm/movements',{**deposit,'amount_minor':'6100'},a,key())[0]==409
    # Simultaneous withdrawals: fresh account has 1000 VLR; only one 600 VLR request can succeed.
    assert amount(b)==100000
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        statuses=list(pool.map(lambda _:req('/atm/movements',{**body,'amount_minor':'60000'},b,key())[0],range(2)))
    assert sorted(statuses)==[200,409],statuses
    assert wallet(b)==60000 and amount(b)==40000
    ok('/atm/movements',{**deposit,'amount_minor':'60000'},b,key())
    assert req('/atm/movements',{**body,'amount_minor':'40100'},b,key())[0]==409 # daily gross limit
    r=urllib.request.Request(BASE+'/api/v1/history/export',headers={'Authorization':'Bearer '+a})
    with urllib.request.urlopen(r,timeout=20) as response:
        assert response.headers['Content-Type'].startswith('text/csv')
        rows=list(csv.DictReader(io.StringIO(response.read().decode())))
    assert rows and all(x['simulation']=='NOT REAL MONEY' and x['account_id']==aa['id'] for x in rows)
    assert sum(int(x['amount_minor']) for x in rows if x['event_type'].startswith('atm_'))==-6000
    other=ok('/auth/login',ca)['token']; dev=ok('/developer/keys',{'label':'Test','scope':'accounts:read'},a)['key']
    new=uuid.uuid4().hex; change={'current_password':ca['password'],'new_password':new}
    assert req('/security/password',{**change,'current_password':'wrong'},a)[0]==403
    assert req('/security/password',{**change,'new_password':ca['password']},a)[0]==400
    assert ok('/security/password',change,a)['reauthenticate']
    assert req('/me',token=a)[0]==401 and req('/me',token=other)[0]==401
    assert req('/developer/accounts',token=dev)[0]==401
    assert req('/auth/login',ca)[0]==401
    again=ok('/auth/login',{**ca,'password':new})['token']; assert wallet(again)==6000
    assert req('/me',token=b)[0]==200
    assert any(e['kind']=='password_changed' for e in ok('/security/sessions',token=again)['events'])
    print('PASS: ATM isolation, conservation, limits, replay, concurrency, CSV and password revocation')
if __name__=='__main__':main()
