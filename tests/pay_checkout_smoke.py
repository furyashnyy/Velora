#!/usr/bin/env python3
"""Exercise hosted checkout/card number against an explicitly disposable Velora instance."""
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

from smoke import BASE, make, ok, req
from sqlite_fixture import connect


def key():
    return str(uuid4())


def new_card(token):
    cid = ok('/cards', {'design': 'azure', 'network': 'velora', 'currency': 'SIM:VLR'}, token, key())['id']
    return cid, ok('/cards/' + cid, token=token)['card']['number']


def main():
    owner, _, _ = make()
    buyer, _, _ = make()
    _, merchant_number = new_card(owner)
    for _ in range(2):
        donor, account, _ = make()
        quote = ok('/transfers/quote', {
            'from_id': account['id'], 'card_number': merchant_number,
            'amount_minor': account['balance_minor'],
        }, donor)['options'][0]['quote_id']
        ok('/transfers', {'quote_id': quote}, donor, key())
    q = ok('/companies/quote', token=owner)
    cid = ok('/companies', {'name': 'Pay ' + uuid4().hex, 'tariff_version': q['version']}, owner, key())['id']
    q = ok('/network/quote', token=owner)
    mid = ok('/network/merchants', {'company_id': cid, 'tariff_version': q['version']}, owner, key())['id']
    tid = ok('/network/terminals', {'merchant_id': mid, 'tariff_version': q['version'], 'name': 'Test POS'}, owner, key())['id']
    invoice = {'terminal_id': tid, 'amount_minor': '2500', 'description': 'Simulation only'}
    pid = ok('/network/payments', invoice, owner, key())['id']
    page = BASE + '/pay/' + pid
    with urllib.request.urlopen(page, timeout=20) as r:
        assert r.status == 200 and b'Velora Fast Pay' in r.read()
    public = '/pay/checkout/' + pid
    detail = ok(public)
    assert detail['status'] == 'pending' and detail['amount_minor'] == '2500'
    assert detail['currency'] == 'SIM:VLR' and detail['bank_url'].endswith('/bank?checkout=' + pid)
    assert not {'buyer', 'card_id', 'merchant_owner', 'bank_account', 'return_url'} & detail.keys()
    assert req('/pay/checkout/' + key())[0] == 404
    if detail['fast_pay']:
        with urllib.request.urlopen(BASE + '/api/v1' + public + '/qr.svg', timeout=20) as r:
            image = r.read()
            assert r.status == 200 and r.headers['Content-Type'].startswith('image/svg+xml')
            assert image.startswith(b'<svg') and b'<path d="M4 4' in image
    else:
        assert req(public + '/qr.svg')[0] == 503
    card, number = new_card(buyer)
    auth = '/network/payments/' + pid + '/authorize-card'
    body = {'card_number': number, 'amount_minor': '2500'}
    assert req(auth, body)[0] == 401
    assert req(auth, body, owner)[0] == 409
    assert req(auth, {**body, 'card_number': '4111111111111111'}, buyer)[0] == 409
    assert req(auth, {**body, 'amount_minor': '1'}, buyer)[0] == 400
    ok('/cards/' + card + '/status', {'status': 'frozen', 'version': 1}, buyer)
    assert req(auth, body, buyer)[0] == 409
    ok('/cards/' + card + '/status', {'status': 'active', 'version': 2}, buyer)
    start = int(ok('/me', token=buyer)['accounts'][0]['balance_minor'])
    with ThreadPoolExecutor(2) as workers:
        calls = list(workers.map(lambda _: ok(auth, body, buyer), range(2)))
    assert sorted(x['replayed'] for x in calls) == [False, True]
    assert ok(public)['status'] == 'authorized'
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500
    assert req('/network/payments/' + pid + '/capture', token=buyer, method='POST')[0] == 404
    assert ok('/network/payments/' + pid + '/capture', token=owner, method='POST')['status'] == 'captured'
    assert ok(public)['status'] == 'captured'
    # Create an already expired, valid historical invoice only in the guarded live test DB.
    expired = key()
    with connect(write=True) as db:
        db.execute("""INSERT INTO payment_intents(id,terminal_id,idem,amount,description,created_at,expires_at,changed_at)
            VALUES(?,?,?,?,?,unixepoch()-1000,unixepoch()-100,unixepoch()-1000)""",
            (expired, tid, key(), 2500, 'Expired test invoice'))
    assert ok('/pay/checkout/' + expired)['status'] == 'expired'
    expired_auth = '/network/payments/' + expired + '/authorize-card'
    assert req(expired_auth, body, buyer)[0] == 409
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500
    print('PASS: hosted checkout, public status, configured QR, ownership, synthetic card format, amount, lifecycle, atomic payment replay')


if __name__ == '__main__':
    main()
