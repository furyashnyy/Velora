#!/usr/bin/env python3
"""Live integration test against a disposable database. No real money."""
from smoke import send_to_card, transfer_body, req, ok, make
from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4


def key():
    return str(uuid4())


def personal(t):
    a = ok('/me', token=t)['accounts'][0]
    return int(a['balance_minor']), int(a['reserved_minor'])


def main():
    merchant, ma, _ = make()
    buyer, ba, _ = make()
    donor1, d1, _ = make()
    donor2, d2, _ = make()
    for t, a in [(donor1, d1), (donor2, d2)]:
        send_to_card(t,a['id'],merchant,a['balance_minor'])
    q = ok('/companies/quote', token=merchant)
    cid = ok('/companies', {'name': 'Shop '+uuid4().hex, 'tariff_version': q['version']}, merchant, key())['id']
    def corporate():
        return int(next(x for x in ok('/companies', token=merchant)['items'] if x['id']==cid)['balance_minor'])
    before = corporate()
    q = ok('/network/quote', token=merchant)
    m = {'company_id': cid, 'tariff_version': q['version']}
    assert req('/network/merchants', m, buyer, key())[0] == 404
    k = key()
    mid = ok('/network/merchants', m, merchant, k)['id']
    assert ok('/network/merchants', m, merchant, k)['id'] == mid
    assert req('/network/merchants', m, merchant, key())[0] == 409
    t = {'merchant_id': mid, 'tariff_version': q['version'], 'name': 'Test POS'}
    k = key()
    tid = ok('/network/terminals', t, merchant, k)['id']
    assert ok('/network/terminals', t, merchant, k)['id'] == tid
    assert req('/network/terminals', {**t,'name':'different'}, merchant, k)[0] == 409
    start_company = before-int(q['merchant_fee_minor'])-int(q['terminal_fee_minor'])
    assert corporate() == start_company
    assert not ok('/network/merchants', token=buyer)['items']
    invoice = {'terminal_id': tid,'amount_minor':'2500','description':'Simulation purchase'}
    assert req('/network/payments', invoice, buyer, key())[0] == 404
    k = key()
    pid = ok('/network/payments', invoice, merchant, k)['id']
    assert ok('/network/payments', invoice, merchant, k)['id'] == pid
    assert req('/network/payments', {**invoice,'amount_minor':'2501'}, merchant, k)[0] == 409
    merchant_list = '/network/merchant-payments'
    assert req(merchant_list)[0] == 401
    assert ok(merchant_list + '?summary=true', token=buyer)['items'] == []
    own = ok(merchant_list + '?search=' + pid + '&status=pending&terminal=' + tid + '&summary=true', token=merchant)
    assert [row['id'] for row in own['items']] == [pid]
    assert own['summary'] == {'captured_minor': '0', 'authorized_minor': '0'}
    assert req(merchant_list + '?status=unknown', token=merchant)[0] == 400
    route = '/network/payments/'+pid
    assert req(route)[0] == 401
    assert ok(route, token=buyer)['amount_minor'] == '2500'
    card = ok('/cards', {'design':'azure'}, buyer, key())['id']
    auth = {'card_id':card,'amount_minor':'2500'}
    start = personal(buyer)
    assert req(route+'/authorize', auth, donor1)[0] == 409
    assert req(route+'/authorize', {**auth,'amount_minor':'1'}, buyer)[0] == 400
    ok('/cards/'+card+'/status', {'status':'frozen','version':1}, buyer)
    assert req(route+'/authorize', auth, buyer)[0] == 409
    ok('/cards/'+card+'/status', {'status':'active','version':2}, buyer)
    assert req(route+'/capture', token=merchant, method='POST')[0] == 409
    with ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda _:ok(route+'/authorize',auth,buyer),range(2)))
    assert sorted(x['replayed'] for x in results)==[False,True]
    assert personal(buyer)==(start[0]-2500,start[1]+2500)
    assert corporate()==start_company
    assert req(route, token=donor1)[0]==404
    assert req(route+'/capture', token=buyer, method='POST')[0]==404
    # Held funds cannot be transferred from the deposit.
    assert req('/transfers',transfer_body(buyer,ba['id'],merchant,start[0]),buyer,key())[0]==409
    with ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda _:ok(route+'/capture',token=merchant,method='POST'),range(2)))
    assert sorted(x['replayed'] for x in results)==[False,True]
    assert personal(buyer)==(start[0]-2500,start[1]) and corporate()==start_company+2500
    assert req(route+'/cancel',token=buyer,method='POST')[0]==409
    assert ok(route+'/refund',token=merchant,method='POST')['status']=='refunded'
    assert ok(route+'/refund',token=merchant,method='POST')['replayed']
    assert personal(buyer)==start and corporate()==start_company
    pid=ok('/network/payments',invoice,merchant,key())['id']; route='/network/payments/'+pid
    ok(route+'/authorize',auth,buyer)
    ok(route+'/cancel',token=buyer,method='POST')
    assert personal(buyer)==start and corporate()==start_company
    assert req(route+'/capture',token=merchant,method='POST')[0]==409
    assert ok(route+'/cancel',token=buyer,method='POST')['replayed']
    # Concurrent capture and cancel: one terminal state wins, no duplicate settlement.
    pid=ok('/network/payments',invoice,merchant,key())['id']; route='/network/payments/'+pid
    ok(route+'/authorize',auth,buyer)
    with ThreadPoolExecutor(2) as pool:
        a=pool.submit(req,route+'/capture',token=merchant,method='POST')
        b=pool.submit(req,route+'/cancel',token=buyer,method='POST')
        assert sorted([a.result()[0],b.result()[0]])==[200,409]
    final=ok(route,token=buyer)['status']
    if final=='captured': ok(route+'/refund',token=merchant,method='POST')
    else: assert final=='cancelled'
    assert personal(buyer)==start and corporate()==start_company
    print('PASS: merchant and terminal fees, scope, idempotency, card status, holds, concurrent capture/cancel, refund')

if __name__=='__main__': main()
