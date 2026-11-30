#!/usr/bin/env python3
"""Live integration tests; ONLY a disposable server/DB. Optional reduced tariff fixture."""
from smoke import req, ok, make
import concurrent.futures
import os
import uuid


def key():
    return str(uuid.uuid4())


def balance(token):
    return int(ok('/me', token=token)['accounts'][0]['balance_minor'])


def main():
    a, aa, _ = make()
    b, bb, _ = make()
    c, cc, _ = make()
    assert req('/cards')[0] == 401
    assert any(x['kind'] == 'card_issuance' and x['status'] == 'active' for x in ok('/licenses')['items'])
    start = balance(a)
    body = {'design': 'lilac'}
    k = key()
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        issued = list(pool.map(lambda _: ok('/cards', body, a, k), range(2)))
    assert issued[0]['id'] == issued[1]['id']
    assert sorted(x['replayed'] for x in issued) == [False, True]
    assert req('/cards', {'design': 'azure'}, a, k)[0] == 409
    assert req('/cards', {'design': 'unknown'}, a, key())[0] == 400
    card = ok('/cards', token=a)['items'][0]
    assert card['identifier'].startswith('SIMCARD-VELORA-') and balance(a) == start
    assert not ok('/cards', token=b)['items']
    path = '/cards/' + card['id'] + '/status'
    assert req(path, {'status': 'frozen', 'version': 1}, b)[0] == 404
    assert ok(path, {'status': 'frozen', 'version': 1}, a)['version'] == 2
    assert req(path, {'status': 'active', 'version': 1}, a)[0] == 409
    assert ok(path, {'status': 'active', 'version': 2}, a)['version'] == 3
    assert ok(path, {'status': 'closed', 'version': 3}, a)['version'] == 4
    assert req(path, {'status': 'active', 'version': 4}, a)[0] == 409
    for _ in range(5):
        ok('/cards', body, a, key())
    assert req('/cards', body, a, key())[0] == 409
    print('PASS: card ownership, concurrent issuance, replay, state versions, closed state and issuance limit')

    for t, acc in [(b, bb), (c, cc)]:
        ok('/transfers', {'from_id': acc['id'], 'to_id': aa['id'], 'amount_minor': str(balance(t))}, t, key())
    q = ok('/companies/quote', token=a)
    cid = ok('/companies', {'name': 'Smoke ' + uuid.uuid4().hex, 'tariff_version': q['version']}, a, key())['id']
    route = '/companies/' + cid + '/movements'
    before_a = balance(a)
    before_c = int(ok('/companies', token=a)['items'][0]['balance_minor'])
    contribution = {'direction': 'contribution', 'counterparty': aa['id'], 'amount_minor': '100'}
    k = key()
    assert req(route, contribution, b, key())[0] == 404
    assert req(route, token=b)[0] == 404
    assert req(route, {**contribution, 'counterparty': bb['id']}, a, key())[0] == 400
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        contributions = list(pool.map(lambda _: ok(route, contribution, a, k), range(2)))
    assert contributions[0]['id'] == contributions[1]['id']
    assert balance(a) == before_a - 100
    assert req(route, {**contribution, 'amount_minor': '101'}, a, k)[0] == 409
    payment = {'direction': 'payment', 'counterparty': bb['id'], 'amount_minor': '250'}
    assert req(route, {**payment, 'amount_minor': str(before_c + 101)}, a, key())[0] == 409
    ok(route, payment, a, key())
    assert balance(b) == 250
    assert int(ok('/companies', token=a)['items'][0]['balance_minor']) == before_c + 100 - 250
    assert len(ok(route, token=a)['items']) == 2
    print('PASS: company ownership, source control, idempotency, insufficient funds, contribution and payment')

    q = ok('/bank-applications/quote', token=a)
    form = {'name': 'Smoke Bank ' + uuid.uuid4().hex, 'tariff_version': q['version']}
    assert req('/bank-applications', {**form, 'tariff_version': q['version']+1}, a, key())[0] == 409
    before = balance(a)
    total = int(q['total_minor'])
    assert total == sum(int(q[x]) for x in ('fee_minor','capital_minor','collateral_minor'))
    if before < total:
        assert req('/bank-applications', form, a, key())[0] == 409
        assert balance(a) == before
        if os.getenv('REQUIRE_FUNDED_APPLICATION') == '1':
            raise AssertionError('Use disposable reduced tariff fixture first')
        print('PASS: bank stale tariff and insufficient funds; funded/cancel scenario SKIPPED (insufficient balance)')
        return
    k = key()
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        applications = list(pool.map(lambda _: ok('/bank-applications', form, a, k), range(2)))
    assert applications[0]['id'] == applications[1]['id']
    assert sorted(x['replayed'] for x in applications) == [False, True]
    aid = applications[0]['id']
    assert balance(a) == before - total
    assert req('/bank-applications', {**form, 'name': 'Different '+uuid.uuid4().hex}, a, k)[0] == 409
    path = '/bank-applications/' + aid + '/cancel'
    assert not ok('/bank-applications', token=b)['items']
    assert req(path, token=b, method='POST')[0] == 404
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        cancelled = list(pool.map(lambda _: ok(path, token=a, method='POST'), range(2)))
    assert sorted(x['replayed'] for x in cancelled) == [False, True]
    assert balance(a) == before - int(q['fee_minor'])
    assert ok('/bank-applications', token=a)['items'][0]['status'] == 'cancelled'
    assert ok('/bank-applications', form, a, k)['status'] == 'cancelled'
    print('PASS: bank application reserve, concurrent replay, cancellation, retained fee and ownership')


if __name__ == '__main__':
    main()
