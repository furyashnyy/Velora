#!/usr/bin/env python3
"""Live retirement and old entitlements on a disposable SQLite instance."""
import os
import uuid
from smoke import make, ok, req
import sqlite_fixture as fixture

def key():
    return str(uuid.uuid4())

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_DEMO_SHOP_TEST') == '1'
    owner, account, _ = make()
    other, _, _ = make()
    regs = [make() for _ in range(2)]
    fixture.role('regulator_members', *(r[2]['username'] for r in regs))
    start = fixture.balance(account['id'])
    assert req('/shop/products')[0] == 404
    assert req('/shop/purchases', {'product':'coffee','quantity':1,'version':1}, owner, key())[0] == 405
    assert fixture.balance(account['id']) == start

    receipt, version, price = fixture.legacy_shop_receipt(account['id'], 'coffee')
    policy, term, premium, coverage = fixture.legacy_purchase_policy(receipt)
    assert [x['id'] for x in ok('/shop/purchases',token=owner)['items']] == [receipt]
    assert not ok('/shop/purchases',token=other)['items']
    assert not ok('/extensions',token=owner)['eligible']
    assert req('/extensions/protect', {'reference':receipt,'version':term}, owner, key())[0] == 410
    assert req(f'/loyalty/{receipt}/claim',token=other,method='POST')[0] == 404
    reward = int(ok(f'/loyalty/{receipt}/claim',token=owner,method='POST')['amount_minor'])
    assert reward == price * 200 // 10000

    recall = {'product':'coffee','version':version,'text':'Legacy coverage test'}
    assert req('/extensions/recall',recall,owner,key())[0] == 403
    reference = ok('/extensions/recall',recall,regs[0][0],key())['id']
    assert ok('/extensions/approve_recall',{'reference':reference},regs[1][0],key())['status'] == 'approved'
    assert req('/extensions/claim',{'reference':policy},other,key())[0] == 404
    request_id = key()
    claim = ok('/extensions/claim',{'reference':policy},owner,request_id)
    assert int(claim['amount_minor']) == coverage
    assert ok('/extensions/claim',{'reference':policy},owner,request_id)['replayed']
    assert fixture.balance(account['id']) == start-price-premium+reward+coverage
    fixture.ledger()
    print('PASS: retired purchases and new protection, scoped receipts, accrued cashback, legacy claim, replay and ledger')

if __name__ == '__main__':
    main()
