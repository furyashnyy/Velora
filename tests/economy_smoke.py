#!/usr/bin/env python3
"""Live v0.7 API integration scenarios. Fresh disposable database only."""
import os, uuid, concurrent.futures
from smoke import req, ok, make

def k(): return str(uuid.uuid4())
def bal(token): return int(ok('/me',token=token)['accounts'][0]['balance_minor'])
def contracts(token): return ok('/retail/contracts',token=token)['items']
def post(path,token,body=None,key=None): return ok(path,body,token,key,method='POST')
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_ECONOMY_TEST')=='1'
    a,aa,_=make(); b,bb,_=make(); c,cc,_=make()
    assert req('/retail/contracts')[0]==401
    terms={t['id']:t for t in ok('/retail/terms')['items']}
    body={'term_id':'save-30','version':terms['save-30']['version'],'amount_minor':'10000'}
    start=bal(a); key=k()
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        out=list(pool.map(lambda _:post('/retail/contracts',a,body,key),range(2)))
    assert out[0]['id']==out[1]['id'] and sorted(x['replayed'] for x in out)==[False,True]
    sid=out[0]['id']; assert bal(a)==start-10000
    assert req('/retail/contracts',{**body,'amount_minor':'20000'},a,key)[0]==409
    assert req(f'/retail/contracts/{sid}/close',token=b,method='POST')[0]==404
    assert contracts(a)[0]['interest']=='32'
    assert post(f'/retail/contracts/{sid}/close',a)['status']=='early_closed'
    assert post(f'/retail/contracts/{sid}/close',a)['replayed'] and bal(a)==start
    loan={'term_id':'loan-30','version':terms['loan-30']['version'],'amount_minor':'10000'}
    lid=post('/retail/contracts',a,loan,k())['id']; assert bal(a)==start+10000
    assert req('/retail/contracts',loan,a,k())[0]==409
    assert req(f'/retail/contracts/{lid}/repay',{'amount_minor':'10099'},a,k())[0]==400
    key=k(); x=post(f'/retail/contracts/{lid}/repay',a,{'amount_minor':'1000'},key)
    assert post(f'/retail/contracts/{lid}/repay',a,{'amount_minor':'1000'},key)['id']==x['id']
    r=next(x for x in contracts(a) if x['id']==lid);assert r['principal_left']=='9098' and r['interest_left']=='0'
    post(f'/retail/contracts/{lid}/repay',a,{'amount_minor':'9098'},k());assert bal(a)==start-98
    coffee=next(p for p in ok('/shop/products')['items'] if p['id']=='coffee'); key=k(); body={'product':'coffee','version':coffee['version'],'quantity':2}
    p=post('/shop/purchases',a,body,key);assert post('/shop/purchases',a,body,key)['id']==p['id'];assert bal(a)==start-98-2*int(coffee['price_minor'])
    assert len(ok('/shop/purchases',token=a)['items'])==1 and not ok('/shop/purchases',token=b)['items']
    # Fund the employer by transparent transfers and its own daily grant; no database balance edits.
    for t,account in [(b,bb),(c,cc)]: post('/transfers',t,{'from_id':account['id'],'to_id':aa['id'],'amount_minor':'80000'},k())
    post('/progression',a); q=ok('/companies/quote',token=a)
    company=post('/companies',a,{'name':'Job test '+uuid.uuid4().hex,'tariff_version':q['version']},k())['id']
    def corporate(): return int(next(x for x in ok('/companies',token=a)['items'] if x['id']==company)['balance_minor'])
    corp=corporate(); job={'company':company,'title':'Inventory test','description':'Count the virtual inventory','amount_minor':'1000'}
    key=k(); j=post('/jobs',a,job,key)['id'];assert post('/jobs',a,job,key)['id']==j and corporate()==corp-1000
    assert req(f'/jobs/{j}/accept',token=a,method='POST')[0]==409
    worker_before=bal(b);post(f'/jobs/{j}/accept',b);assert req(f'/jobs/{j}/accept',token=c,method='POST')[0]==409
    assert req(f'/jobs/{j}/cancel',token=a,method='POST')[0]==409
    post(f'/jobs/{j}/submit',b);assert req(f'/jobs/{j}/approve',token=c,method='POST')[0]==404
    assert post(f'/jobs/{j}/approve',a)['status']=='paid';assert post(f'/jobs/{j}/approve',a)['replayed'];assert bal(b)==worker_before+1000
    j2=post('/jobs',a,job,k())['id'];post(f'/jobs/{j2}/cancel',a);assert corporate()==corp-1000
    print('PASS: savings/replay/ownership, partial repayment, funded NPC purchase, job escrow/worker/pay/cancel')
if __name__=='__main__': main()
