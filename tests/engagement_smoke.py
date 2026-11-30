#!/usr/bin/env python3
"""Live v0.11 API and Telegram SQL protocol test. Disposable DB only; no real bot token needed."""
import os, uuid, secrets, concurrent.futures
from smoke import req, ok, make
import sqlite_fixture as fixture

def balance(token): return int(ok('/me',token=token)['accounts'][0]['balance_minor'])
def post(path,token,body=None,key=None): return ok(path,body,token,key,method='POST')
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_ENGAGEMENT_TEST')=='1'
    a,aa,ca=make(); b,bb,cb=make()
    assert req('/notifications')[0]==401 and req('/loyalty')[0]==401
    assert ok('/notifications',token=a)['unread']==1
    ai=ok('/notifications',token=a)['items'][0]['event_id']; bi=ok('/notifications',token=b)['items'][0]['event_id']
    assert ai!=bi and req('/notifications/read',{'event_id':bi},a)[0]==404
    assert req('/notifications/read',{'event_id':123},a)[0]==400
    post('/notifications/read',a,{'event_id':ai});post('/notifications/read',a,{'event_id':ai})
    assert ok('/notifications',token=a)['unread']==0 and ok('/notifications',token=b)['unread']==1
    post('/transfers',a,{'from_id':aa['id'],'to_id':bb['id'],'amount_minor':'100'},str(uuid.uuid4()))
    assert ok('/notifications',token=a)['unread']==1 and ok('/notifications',token=b)['unread']==2
    post('/notifications/read',b,{'event_id':None});assert ok('/notifications',token=b)['unread']==0
    coffee=next(p for p in ok('/shop/products')['items'] if p['id']=='coffee')
    p=post('/shop/purchases',a,{'product':'coffee','version':coffee['version'],'quantity':2},str(uuid.uuid4()))['id']
    assert req('/loyalty/'+p+'/claim',token=b,method='POST')[0]==404
    before=balance(a)
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        out=list(pool.map(lambda _:post('/loyalty/'+p+'/claim',a),range(2)))
    reward=int(coffee['price_minor'])*2*200//10000
    assert all(int(x['amount_minor'])==reward for x in out) and sorted(x['replayed'] for x in out)==[False,True]
    assert balance(a)==before+reward
    assert ok('/loyalty',token=a)['earned_today_minor']==str(reward)
    assert any(n['kind']=='cashback' for n in ok('/notifications',token=a)['items'])
    assert not ok('/loyalty',token=b)['items']
    electronic=next(p for p in ok('/shop/products')['items'] if p['id']=='electronics')
    big=post('/shop/purchases',a,{'product':'electronics','version':electronic['version'],'quantity':2},str(uuid.uuid4()))['id']
    assert post('/loyalty/'+big+'/claim',a)['amount_minor']==str(1000-reward)
    assert ok('/loyalty',token=a)['earned_today_minor']=='1000'
    p2=post('/shop/purchases',a,{'product':'coffee','version':coffee['version'],'quantity':1},str(uuid.uuid4()))['id']
    assert req('/loyalty/'+p2+'/claim',token=a,method='POST')[0]==409
    # No token in disposable HTTP suite. Signed and two-sided linking is tested in Rust.
    assert ok('/telegram',token=a)['enabled'] is False
    assert req('/telegram/begin',token=a,method='POST')[0]==503
    assert req('/telegram/confirm',{'telegram_id':'123456'},a)[0]==503
    assert req('/telegram/unlink',token=a,method='POST')[0]==200
    fixture.ledger()
    print('PASS: inbox, cashback, concurrent replay and disabled Telegram HTTP boundaries')
if __name__=='__main__':main()
