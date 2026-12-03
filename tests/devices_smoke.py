#!/usr/bin/env python3
"""Live integration for scoped device credentials; disposable DB only."""
from smoke import send_to_card, req,ok,make
from uuid import uuid4
from concurrent.futures import ThreadPoolExecutor

def k(): return str(uuid4())
def main():
    owner,oa,_=make();buyer,ba,_=make();d1,a1,_=make();d2,a2,_=make()
    for t,a in [(d1,a1),(d2,a2)]:send_to_card(t,a['id'],owner,a['balance_minor'])
    q=ok('/companies/quote',token=owner);cid=ok('/companies',{'name':'POS '+uuid4().hex,'tariff_version':q['version']},owner,k())['id']
    q=ok('/network/quote',token=owner);mid=ok('/network/merchants',{'company_id':cid,'tariff_version':q['version']},owner,k())['id']
    tids=[ok('/network/terminals',{'merchant_id':mid,'tariff_version':q['version'],'name':name},owner,k())['id'] for name in ['POS A','POS B']]
    path='/network/terminals/'+tids[0]+'/credential';other='/network/terminals/'+tids[1]+'/credential'
    assert req(path,token=buyer)[0]==404
    assert req(path,{'expected_id':None},buyer)[0]==404
    assert ok(path,token=owner)['credential'] is None
    a=ok(path,{'expected_id':None},owner);b=ok(other,{'expected_id':None},owner);ka=a['device_key'];kb=b['device_key']
    assert req('/me',token=ka)[0]==401 and req('/device/info',token=owner)[0]==401
    assert req(path,{'expected_id':None},owner)[0]==409
    assert 'device_key' not in ok(path,token=owner)['credential'] and 'token_hash' not in ok(path,token=owner)['credential']
    assert ok('/device/info',token=ka)['terminal_id']==tids[0]
    assert ok('/device/info',token=kb)['terminal_id']==tids[1]
    setting='/network/terminals/'+tids[0]+'/authorization'
    assert req(setting)[0]==401
    assert req(setting,token=buyer)[0]==404
    assert req(setting,{'amount_minor':'200'},buyer)[0]==404
    assert req(setting,{'amount_minor':'200'},ka)[0]==401
    assert ok(setting,token=owner)=={'amount_minor':None}
    assert req(setting,{},owner)[0]==422
    assert req(setting,{'amount_minor':200},owner)[0]==422
    assert req(setting,{'amount_minor':'0'},owner)[0]==400
    assert ok(setting,{'amount_minor':'200'},owner)=={'amount_minor':'200'}
    assert ok(setting,token=owner)=={'amount_minor':'200'}
    assert ok('/device/info',token=ka)['authorization_amount_minor']=='200'
    assert ok('/device/info',token=kb)['authorization_amount_minor'] is None
    terminals=ok('/network/merchants',token=owner)['items'][0]['terminals']
    assert next(t for t in terminals if t['id']==tids[0])['authorization_amount_minor']=='200'
    assert ok(setting,{'amount_minor':None},owner)=={'amount_minor':None}
    assert ok('/device/info',token=ka)['authorization_amount_minor'] is None
    shop='/network/merchants/'+mid+'/card-authorization'
    opts={'enabled':True,'amount_minor':'200','version':0}
    assert ok(shop,opts,owner)=={**opts,'version':1}
    assert ok('/device/info',token=ka)['authorization_amount_minor']=='200'
    assert ok('/device/info',token=kb)['authorization_amount_minor']=='200'
    assert ok(setting,{'amount_minor':'250'},owner)=={'amount_minor':'250'}
    assert ok('/device/info',token=ka)['authorization_amount_minor']=='250'
    assert ok('/device/info',token=kb)['authorization_amount_minor']=='200'
    ok(shop,{**opts,'enabled':False,'version':1},owner)
    info=ok('/device/info',token=ka)
    assert info['card_authorization_enabled'] is False and info['authorization_amount_minor'] is None
    blocked={'amount_minor':'450','description':'Disabled estimated order','card_authorization':True}
    assert req('/device/payments',blocked,ka,k())==(409,{'error':'merchant_card_authorization_disabled'})
    inv={'amount_minor':'450','description':'Simulation coffee'};key=k()
    assert req('/device/payments',{**inv,'terminal_id':tids[1]},ka,key)[0]==422
    with ThreadPoolExecutor(2) as pool:
        v=list(pool.map(lambda _:ok('/device/payments',inv,ka,key),range(2)))
    assert v[0]['id']==v[1]['id'] and sorted(x['replayed'] for x in v)==[False,True]
    pid=v[0]['id'];assert all(x['checkout_path']=='/pay/'+pid for x in v);route='/device/payments/'+pid
    assert req('/device/payments',{**inv,'amount_minor':'451'},ka,key)[0]==409
    assert req(route,token=kb)[0]==404 and not ok('/device/payments',token=kb)['items']
    assert req(route+'/capture',{},kb)[0]==404 and req(route+'/cancel',{},kb)[0]==404
    assert req(route+'/capture',{},ka)[0]==409 and req(route+'/refund',{},ka)[0]==400
    assert req('/network/payments/'+pid+'/authorize',{'card_id':str(uuid4()),'amount_minor':'450'},ka)[0]==401
    card=ok('/cards',{'design':'azure'},buyer,k())['id'];start=int(ok('/me',token=buyer)['accounts'][0]['balance_minor'])
    ok('/network/payments/'+pid+'/authorize',{'card_id':card,'amount_minor':'450'},buyer)
    assert ok(route,token=ka)['status']=='authorized';assert ok(route+'/capture',{},ka)['status']=='captured';assert ok(route+'/capture',{},ka)['replayed']
    assert int(ok('/me',token=buyer)['accounts'][0]['balance_minor'])==start-450
    r=ok(path,{'expected_id':a['id']},owner);kr=r['device_key'];assert req('/device/info',token=ka)[0]==401
    assert req(path+'/revoke',{'expected_id':a['id']},owner)[0]==409
    assert ok('/device/info',token=kr)['terminal_id']==tids[0]
    p=ok('/device/payments',inv,kr,k())['id'];assert ok('/device/payments/'+p+'/cancel',{},kr)['status']=='cancelled'
    ok(path+'/revoke',{'expected_id':r['id']},owner);assert req('/device/info',token=kr)[0]==401
    assert ok('/device/info',token=kb)['terminal_id']==tids[1]
    print('PASS: device scope, no session escalation, replay/concurrency, authorization, capture, cancel, rotation/revocation, buyer balance')
if __name__=='__main__': main()
