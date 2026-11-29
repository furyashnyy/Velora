#!/usr/bin/env python3
"""Live v0.8 scenario. Fresh disposable database only; never run in production."""
import os, uuid, concurrent.futures
from smoke import req, ok, make
from regulation_smoke import sql

def key(): return str(uuid.uuid4())
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MONETARY_TEST') == '1'
    a, _, ac = make(); b, _, bc = make(); outsider, _, _ = make()
    sql("INSERT INTO cb_members SELECT 'cb-vlr',id,'proposer' FROM users WHERE username='%s'; INSERT INTO cb_members SELECT 'cb-vlr',id,'reviewer' FROM users WHERE username IN ('%s','%s');" % (ac['username'],ac['username'],bc['username']))
    root='/central-banks/cb-vlr'; gov=root+'/governance'
    assert len(ok('/central-banks')['items'])==3
    assert req(gov)[0]==401
    assert ok(gov,token=outsider)['items']==[]
    before=ok(root)['summary']; version=before['version']; base=int(before['monetary_base_minor']); fund=int(before['facility_minor'])
    body={'kind':'issue','expected_version':version,'amount_minor':'10000','reason':'Disposable issuance test'}
    assert req(gov,body,outsider,key())[0]==403
    assert req('/central-banks/cb-nva/governance',body,a,key())[0]==403
    k=key(); q=ok(gov,body,a,k); assert ok(gov,body,a,k)['id']==q['id']
    assert req(gov,{**body,'amount_minor':'20000'},a,k)[0]==409
    route=root+'/proposals/'+q['id']+'/decision'; decision={'decision':'approve','reason':'Disposable second reviewer'}
    assert req(route,decision,a)[0]==403; assert req(route,decision,outsider)[0]==403
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        out=list(pool.map(lambda _:ok(route,decision,b),range(2)))
    assert sorted(x['replayed'] for x in out)==[False,True]
    after=ok(root)['summary']; assert int(after['monetary_base_minor'])==base+10000 and int(after['facility_minor'])==fund+10000
    q=ok(gov,{**body,'kind':'withdraw'},a,key()); ok(root+'/proposals/'+q['id']+'/decision',decision,b)
    after=ok(root)['summary']; assert int(after['monetary_base_minor'])==base and int(after['facility_minor'])==fund
    policy={'kind':'policy','expected_version':version,'key_bps':550,'deposit_bps':350,'lending_bps':750,'reserve_bps':1200,'reason':'Disposable policy revision'}
    assert req(gov,{**policy,'deposit_bps':800},a,key())[0]==400
    stale=ok(gov,body,a,key()); q=ok(gov,policy,a,key()); ok(root+'/proposals/'+q['id']+'/decision',decision,b)
    after=ok(root); assert after['summary']['version']==version+1 and after['summary']['key_bps']==550
    assert after['history'][0]['version']==version+1
    assert req(root+'/proposals/'+stale['id']+'/decision',decision,b)[0]==409
    ok(root+'/proposals/'+stale['id']+'/decision',{'decision':'reject','reason':'Outdated proposal'},b)
    assert all(x['reconciled'] for x in ok(root)['banks'])
    print('PASS: CB scoped roles, no self-approval, replay, issuance/withdrawal, policy history and stale rejection')
if __name__=='__main__': main()
