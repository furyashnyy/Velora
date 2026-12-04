#!/usr/bin/env python3
"""Exercise private-payer intent issuance through the real HTTP app and a disposable SQLite DB."""
import json
from urllib import request,error
from uuid import uuid4

import sqlite_fixture as fixture
import smoke
from smoke import make, ok, receive_card, req, send_to_card


def open_link(link, key=None, token=None, origin=None, body=None):
    headers={"Origin":origin or smoke.BASE}
    if token: headers["Authorization"]="Bearer "+token
    if key: headers["Idempotency-Key"]=str(key)
    if body is not None: headers["Content-Type"]="application/json"
    url=smoke.BASE+f"/api/v1/network/fast-pay-links/{link}/intent"
    r=request.Request(url,method="POST",headers=headers,data=None if body is None else json.dumps(body).encode())
    try:
        with request.urlopen(r,timeout=10) as res:return res.status,json.load(res)
    except error.HTTPError as e:return e.code,json.load(e)


def page(path):
    try:
        with request.urlopen(smoke.BASE+path,timeout=10) as res:return res.status,res.read().decode()
    except error.HTTPError as e:return e.code,e.read().decode()


def main():
    owner, _, _=make()
    payer,purse,_=make()
    other,_,_=make()
    for _ in range(2):
        donor,pocket,_=make()
        send_to_card(donor,pocket["id"],owner,pocket["balance_minor"])
    company=id_create("/companies",{"name":"Controlled Shop","tariff_version":ok("/companies/quote",token=owner)["version"]},owner)
    version=ok("/network/quote",token=owner)["version"]
    merchant=id_create("/network/merchants",{"company_id":company,"tariff_version":version},owner)
    terminal=id_create("/network/terminals",{"merchant_id":merchant,"tariff_version":version,"name":"POS"},owner)
    link,revoked,expired=[str(uuid4()) for _ in range(3)]
    with fixture.connect(True) as db:
        actor=db.execute("SELECT founder FROM companies WHERE id=?",(company,)).fetchone()[0]
        for i,ident in enumerate((link,revoked,expired)):
            past=120 if i==2 else 0
            db.execute("INSERT INTO control_fast_pay_links_store"
                       "(id,terminal_id,actor,create_idem,amount,description,created_at,expires_at)"
                       " VALUES(?,?,?,?,990,?,unixepoch()-?,unixepoch()-?+60)",
                       (ident,terminal,actor,str(uuid4()),'<img src=oops> Book & pens',past,past))
    status,html=page("/pay/fast/"+link)
    assert status==200 and "Controlled Shop" in html and "9,90 VLR" in html and '<img src=oops>' not in html and '&lt;img' in html
    assert "/bank?fast-pay-link="+link in html
    status,qr=page(f"/api/v1/pay/fast/{link}/qr.svg")
    assert status==200 and qr.startswith("<svg ") and "<path " in qr and '<script' not in qr
    assert page("/pay/fast/"+expired)[0]==404
    assert page(f"/api/v1/pay/fast/{expired}/qr.svg")[0]==404
    assert open_link(link,uuid4())[0]==401
    assert open_link(link,uuid4(),payer,origin="https://other.invalid")[0]==403
    assert open_link(link,uuid4(),payer,body={"amount_minor":"1","currency":"SIM:NVA"})[0]==400
    assert open_link(link,uuid4(),owner)[0]==403
    assert open_link(expired,uuid4(),payer)[0]==404
    with fixture.connect() as db:
        assert db.execute("SELECT count(*) FROM control_fast_pay_link_intents").fetchone()[0]==0
    key=uuid4()
    status,raw=open_link(link,key,payer)
    assert status==200 and raw["replayed"] is False
    intent=raw["id"]
    assert open_link(link,key,payer)==(200,{"id":intent,"replayed":True})
    assert open_link(link,uuid4(),payer)==(200,{"id":intent,"replayed":True})
    status,other_raw=open_link(link,key,other)
    assert status==200 and other_raw["id"]!=intent
    route="/network/payments/"+intent
    review=ok(route,token=payer)
    assert review["amount_minor"]=="990" and review["status"]=="pending"
    assert fixture.balance(purse["id"])==int(purse["balance_minor"])
    card=receive_card(payer)
    foreign=receive_card(other)
    assert req(route+"/authorize",{"card_id":foreign["id"],"amount_minor":"990"},other)[0]==404
    assert req(route+"/authorize",{"card_id":card["id"],"amount_minor":"980"},payer)[0]==400
    assert fixture.balance(purse["id"])==int(purse["balance_minor"])
    status,old=open_link(revoked,uuid4(),payer)
    assert status==200
    with fixture.connect(True) as db:
        db.execute("INSERT INTO control_fast_pay_link_revocations(link_id,actor) VALUES(?,?)",(revoked,actor))
    assert page("/pay/fast/"+revoked)[0]==404
    assert open_link(revoked,uuid4(),payer)[0]==404
    assert req("/network/payments/"+old["id"]+"/authorize",{"card_id":card["id"],"amount_minor":"990"},payer)[0]==404
    assert fixture.balance(purse["id"])==int(purse["balance_minor"])
    assert ok(route+"/authorize",{"card_id":card["id"],"amount_minor":"990"},payer)["status"]=="authorized"
    assert fixture.balance(purse["id"])==int(purse["balance_minor"])-990
    assert ok(route+"/cancel",token=payer,method="POST")["status"]=="cancelled"
    assert fixture.balance(purse["id"])==int(purse["balance_minor"])
    print("PASS: fixed-price static QR preview, no GET impact, origin/auth, immutable amount and currency, private intent idempotency, revocation and expiry")


def id_create(path,body,token):
    return ok(path,body,token,str(uuid4()))["id"]


if __name__=="__main__":
    main()
