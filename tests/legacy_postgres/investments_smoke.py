#!/usr/bin/env python3
"""Live integration test, only disposable database; never run on production."""
import os, uuid, concurrent.futures
from smoke import req, ok, make
from regulation_smoke import sql, ROOT, balance

def key(): return str(uuid.uuid4())
def command(token, op, data, idem=None): return ok('/investments/'+op,data,token,idem or key())
def position(token, company): return next((h for h in ok('/investments',token=token)['holdings'] if h['company']==company),None)
def company_balance(token, company): return int(next(c['balance_minor'] for c in ok('/companies',token=token)['items'] if c['id']==company))

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_INVESTMENT_TEST')=='1'
    founder, fa, _=make(); buyer, _, _=make(); other, _, _=make(); d1,a1,_=make(); d2,a2,_=make()
    for t,a in [(d1,a1),(d2,a2)]: ok('/transfers',{'from_id':a['id'],'to_id':fa['id'],'amount_minor':a['balance_minor']},t,key())
    quote=ok('/companies/quote',token=founder)
    cid=ok('/companies',{'name':'Share Test '+uuid.uuid4().hex,'tariff_version':quote['version']},founder,key())['id']
    share_quote=ok('/investments',token=founder); fee=int(share_quote['fee_minor']); initial=company_balance(founder,cid)
    assert req('/investments')[0]==401
    issue={'reference':cid,'quantity':100,'tariff_version':share_quote['tariff_version']}
    assert req('/investments/issue',issue,buyer,key())[0]==403
    assert req('/investments/issue',{**issue,'tariff_version':issue['tariff_version']+1},founder,key())[0]==409
    idem=key(); assert command(founder,'issue',issue,idem)['status']=='issued'; assert command(founder,'issue',issue,idem)['replayed']
    assert req('/investments/issue',{**issue,'quantity':101},founder,idem)[0]==409
    assert company_balance(founder,cid)==initial-fee and position(founder,cid)['units']==100
    offer={'reference':cid,'quantity':10,'price_minor':'100'}; oid=command(founder,'primary',offer)['id']
    assert position(founder,cid)['available']==90
    assert req('/investments/sell',{**offer,'quantity':91},founder,key())[0]==409
    assert req('/investments/primary',offer,buyer,key())[0] in (403,409)
    buy={'reference':oid,'quantity':4,'price_minor':'100'}; before=balance(buyer); cb=company_balance(founder,cid)
    assert req('/investments/buy',buy,founder,key())[0]==409
    assert req('/investments/buy',{**buy,'price_minor':'99'},buyer,key())[0]==409
    assert req('/investments/cancel',{'reference':oid},other,key())[0]==403
    idem=key()
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        res=list(pool.map(lambda _:command(buyer,'buy',buy,idem),range(2)))
    assert res[0]['id']==res[1]['id'] and sorted(x['replayed'] for x in res)==[False,True]
    assert balance(buyer)==before-400 and company_balance(founder,cid)==cb+400
    assert position(buyer,cid)['units']==4 and position(founder,cid)['units']==96 and position(founder,cid)['available']==90
    command(founder,'cancel',{'reference':oid}); assert position(founder,cid)['available']==96
    sid=command(buyer,'sell',{'reference':cid,'quantity':3,'price_minor':'150'})['id']; before=balance(other); seller_before=balance(buyer)
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda _:req('/investments/buy',{'reference':sid,'quantity':3,'price_minor':'150'},other,key())[0],range(2)))
    assert sorted(results)==[200,409],results
    assert balance(other)==before-450 and balance(buyer)==seller_before+450
    assert position(other,cid)['units']==3 and position(buyer,cid)['units']==1 and company_balance(founder,cid)==cb+400
    assert not ok('/investments',token=d1)['trades']
    sql((ROOT/'tests/ledger_checks.sql').read_text())
    print('PASS: issuance, scoped ownership, tariff, replay, reservations, partial primary placement, secondary purchase, concurrency and balances. Inspect SQL results.')
if __name__=='__main__':main()
