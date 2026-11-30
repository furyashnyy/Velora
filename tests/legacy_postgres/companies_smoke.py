#!/usr/bin/env python3
"""Disposable PostgreSQL/server only. Tests company fee and capital accounting."""
from smoke import req,ok,make
import uuid, concurrent.futures

def main():
    a,aa,_=make(); b,bb,_=make(); c,cc,_=make()
    q=ok('/companies/quote',token=a); total=int(q['total_minor']); start=int(aa['balance_minor'])
    assert total==int(q['fee_minor'])+int(q['capital_minor'])
    body={'name':'Test '+uuid.uuid4().hex,'tariff_version':q['version']}; key=str(uuid.uuid4())
    assert req('/companies',body,a,key)[0]==409
    for token,account in [(b,bb),(c,cc)]:
        ok('/transfers',{'from_id':account['id'],'to_id':aa['id'],'amount_minor':account['balance_minor']},token,str(uuid.uuid4()))
    before=int(ok('/me',token=a)['accounts'][0]['balance_minor']); assert before>=total
    assert req('/companies',{**body,'tariff_version':q['version']+1},a,str(uuid.uuid4()))[0]==409
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda _:ok('/companies',body,a,key),range(2)))
    assert results[0]['id']==results[1]['id'];assert sorted(x['replayed'] for x in results)==[False,True]
    assert req('/companies',{**body,'name':body['name']+' X'},a,key)[0]==409
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==before-total
    items=ok('/companies',token=a)['items']; assert len(items)==1 and items[0]['balance_minor']==q['capital_minor']
    assert not ok('/companies',token=b)['items']
    types=[x['type'] for x in ok('/history',token=a)['items']]; assert types.count('company_fee')==1 and types.count('company_capital')==1
    assert req('/companies')[0]==401
    print('PASS: company insufficient funds, stale tariff, concurrent replay, isolated capital, owner scope')
if __name__=='__main__':main()
