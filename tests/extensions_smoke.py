#!/usr/bin/env python3
"""Live v0.15 scenarios. Fresh disposable database only: recall permanently stops a test product version."""
import os, uuid, concurrent.futures
from smoke import req, ok, make
from regulation_smoke import sql, balance

def k(): return str(uuid.uuid4())
def call(t,op,body,key=None): return ok('/extensions/'+op,body,t,key or k())
def snap(t): return ok('/extensions',token=t)
def transfer(t,src,dst,n): return ok('/transfers',{'from_id':src,'to_id':dst,'amount_minor':str(n)},t,k())
def company_balance(t,c): return int(next(x['balance_minor'] for x in ok('/companies',token=t)['items'] if x['id']==c))

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_EXTENSION_TEST')=='1'
    a,aa,ac=make(); b,ba,bc=make(); r,ra,rc=make(); s,sa,sc=make()
    assert req('/extensions')[0]==401
    sql("INSERT INTO regulator_members(user_id) SELECT id FROM users WHERE username IN ('%s','%s');"%(rc['username'],sc['username']))
    assert snap(r)['regulator'] and not snap(a)['regulator']
    # Request is not a debit. Only named payer can settle. Concurrent duplicate settlement exactly once.
    start_a,start_b=balance(a),balance(b); payload={'reference':ba['id'],'amount_minor':'500','text':'Virtual lunch'}; key=k()
    mr=call(a,'request',payload,key)['id']; assert call(a,'request',payload,key)['id']==mr
    assert req('/extensions/request',{**payload,'amount_minor':'501'},a,key)[0]==409
    assert balance(a)==start_a and balance(b)==start_b
    assert not snap(r)['requests']
    assert any(e['kind']=='money_requested' for e in ok('/notifications',token=b)['items'])
    pay={'reference':mr,'amount_minor':'500'}; assert req('/extensions/pay',pay,a,k())[0]==404
    assert req('/extensions/pay',{**pay,'amount_minor':'501'},b,k())[0]==400
    key=k()
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        res=list(pool.map(lambda _:call(b,'pay',pay,key),range(2)))
    assert res[0]['id']==res[1]['id']==mr and balance(a)==start_a+500 and balance(b)==start_b-500
    assert req('/extensions/pay',pay,b,k())[0]==409
    mr2=call(a,'request',payload)['id']; assert call(b,'decline',{'reference':mr2})['status']=='declined'
    mr3=call(a,'request',payload)['id']; assert call(a,'cancel_request',{'reference':mr3})['status']=='cancelled'
    mr4=call(a,'request',payload)['id']; sql("UPDATE money_requests SET expires_at=now()-interval '1 second' WHERE id='%s';"%mr4)
    assert next(x for x in snap(a)['requests'] if x['id']==mr4)['status']=='expired'
    assert req('/extensions/pay',{'reference':mr4,'amount_minor':'500'},b,k())[0]==409
    # Buy and cover a real simulation receipt. No arbitrary claims and no self-approval.
    products=ok('/shop/products')['items']; coffee=next(x for x in products if x['id']=='coffee')
    purchase=ok('/shop/purchases',{'product':'coffee','version':coffee['version'],'quantity':1},a,k())['id']
    e=next(x for x in snap(a)['eligible'] if x['id']==purchase); premium=int(e['premium_minor']); coverage=int(e['coverage_minor']); ver=snap(a)['terms']['version']; before=balance(a)
    body={'reference':purchase,'version':ver}; key=k()
    assert req('/extensions/protect',body,b,k())[0]==404
    assert req('/extensions/protect',{**body,'version':ver+1},a,k())[0]==409
    policy=call(a,'protect',body,key)['id']; assert call(a,'protect',body,key)['id']==policy
    assert balance(a)==before-premium and req('/extensions/protect',body,a,k())[0]==409
    assert req('/extensions/claim',{'reference':policy},a,k())[0]==409
    assert req('/extensions/claim',{'reference':policy},b,k())[0]==404
    recall={'product':'coffee','version':coffee['version'],'text':'Disposable simulation recall'}
    assert req('/extensions/recall',recall,a,k())[0]==403
    rid=call(r,'recall',recall)['id']; assert req('/extensions/approve_recall',{'reference':rid},r,k())[0]==403
    assert call(s,'approve_recall',{'reference':rid})['status']=='approved'
    assert next(x for x in ok('/shop/products')['items'] if x['id']=='coffee')['stock']=='0'
    assert req('/shop/purchases',{'product':'coffee','version':coffee['version'],'quantity':1},b,k())[0]==409
    key=k(); assert call(a,'claim',{'reference':policy},key)['amount_minor']==str(coverage)
    assert call(a,'claim',{'reference':policy},key)['replayed'] and balance(a)==before-premium+coverage
    assert req('/extensions/claim',{'reference':policy},a,k())[0]==409
    # Separate product: no recall, scheduled release of insurance reserve.
    other=next(x for x in products if x['id']!='coffee' and int(x['price_minor'])<=10000)
    purchase2=ok('/shop/purchases',{'product':other['id'],'version':other['version'],'quantity':1},b,k())['id']
    policy2=call(b,'protect',{'reference':purchase2,'version':ver})['id']
    sql("UPDATE protection_policies SET opened_at=now()-interval '40 days',expires_at=now()-interval '8 days' WHERE id='%s'; SELECT expire_protection();"%policy2)
    assert next(x for x in snap(b)['policies'] if x['id']==policy2)['status']=='expired'
    # Company payouts are proportional to actual holdings and keep recorded initial capital.
    for t,src in [(r,ra),(s,sa)]: transfer(t,src['id'],aa['id'],90000)
    q=ok('/companies/quote',token=a); cid=ok('/companies',{'name':'Distribution '+uuid.uuid4().hex,'tariff_version':q['version']},a,k())['id']
    # fund fee and capital floor through transparent transfers; test uses no balance edits
    # a may need more funding for the listing fee; use daily grant and a separate donor.
    donor,da,_=make(); donor2,da2,_=make(); donor3,da3,_=make()
    for t,src in [(donor,da),(donor2,da2),(donor3,da3)]: transfer(t,src['id'],aa['id'],100000)
    ok('/companies/'+cid+'/movements',{'direction':'contribution','counterparty':aa['id'],'amount_minor':'210000'},a,k())
    quote=ok('/investments',token=a); ok('/investments/issue',{'reference':cid,'quantity':100,'tariff_version':quote['tariff_version']},a,k())
    offer=ok('/investments/primary',{'reference':cid,'quantity':10,'price_minor':'100'},a,k())['id']
    ok('/investments/buy',{'reference':offer,'quantity':10,'price_minor':'100'},b,k())
    before_a,before_b,corp=balance(a),balance(b),company_balance(a,cid)
    body={'reference':cid,'amount_minor':'10'}; key=k()
    assert req('/extensions/distribute',body,b,k())[0]==404
    assert req('/extensions/distribute',{**body,'amount_minor':'1000000'},a,k())[0]==409
    d=call(a,'distribute',body,key); assert d['total_minor']=='1000' and call(a,'distribute',body,key)['replayed']
    assert balance(a)==before_a+900 and balance(b)==before_b+100 and company_balance(a,cid)==corp-1000
    assert next(x for x in snap(b)['distributions'] if x['id']==d['id'])['received_minor']=='100'
    assert not snap(r)['distributions']
    print('PASS: request consent/replay/expiry/notifications, insurance reserve/recall/claim/expiry, proportional payouts and isolation')
if __name__=='__main__':main()
