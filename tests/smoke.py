#!/usr/bin/env python3
"""Run against a disposable started instance, never production. Stdlib only."""
import json, os, urllib.request, urllib.error, uuid, concurrent.futures
BASE=os.environ.get('TEST_BASE_URL','http://127.0.0.1:8080')
def req(path, data=None, token=None, key=None, method=None):
    headers={'Content-Type':'application/json'}
    if token: headers['Authorization']='Bearer '+token
    if key: headers['Idempotency-Key']=key
    request=urllib.request.Request(BASE+'/api/v1'+path,data=json.dumps(data).encode() if data is not None else None,headers=headers,method=method)
    try:
        with urllib.request.urlopen(request,timeout=20) as r: return r.status,json.load(r)
    except urllib.error.HTTPError as e: return e.code,json.load(e)
def ok(*a,**kw):
    code,data=req(*a,**kw);assert code==200,(code,data);return data
def make():
    c={'username':'test_'+uuid.uuid4().hex[:16],'password':uuid.uuid4().hex};t=ok('/auth/register',c)['token'];m=ok('/me',token=t)['accounts'][0];assert req('/auth/register',c)[0]==409;return t,m,c

def main():
    assert req('/me')[0]==401
    catalog=ok('/catalog'); assert len(catalog['currencies'])==3; assert sum(x['kind']=='central_bank' for x in catalog['institutions'])==3
    a,aa,ca=make();b,bb,cb=make();start_a=int(aa['balance_minor']);start_b=int(bb['balance_minor']);assert start_a>100
    assert len(ok('/history',token=a)['items'])==1
    p={'from_id':aa['id'],'to_id':bb['id'],'amount_minor':'100'};k=str(uuid.uuid4())
    assert req('/transfers',p,b,str(uuid.uuid4()))[0]==404
    assert req('/transfers',{**p,'amount_minor':'0'},a,str(uuid.uuid4()))[0]==400
    result=ok('/transfers',p,a,k);assert result['status']=='settled';assert ok('/transfers',p,a,k)['id']==result['id'];assert req('/transfers',{**p,'amount_minor':'101'},a,k)[0]==409
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==start_a-100
    assert int(ok('/me',token=b)['accounts'][0]['balance_minor'])==start_b+100
    p['amount_minor']=str(start_a-100)
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        statuses=list(pool.map(lambda _:req('/transfers',p,a,str(uuid.uuid4()))[0],range(2)))
    assert sorted(statuses)==[200,409],statuses
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==0
    assert int(ok('/me',token=b)['accounts'][0]['balance_minor'])==start_a+start_b
    ok('/auth/logout',token=a,method='POST');assert req('/me',token=a)[0]==401
    assert ok('/auth/login',ca)['token']!=a
    print('Smoke: registry, registration, duplicate grant, ownership, replay, mismatch, concurrent spend, conservation, logout passed')
if __name__=='__main__':main()
