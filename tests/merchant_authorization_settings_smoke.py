#!/usr/bin/env python3
"""Check shop authorization policy against an explicitly disposable server."""
from concurrent.futures import ThreadPoolExecutor
from uuid import uuid4

from smoke import make, ok, req, send_to_card
from sqlite_fixture import connect, target


def key():
    return str(uuid4())


def main():
    target()
    owner, _, owner_login = make()
    outsider, _, _ = make()
    for _ in range(2):
        donor, account, _ = make()
        send_to_card(donor, account['id'], owner, account['balance_minor'])
    quote = ok('/companies/quote', token=owner)
    company = ok('/companies', {'name': 'Shop ' + uuid4().hex,
                                 'tariff_version': quote['version']}, owner, key())['id']
    quote = ok('/network/quote', token=owner)
    shop = ok('/network/merchants', {'company_id': company, 'tariff_version': quote['version']},
              owner, key())['id']
    channel = ok('/network/terminals', {'merchant_id': shop, 'tariff_version': quote['version'],
                                      'name': 'Демо-магазин'}, owner, key())['id']
    route = '/network/merchants/' + shop + '/card-authorization'
    config = {'enabled': False, 'amount_minor': '3200', 'version': 0}
    assert req(route)[0] == 401
    assert req(route, token=outsider)[0] == 404
    assert req(route, config, outsider)[0] == 404
    assert req('/network/merchants/' + key() + '/card-authorization', token=owner)[0] == 404
    assert ok(route, token=owner) == {'enabled': True, 'amount_minor': None, 'version': 0}

    def projection():
        result = next(item for item in ok('/network/merchants', token=owner)['items'] if item['id'] == shop)
        terminal = next(item for item in result['terminals'] if item['id'] == channel)
        return result['card_authorization_enabled'], result['authorization_amount_minor'], terminal['authorization_amount_minor']

    assert projection() == (True, None, None)
    ok('/network/terminals/' + channel + '/authorization', {'amount_minor':'1700'}, owner)
    payload = {'terminal_id': channel, 'amount_minor': '2500', 'description': 'Симуляция'}
    request_key = key()
    auth = {**payload, 'card_authorization': True}
    original = ok('/network/payments', auth, owner, request_key)
    assert req(route, {**config, 'unexpected': True}, owner)[0] == 422
    assert req(route, {**config, 'amount_minor': 3200}, owner)[0] == 422
    assert req(route, {**config, 'amount_minor': '0'}, owner)[0] == 400
    assert req(route, {k:v for k,v in config.items() if k != 'amount_minor'}, owner)[0] == 422
    assert ok(route, config, owner) == {**config, 'version': 1}
    assert projection() == (False, '3200', '1700')
    assert req(route, config, owner) == (409, {'error':'state_changed'})
    assert req('/network/payments', auth, owner, key()) == (409, {'error':'merchant_card_authorization_disabled'})
    assert ok('/network/payments', payload, owner, key())['status'] == 'pending'
    assert ok('/network/payments', {**payload, 'verification_only': True, 'authorization_hold_seconds':60},
              owner, key())['status'] == 'pending'
    replay = ok('/network/payments', auth, owner, request_key)
    assert replay['id'] == original['id'] and replay['replayed'] is True
    assert ok('/network/payments/' + original['id'], token=owner)['status'] == 'pending'
    next_setting = {'enabled': True, 'amount_minor': None, 'version': 1}
    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(lambda _: req(route, next_setting, owner), range(2)))
    assert sorted(status for status,_ in results) == [200, 409]
    assert ok(route, token=owner) == {**next_setting, 'version':2}
    assert projection() == (True, None, '1700')
    assert ok('/network/payments', auth, owner, key())['status'] == 'pending'

    with connect() as db:
        events = db.execute(
            """SELECT e.version,u.username,e.enabled,e.amount_minor
               FROM merchant_authorization_events e JOIN users u ON u.id=e.actor
               WHERE e.merchant_id=? ORDER BY version""", (shop,)).fetchall()
        assert events == [(1, owner_login['username'], 0, 3200), (2, owner_login['username'], 1, None)]
    print('PASS: shop-owned authorization settings, scoped projection, conflict/audit, new-only gate, replay and ordinary payments')


if __name__ == '__main__':
    main()
