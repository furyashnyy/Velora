#!/usr/bin/env python3
"""Live integration test. Only use a fresh, disposable local database."""
import os, uuid
from smoke import req, ok, make
from regulation_smoke import sql, submit, ROOT

def key(): return str(uuid.uuid4())

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MANAGEMENT_TEST')=='1', 'Requires explicit disposable database confirmation'
    sql((ROOT/'tests/reduced_tariff_DISPOSABLE_ONLY.sql').read_text())
    owner, _, oc=make(); reviewer, _, rc=make(); analyst, _, ac=make(); pm, _, pc=make(); outsider, _, xc=make()
    sql("INSERT INTO regulator_members(user_id) SELECT id FROM users WHERE username='%s';" % rc['username'])
    def activate(t):
        a,_=submit(t)
        return ok('/regulator/applications/'+a+'/decision',{'decision':'approve','reason':'Disposable management test'},reviewer)['institution_id']
    bank=activate(owner); other=activate(outsider); path='/managed-banks/'+bank
    assert req('/managed-banks')[0]==401
    assert req(path,token=outsider)[0]==403
    assert req('/managed-banks/'+other,token=owner)[0]==403
    d=ok(path,token=owner)
    assert d['role']=='owner' and d['capital_registry']['share_bps']==10000
    assert int(d['report']['trial_balance_minor'])==0 and int(d['report']['equity_minor'])==int(d['capital_registry']['initial_capital_minor'])
    assert d['report']['customer_count']==0
    for token,c,role in [(analyst,ac,'analyst'),(pm,pc,'product_manager')]:
        body={'username':c['username'],'role':role,'version':0};k=key()
        assert req(path+'/invite',body,outsider,key())[0]==403
        result=ok(path+'/invite',body,owner,k);assert result['status']=='invited'
        assert ok(path+'/invite',body,owner,k)['replayed']
        assert req(path+'/invite',{**body,'role':'analyst' if role=='product_manager' else 'product_manager'},owner,k)[0]==409
        assert req(path,token=token)[0]==403
        assert any(i['bank']==bank for i in ok('/managed-banks',token=token)['invitations'])
        assert req(path+'/accept',{'version':0},token,key())[0]==409
        assert ok(path+'/accept',{'version':1},token,key())['status']=='active'
        assert ok(path,token=token)['role']==role
        assert req('/managed-banks/'+other,token=token)[0]==403
    a=ok(path,token=analyst);p=ok(path,token=pm)
    assert a['report'] and a['staff'] is None and a['drafts'] is None and a['events'] is None
    assert p['report'] is None and p['staff'] is None and p['drafts']==[]
    draft={'id':key(),'version':0,'name':'Test term','kind':'saving','rate_bps':400,'days':30,'min_minor':'10000','max_minor':'100000'}
    assert req(path+'/draft',draft,analyst,key())[0]==403
    assert req(path+'/draft',draft,outsider,key())[0]==403
    assert req(path+'/draft',{**draft,'max_minor':'1'},pm,key())[0]==400
    dk=key();assert ok(path+'/draft',draft,pm,dk)['version']==1
    assert ok(path+'/draft',draft,pm,dk)['replayed']
    assert req(path+'/draft',{**draft,'rate_bps':401},pm,dk)[0]==409
    assert req(path+'/draft',draft,pm,key())[0]==409
    assert ok(path+'/draft',{**draft,'version':1,'rate_bps':450},pm,key())['version']==2
    assert ok(path+'/archive',{'id':draft['id'],'version':2},owner,key())['archived']
    assert req(path+'/draft',{**draft,'version':3},pm,key())[0]==400
    assert req(path+'/revoke',{'username':ac['username'],'version':2},pm,key())[0]==403
    assert ok(path+'/revoke',{'username':pc['username'],'version':2},owner,key())['status']=='revoked'
    assert req(path,token=pm)[0]==403
    assert req(path+'/draft',{**draft,'id':key()},pm,key())[0]==403
    # Reinvite and decline; stale acceptance cannot resurrect a revoked role.
    assert ok(path+'/invite',{'username':pc['username'],'role':'analyst','version':3},owner,key())['version']==4
    assert req(path+'/accept',{'version':1},pm,key())[0]==409
    assert ok(path+'/decline',{'version':4},pm,key())['status']=='declined'
    assert req(path,token=pm)[0]==403
    d=ok(path,token=owner);assert d['drafts'][0]['archived'] and len(d['events'])>=10
    sql((ROOT/'tests/ledger_checks.sql').read_text())
    print('PASS: role isolation, invitation consent, revocation, replay, version conflicts, draft lifecycle, capital registry, trial balance')

if __name__=='__main__': main()
