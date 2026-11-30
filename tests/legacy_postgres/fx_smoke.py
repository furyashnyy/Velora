#!/usr/bin/env python3
"""Live FX scenarios, fresh disposable DB only. Never production."""
import os, uuid, concurrent.futures
from smoke import req, ok, make

def balances(t):
    return {a['currency']:a for a in ok('/me',token=t)['accounts'] if a['bank']=='velora'}
def balance(t,c='SIM:VLR'): return int(balances(t)[c]['balance_minor'])
def order(t,side,p,q,tif='GTC',key=None):
    body={'market':'NVA-VLR','side':side,'tif':tif,'price_minor':str(p),'lots':str(q)}
    return ok('/fx/orders',body,t,key or str(uuid.uuid4()))
def cancel(t,oid):return ok('/fx/orders/'+oid+'/cancel',token=t,method='POST')
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_FX_TEST')=='1','Fresh disposable DB required'
    assert req('/fx/orders')[0]==401
    a,_,_=make();b,_,_=make()
    for t in (a,b):
        x=ok('/fx/wallets',{'currency':'SIM:NVA'},t);assert x['id']==ok('/fx/wallets',{'currency':'SIM:NVA'},t)['id']
        assert req('/fx/wallets',{'currency':'USD'},t)[0]==400
    assert balance(a,'SIM:NVA')==0
    initial=ok('/fx/markets/NVA-VLR');assert initial['asks'][0]['price']=='205' and initial['bids'][0]['price']=='195' and not initial['trades']
    assert not ok('/fx/markets/NVA-VLR/candles')['items']
    start=balance(a);k=str(uuid.uuid4())
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda _:order(a,'buy',220,10,'IOC',k),range(2)))
    assert results[0]['id']==results[1]['id'] and sorted(x['replayed'] for x in results)==[False,True]
    assert balance(a)==start-2050 and balance(a,'SIM:NVA')==1000
    assert req('/fx/orders',{'market':'NVA-VLR','side':'buy','tif':'IOC','price_minor':'221','lots':'10'},a,k)[0]==409
    assert ok('/fx/markets/NVA-VLR/candles')['items'][0]['close']=='205'
    start=balance(a);bid=order(a,'buy',200,3); assert bid['status']=='open';assert balance(a)==start-600
    assert int(balances(a)['SIM:VLR']['fx_reserved_minor'])==600
    assert req('/fx/orders/'+bid['id']+'/cancel',token=b,method='POST')[0]==404
    # Own best quote blocks self-trade; IOC returns held funds.
    a_nva=balance(a,'SIM:NVA');assert order(a,'sell',200,1,'IOC')['status']=='cancelled';assert balance(a,'SIM:NVA')==a_nva
    order(b,'buy',205,3,'IOC');bvlr=balance(b);bnva=balance(b,'SIM:NVA')
    assert order(b,'sell',200,2,'IOC')['status']=='filled'
    assert balance(b)==bvlr+400 and balance(b,'SIM:NVA')==bnva-200
    assert balance(a,'SIM:NVA')==a_nva+200
    assert int(balances(a)['SIM:VLR']['fx_reserved_minor'])==200
    assert cancel(a,bid['id'])['status']=='cancelled'; assert cancel(a,bid['id'])['replayed']; assert balance(a)==start-400
    assert int(balances(a)['SIM:VLR']['fx_reserved_minor'])==0
    print('PASS: wallets, invalid currency, initial liquidity, replay/race, maker pricing, self trade prevention, partial fills, cancellation and ownership')
if __name__=='__main__':main()
