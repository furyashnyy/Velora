#!/usr/bin/env python3
"""Exercise hosted checkout/card number against an explicitly disposable Velora instance."""
import json
import re
import urllib.error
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
    buyer_fixture = make()
    buyer, _, _ = buyer_fixture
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
    reveal = '/cards/' + card + '/reveal'
    challenge_route = reveal + '/challenge'
    _, _, buyer_login = buyer_fixture
    assert req(challenge_route, {})[0] == 401
    assert req(challenge_route, {}, owner)[0] == 404
    assert 'cvv' not in ok('/cards/' + card, token=buyer)['card']
    assert all('cvv' not in item and 'number' not in item for item in ok('/cards', token=buyer)['items'])
    assert req(reveal, {}, buyer)[0] == 422
    cookie = {'Content-Type': 'application/json', 'Cookie': '__Host-velora_session=' + buyer}
    def cookie_request(route, body, origin):
        return urllib.request.Request(BASE + '/api/v1' + route, data=json.dumps(body).encode(),
                                      headers={**cookie, 'Origin': origin})
    def assert_cross_origin_blocked(route, body):
        try:
            urllib.request.urlopen(cookie_request(route, body, 'https://other.invalid'), timeout=20)
        except urllib.error.HTTPError as error:
            assert error.code == 403
        else:
            raise AssertionError('Cross-origin reveal request was accepted')
    assert_cross_origin_blocked(challenge_route, {})
    with urllib.request.urlopen(cookie_request(challenge_route, {}, BASE), timeout=20) as response:
        assert response.headers['Cache-Control'] == 'no-store'
        challenge = json.load(response)
    assert set(challenge) == {'challenge_id', 'expires_in'} and challenge['expires_in'] == 300
    proof = {'challenge_id': challenge['challenge_id']}
    assert_cross_origin_blocked(reveal, proof)
    assert req(reveal, proof)[0] == 401
    assert req(reveal, {**proof, 'challenge_id': key()}, buyer)[0] == 404
    assert req(reveal, proof, owner)[0] == 404
    other_session = ok('/auth/login', buyer_login)['token']
    assert req(reveal, proof, other_session)[0] == 404
    assert req(reveal, {**proof, 'credential': 'unexpected-field'}, buyer)[0] == 422
    with urllib.request.urlopen(cookie_request(reveal, proof, BASE), timeout=20) as response:
        assert response.headers['Cache-Control'] == 'no-store'
        assert response.status == 200
        disclosed = json.load(response)
    assert set(disclosed) == {'cvv'} and re.fullmatch(r'[0-9]{3}', disclosed['cvv'])
    assert req(reveal, proof, buyer)[0] == 404
    body = {'card_number': number, 'amount_minor': '2500', 'cvv': disclosed['cvv']}
    wrong_cvv = '001' if disclosed['cvv'] == '000' else '000'
    rejected = (409, {'error': 'payment_unavailable'})
    start = int(ok('/me', token=buyer)['accounts'][0]['balance_minor'])
    assert req(auth, body)[0] == 401
    assert req(auth, body, owner) == rejected
    assert req(auth, {**body, 'card_number': '4111111111111111'}, buyer) == rejected
    assert req(auth, {k: v for k, v in body.items() if k != 'cvv'}, buyer)[0] == 422
    assert req(auth, {**body, 'cvv': wrong_cvv}, buyer) == rejected
    assert req(auth, {**body, 'cvv': '１２３'}, buyer) == rejected
    assert req(auth, {**body, 'amount_minor': '1'}, buyer)[0] == 400
    ok('/cards/' + card + '/status', {'status': 'frozen', 'version': 1}, buyer)
    assert req(challenge_route, {}, buyer)[0] == 404
    assert req(auth, body, buyer) == rejected
    ok('/cards/' + card + '/status', {'status': 'active', 'version': 2}, buyer)
    assert ok(public)['status'] == 'pending'
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start
    with connect() as db:
        assert db.execute("SELECT count(*) FROM payment_actions WHERE payment_id=? AND action<>'created'", (pid,)).fetchone()[0] == 0
    with ThreadPoolExecutor(2) as workers:
        calls = list(workers.map(lambda _: ok(auth, body, buyer), range(2)))
    assert sorted(x['replayed'] for x in calls) == [False, True]
    assert req(auth, {**body, 'cvv': wrong_cvv}, buyer) == rejected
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
    print('PASS: hosted checkout, public status, configured QR, ownership, simulated CVV/masking, no reserve on rejection, amount, lifecycle, atomic payment replay')


if __name__ == '__main__':
    main()
