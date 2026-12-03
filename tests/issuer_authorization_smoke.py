#!/usr/bin/env python3
"""Multi-issuer website checkout. Uses only synthetic wallets and a disposable SQLite DB."""
import os
from uuid import uuid4

from smoke import make, ok, receive_card, req, send_to_card
from regulation_smoke import accounts, balance, bank_reserve, submit
import sqlite_fixture as fixture


def key():
    return str(uuid4())


def main():
    assert os.environ.get("ALLOW_DISPOSABLE_ISSUER_AUTH_TEST") == "1"
    fixture.reduced_tariff()
    founder, _, _ = make()
    reviewer, _, reviewer_data = make()
    holder, home, _ = make()
    seller, _, _ = make()
    fixture.role("regulator_members", reviewer_data["username"])
    application, _ = submit(founder)
    bank = ok("/regulator/applications/"+application+"/decision",
              {"decision":"approve", "reason":"Disposable website payments"}, reviewer)["institution_id"]
    account = ok("/accounts", {"bank":bank}, holder)["id"]
    ok("/settlements", {"from_id":home["id"], "to_id":account, "amount_minor":"1000"}, holder, key())
    card = receive_card(holder,bank)
    for _ in range(2):
        donor, donor_account, _ = make()
        send_to_card(donor, donor_account["id"], seller, donor_account["balance_minor"])
    quote = ok("/companies/quote", token=seller)
    company = ok("/companies", {"name":"Fixture online shop", "tariff_version":quote["version"]}, seller, key())["id"]
    quote = ok("/network/quote", token=seller)
    merchant = ok("/network/merchants", {"company_id":company, "tariff_version":quote["version"]}, seller, key())["id"]
    terminal = ok("/network/terminals", {"merchant_id":merchant, "tariff_version":quote["version"],
                  "name":"Website checkout"}, seller, key())["id"]
    policy = "/managed-banks/"+bank+"/card-authorization"
    make_invoice = lambda amount="300", estimated=True: ok(
        "/network/payments", {"terminal_id":terminal, "description":"Online purchase", "amount_minor":amount,
                              "card_authorization":estimated}, seller, key())["id"]
    holder_params = {"card_id":card["id"], "amount_minor":"300"}
    start_reserves = (bank_reserve(bank), bank_reserve("velora"))
    assert balance(holder,bank)==1000 and int(accounts(holder)[bank]["reserved_minor"])==0
    assert req(policy,{"enabled":False,"hold_seconds":240,"version":0},seller)[0]==403
    assert ok(policy,{"enabled":True,"hold_seconds":240,"version":0},founder)["version"]==1

    p = make_invoice()
    path = "/network/payments/"+p
    assert ok(path+"/authorize",holder_params,holder)["status"]=="authorized"
    public = ok("/pay/checkout/"+p)
    assert public["status"]=="authorized"
    with fixture.connect() as db:
        event_at=db.execute("SELECT created_at FROM payment_actions WHERE payment_id=? AND action='authorized'",(p,)).fetchone()[0]
    assert public["hold_expires_at"]==event_at+240
    assert balance(holder,bank)==700 and int(accounts(holder)[bank]["reserved_minor"])==300
    assert (bank_reserve(bank), bank_reserve("velora"))==(start_reserves[0]-300,start_reserves[1]+300)
    assert ok(policy,{"enabled":False,"hold_seconds":120,"version":1},founder)["version"]==2
    assert ok("/pay/checkout/"+p)["hold_expires_at"]==event_at+240

    other = make_invoice()
    rejected = req("/network/payments/"+other+"/authorize",holder_params,holder)
    assert rejected[0]==409, rejected
    assert ok("/pay/checkout/"+other)["status"]=="pending"
    assert balance(holder,bank)==700

    assert ok(path+"/capture",{"amount_minor":"150"},seller)["captured_amount_minor"]=="150"
    assert balance(holder,bank)==850 and int(accounts(holder)[bank]["reserved_minor"])==0
    assert (bank_reserve(bank), bank_reserve("velora"))==(start_reserves[0]-150,start_reserves[1]+150)
    assert ok(path+"/refund",token=seller,method="POST")["status"]=="refunded"
    assert balance(holder,bank)==1000
    assert (bank_reserve(bank), bank_reserve("velora"))==start_reserves

    # Disabling the optional estimated mode does not turn off normal purchases.
    fixed = make_invoice(estimated=False)
    fixed_path="/network/payments/"+fixed
    assert ok(fixed_path+"/authorize",holder_params,holder)["status"]=="authorized"
    assert ok(fixed_path+"/cancel",token=seller,method="POST")["status"]=="cancelled"
    assert balance(holder,bank)==1000 and int(accounts(holder)[bank]["reserved_minor"])==0
    assert (bank_reserve(bank), bank_reserve("velora"))==start_reserves
    fixture.ledger()
    print("PASS: issuer-specific settings, authorization snapshot, cross-bank balances and reserves, partial capture, refund and cancellation")


if __name__=="__main__":
    main()
