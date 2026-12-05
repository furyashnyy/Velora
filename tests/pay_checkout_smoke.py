#!/usr/bin/env python3
"""Exercise hosted checkout/card number against an explicitly disposable Velora instance."""
import json
import re
import urllib.error
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

from smoke import BASE, make, ok, req
from sqlite_fixture import connect, schedule_payments, wait_for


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
    # These use the existing typed-card and saved-card paths, not a bypass.
    settings = {'authorization_hold_seconds': 60, 'verification_only': True}
    test_invoice = {**invoice, **settings, 'amount_minor': '175', 'description': 'Temporary verification'}
    for invalid in ({**test_invoice, 'authorization_hold_seconds': 59},
                    {**test_invoice, 'authorization_hold_seconds': 3601},
                    {**test_invoice, 'authorization_hold_seconds': None}):
        assert req('/network/payments', invalid, owner, key())[0] == 400
    invoice_key = key()
    created = ok('/network/payments', test_invoice, owner, invoice_key)
    vid = created['id']
    vdetail = '/network/payments/' + vid
    vpublic = '/pay/checkout/' + vid
    assert created['verification_only'] is True and created['authorization_hold_seconds'] == 60 and created['hold_expires_at'] is None
    assert req('/network/payments', {**test_invoice, 'authorization_hold_seconds': 61}, owner, invoice_key)[0] == 409
    assert req('/network/payments', {**test_invoice, 'verification_only': False}, owner, invoice_key)[0] == 409
    assert ok('/network/payments', test_invoice, owner, invoice_key)['replayed'] is True
    assert ok(vpublic)['hold_expires_at'] is None and ok(vpublic)['verification_only'] is True
    assert ok(vdetail, token=buyer)['verification_only'] is True
    assert ok(vdetail + '/authorize-card', {**body, 'amount_minor': '175'}, buyer)['status'] == 'authorized'
    armed = ok(vpublic)
    with connect() as db:
        changed, original = db.execute('SELECT changed_at,expires_at FROM payment_intents WHERE id=?', (vid,)).fetchone()
    assert armed['hold_expires_at'] == changed + 60 < original
    assert ok(vdetail, token=owner)['hold_expires_at'] == armed['hold_expires_at']
    listed = ok('/network/merchant-payments', token=owner)['items']
    assert next(item for item in listed if item['id'] == vid)['verification_only'] is True
    assert req(vdetail + '/capture', token=owner, method='POST')[0] == 409
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500 - 175
    device = ok('/network/terminals/' + tid + '/credential', {}, owner)['device_key']
    assert ok('/device/payments/' + vid, token=device)['verification_only'] is True
    assert req('/device/payments/' + vid + '/capture', token=device, method='POST')[0] == 409
    active = ok('/device/payments', {'amount_minor': '200', 'description': 'Fresh hold', 'authorization_hold_seconds': 3600}, device, key())
    new_id = active['id']
    active_path = '/network/payments/' + new_id
    ok(active_path + '/authorize', {'card_id': card, 'amount_minor': '200'}, buyer)
    assert ok('/device/payments/' + new_id, token=device)['hold_expires_at'] > armed['hold_expires_at']
    # Advance only the disposable record's deadline, with both guards restored
    # inside the same writer transaction (production paths never modify it).
    with connect(write=True) as db:
        db.execute("UPDATE maintenance_schedules SET next_run_at=unixepoch()+3600")
        triggers = ('payment_update_guard', 'payment_state_monotonic')
        guards = [db.execute("SELECT sql FROM sqlite_schema WHERE name=?", (name,)).fetchone()[0] for name in triggers]
        for name in triggers:
            db.execute('DROP TRIGGER ' + name)
        db.execute('UPDATE payment_intents SET hold_expires_at=unixepoch()-1 WHERE id=?', (vid,))
        for sql in guards:
            db.execute(sql)
    assert ok(vpublic)['status'] == 'authorized'
    schedule_payments()
    wait_for(lambda: ok(vpublic)['status'] == 'expired')
    assert ok('/pay/checkout/' + new_id)['status'] == 'authorized'
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500 - 200
    assert ok(active_path + '/cancel', token=owner, method='POST')['status'] == 'cancelled'
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500
    with connect() as db:
        assert db.execute("SELECT count(*) FROM journal WHERE correlation=? AND event_type='payment_release'", (vid,)).fetchone()[0] == 1
    # New card authorization: immutable ceiling, single lower settlement, exact refund.
    with connect(write=True) as db:
        db.execute("INSERT INTO pay_webhook_targets(terminal_id,version) VALUES(?,?) ON CONFLICT(terminal_id) DO UPDATE SET version=excluded.version", (tid, 'local_fixture'))
    preauth_invoice = {'amount_minor':'1000','description':'Card preauthorization','card_authorization':True}
    created = ok('/device/payments', preauth_invoice, device, key())
    hold_id = created['id']
    hold = '/network/payments/' + hold_id
    dp = '/device/payments/' + hold_id
    pub = '/pay/checkout/' + hold_id
    assert created['card_authorization'] is True and created['captured_amount_minor'] is None
    assert req('/device/payments', {**preauth_invoice, 'authorization_hold_seconds':60}, device, key())[0] == 400
    assert ok(pub)['amount_minor'] == '1000' and ok(pub)['card_authorization'] is True
    assert ok(hold + '/authorize-card', {**body, 'amount_minor':'1000'}, buyer)['status'] == 'authorized'
    prepared = ok(pub)
    with connect() as db:
        assert prepared['hold_expires_at'] == db.execute('SELECT changed_at+900 FROM payment_intents WHERE id=?',(hold_id,)).fetchone()[0]
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500 - 1000
    assert req(dp + '/capture', {'amount_minor':'1001'}, device)[0] == 400
    assert req(hold + '/capture', {'amount_minor':'500'}, buyer)[0] == 404
    assert req(dp + '/capture', {'amount_minor':'0'}, device)[0] == 400
    with ThreadPoolExecutor(2) as workers:
        captures = list(workers.map(lambda _: ok(dp + '/capture', {'amount_minor':'425'}, device), range(2)))
    assert sorted(x['replayed'] for x in captures) == [False, True]
    assert all(x['captured_amount_minor'] == '425' for x in captures)
    assert req(dp + '/capture', {'amount_minor':'426'}, device)[0] == 409
    assert ok(dp + '/capture', token=device, method='POST')['captured_amount_minor'] == '425'
    assert req(hold + '/cancel', token=owner, method='POST')[0] == 409
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500 - 425
    for route, token in ((pub,None), (hold,buyer), (dp,device)):
        detail = ok(route, token=token)
        assert detail['captured_amount_minor'] == '425' and detail['amount_minor'] == '1000'
    md = ok('/network/merchant-payments?summary=true&search=' + hold_id, token=owner)
    detail = next(x for x in md['items'] if x['id'] == hold_id)
    assert detail['captured_amount_minor'] == '425' and detail['merchant_net_minor'] == '416' and detail['fee_minor'] == '9'
    assert int(md['summary']['captured_minor']) == 2925
    with connect() as db:
        entries = db.execute("SELECT event_type FROM journal WHERE correlation=?",(hold_id,)).fetchall()
        assert sorted(x[0] for x in entries) == ['payment_capture','payment_fee','payment_hold','payment_release']
        leg = db.execute("SELECT json_extract(s.pairs,'$[2].amount') FROM settlement_batches s JOIN payment_actions a ON a.id=s.id WHERE a.payment_id=? AND a.action='captured'",(hold_id,)).fetchone()
        assert leg == (575,)
    assert ok(hold + '/refund', token=owner, method='POST')['captured_amount_minor'] == '425'
    assert ok(hold + '/refund', token=owner, method='POST')['replayed'] is True
    assert int(ok('/me', token=buyer)['accounts'][0]['balance_minor']) == start - 2500
    with connect() as db:
        for action in ('captured','refunded'):
            payload = db.execute("SELECT e.payload FROM pay_webhook_events e JOIN payment_actions a ON a.id=e.id WHERE a.payment_id=? AND a.action=?",(hold_id,action)).fetchone()[0]
            assert json.loads(payload)['data'] == {'id':hold_id,'terminal_id':tid,'amount_minor':'425','currency':'SIM:VLR','status':action,'card_authorization':True,'authorized_ceiling_minor':'1000'}
    print('PASS: hosted checkout, public status, configured QR, ownership, simulated CVV/masking, no reserve on rejection, amount, lifecycle, atomic payment replay, temporary verification, expiry release and one-time partial capture/refund')


if __name__ == '__main__':
    main()
