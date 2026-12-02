#!/usr/bin/env python3
"""Live integration test. Destructive fixture provisioning ONLY in disposable Compose DB."""
import os, subprocess, uuid, concurrent.futures
from pathlib import Path
from smoke import req, ok, make, receive_card, transfer_body, send_to_card
ROOT=Path(__file__).resolve().parents[1]

def key(): return str(uuid.uuid4())
import sqlite_fixture as fixture
def accounts(t): return {a['bank']:a for a in ok('/me',token=t)['accounts']}
def balance(t,bank='velora'): return int(accounts(t)[bank]['balance_minor'])
def bank_reserve(bank): return int(next(x for x in ok('/banks')['items'] if x['id']==bank)['reserve_minor'])
def submit(t):
    q=ok('/bank-applications/quote',token=t)
    return ok('/bank-applications',{'name':'Test Bank '+uuid.uuid4().hex,'tariff_version':q['version']},t,key())['id'],q

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_REGULATION_TEST')=='1','Requires explicit disposable database confirmation'
    fixture.reduced_tariff()
    founder,fa,fc=make(); reviewer,ra,rc=make(); customer,ca,cc=make()
    fixture.role("regulator_members",fc['username'],rc['username'])
    assert ok('/permissions',token=reviewer)['regulator']
    assert not ok('/permissions',token=customer)['regulator']
    assert req('/regulator/applications',token=customer)[0]==403
    start=balance(founder)
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        grants=list(pool.map(lambda _:ok('/progression',token=founder,method='POST'),range(2)))
    assert grants[0]['id']==grants[1]['id']
    assert sorted(g['replayed'] for g in grants)==[False,True]
    assert balance(founder)==start+int(grants[0]['amount_minor'])
    start=balance(founder); aid,q=submit(founder); cap=int(q['capital_minor']); total=int(q['total_minor']); fee=int(q['fee_minor'])
    route='/regulator/applications/'+aid+'/decision'; decision={'decision':'approve','reason':'Disposable integration review'}
    assert balance(founder)==start-total
    assert req(route,decision,customer)[0]==403
    assert req(route,decision,founder)[0]==403
    assert any(a['id']==aid for a in ok('/regulator/applications',token=reviewer)['items'])
    reserve_before=bank_reserve('velora')
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        reviewed=list(pool.map(lambda _:ok(route,decision,reviewer),range(2)))
    assert sorted(r['replayed'] for r in reviewed)==[False,True]
    bank=reviewed[0]['institution_id']; assert reviewed[0]['status']=='active'
    assert bank_reserve(bank)==cap and bank_reserve('velora')==reserve_before-cap
    assert req('/bank-applications/'+aid+'/cancel',token=founder,method='POST')[0]==409
    assert req(route,{**decision,'decision':'reject'},reviewer)[0]==409
    new=ok('/accounts',{'bank':bank},customer); assert ok('/accounts',{'bank':bank},customer)['id']==new['id']
    assert balance(customer,bank)==0
    before=balance(founder); reserve=bank_reserve(bank); source_reserve=bank_reserve('velora')
    home_card=receive_card(customer); bank_card=receive_card(customer,bank)
    assert home_card['number']!=bank_card['number'] and bank_card['bank']==bank
    q=ok('/transfers/quote',{'from_id':fa['id'],'card_number':home_card['number'],'amount_minor':'1000'},founder)
    assert {x['bank_name'] for x in q['options']}=={home_card['bank_name'],bank_card['bank_name']}
    p=next(x for x in q['options'] if x['bank_name']==bank_card['bank_name'])
    sibling=next(x for x in q['options'] if x['bank_name']==home_card['bank_name'])
    body={'quote_id':p['quote_id']}; idem=key()
    assert req('/transfers',body,customer,key())[0]==400
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        transfers=list(pool.map(lambda _:ok('/transfers',body,founder,idem),range(2)))
    assert transfers[0]['id']==transfers[1]['id'] and sorted(t['replayed'] for t in transfers)==[False,True]
    assert req('/transfers',{'quote_id':sibling['quote_id']},founder,key())[0]==400
    assert req('/transfers',transfer_body(founder,fa['id'],customer,1001,bank),founder,idem)[0]==409
    assert balance(founder)==before-1000 and balance(customer,bank)==1000
    assert bank_reserve(bank)==reserve+1000 and bank_reserve('velora')==source_reserve-1000
    assert req('/settlements',{'from_id':new['id'],'to_id':fa['id'],'amount_minor':'1000'},customer,key())[0]==400
    send_to_card(customer,new['id'],founder,1000)
    assert balance(founder)==before and balance(customer,bank)==0
    assert bank_reserve(bank)==reserve and bank_reserve('velora')==source_reserve
    own={'from_id':ca['id'],'to_id':new['id'],'amount_minor':'1000'}
    ok('/settlements',own,customer,key())
    assert balance(customer,bank)==1000
    ok('/settlements',{'from_id':new['id'],'to_id':ca['id'],'amount_minor':'1000'},customer,key())
    assert balance(customer,bank)==0
    start=balance(customer); rejected,q=submit(customer)
    outcome=ok('/regulator/applications/'+rejected+'/decision',{'decision':'reject','reason':'Disposable rejection review'},reviewer)
    assert outcome['status']=='rejected' and balance(customer)==start-fee
    assert req('/bank-applications/'+rejected+'/cancel',token=customer,method='POST')[0]==409
    fixture.ledger()
    print('PASS: role boundaries, self review, daily grant replay, approval/rejection, reserve movements, account opening, RTGS replay and return. Inspect SQL checks for zero rows.')
if __name__=='__main__': main()
