#!/usr/bin/env python3
"""Owner-scoped transaction details against a disposable Velora server."""
import os
import socket
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.request import urlopen
from uuid import uuid4

import smoke
from smoke import make, ok, receive_card, req, transfer_body

ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get('VELORA_BIN', ROOT/'target/debug/velora-server')).resolve()


def receipt_path(row):
    return f'/receipts/{row["id"]}/{row["account_id"]}'


def history_match(token, amount, event, receipt_kind):
    values = [x for x in ok('/history', token=token)['items']
              if (x['amount_minor'],x['type'],x.get('receipt_kind'))==(amount,event,receipt_kind)]
    assert len(values)==1, values
    row=values[0]
    assert {'details','counterparty_username','merchant_name','card_last_four','comment'}.isdisjoint(row)
    return row


def verify():
    sender, s_wallet, sender_info = make()
    receiver, _, receiver_info = make()
    other, other_wallet, _ = make()
    card = receive_card(receiver)
    body=transfer_body(sender,s_wallet['id'],receiver,1300)
    ok('/transfers',body,sender,str(uuid4()))
    outgoing=history_match(sender,'-1300','transfer','card_transfer')
    incoming=history_match(receiver,'1300','transfer','card_transfer')
    for token,row,username,foreign in [(sender,outgoing,receiver_info['username'],receiver),
                                       (receiver,incoming,sender_info['username'],sender)]:
        path=receipt_path(row)
        assert req(path)[0]==401
        assert req(path,token=foreign)[0]==404
        assert req(path,token=other)[0]==404
        assert req(f'/receipts/{row["id"]}/{other_wallet["id"]}',token=other)[0]==404
        receipt=ok(path,token=token)
        assert receipt['details']=={'kind':'card_transfer','counterparty_username':username,'card_last_four':card['number'][-4:]}
        assert receipt['amount_minor']==row['amount_minor'] and receipt['created_at']==row['created_at']
        assert card['number'] not in str(receipt)
    # Same account owner sees their grant receipt but no transaction metadata.
    grant=next(x for x in ok('/history',token=sender)['items'] if x['type']=='grant')
    assert grant.get('receipt_kind') is None
    assert ok(receipt_path(grant),token=sender)['details']=={'kind':'other'}
    # Burn details only identify the movement; no invented recipient/card/comment.
    quote=ok('/transfers/quote',{'from_id':s_wallet['id'],'card_number':'00000000000000001','amount_minor':'400'},sender)
    ok('/transfers',{'quote_id':quote['quote_id'],'confirm_burn':True},sender,str(uuid4()))
    burn=history_match(sender,'-400','currency_burn','currency_burn')
    assert ok(receipt_path(burn),token=sender)['details']=={'kind':'currency_burn'}
    assert req(receipt_path(burn),token=receiver)[0]==404

    # The payer sees only the merchant-facing checkout label, comment and mask.
    merchant, _, _ = make()
    for _ in range(2):
        donor, wallet, _=make()
        body=transfer_body(donor,wallet['id'],merchant,int(wallet['balance_minor']))
        ok('/transfers',body,donor,str(uuid4()))
    cq=ok('/companies/quote',token=merchant)
    cid=ok('/companies',{'name':'Books Online','tariff_version':cq['version']},merchant,str(uuid4()))['id']
    mq=ok('/network/quote',token=merchant)
    mid=ok('/network/merchants',{'company_id':cid,'tariff_version':mq['version']},merchant,str(uuid4()))['id']
    tid=ok('/network/terminals',{'merchant_id':mid,'tariff_version':mq['version'],'name':'Website'},merchant,str(uuid4()))['id']
    pid=ok('/network/payments',{'terminal_id':tid,'amount_minor':'750','description':'Book order'},merchant,str(uuid4()))['id']
    payment='/network/payments/'+pid
    ok(payment+'/authorize',{'card_id':card['id'],'amount_minor':'750'},receiver)
    hold=history_match(receiver,'-750','payment_hold','velora_pay')
    for actor in (other,merchant):
        assert req(receipt_path(hold),token=actor)[0]==404
    pay=ok(receipt_path(hold),token=receiver)
    assert pay['details']=={'kind':'velora_pay','merchant_name':'Books Online','comment':'Book order','card_last_four':card['number'][-4:]}
    ok(payment+'/capture',token=merchant,method='POST')
    ok(payment+'/refund',token=merchant,method='POST')
    refund=history_match(receiver,'750','payment_refund','velora_pay')
    assert ok(receipt_path(refund),token=receiver)['details']==pay['details']


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='velora-receipt-live-') as d:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            addr=f'127.0.0.1:{sock.getsockname()[1]}'
        smoke.BASE=f'http://{addr}'
        env={**os.environ,'APP_BIND':addr,'SQLITE_PATH':str(Path(d)/'test.sqlite3'),'APP_ENV':'development',
             'ALLOWED_HOSTS':addr,'VELORA_CURRENCY_BURN':'1','VELORA_LOG_HTTP':'false'}
        subprocess.run([str(BIN),'--init'],env=env,check=True,stdout=subprocess.DEVNULL)
        with subprocess.Popen([str(BIN)],env=env,stdout=subprocess.PIPE,stderr=subprocess.STDOUT) as proc:
            try:
                for _ in range(200):
                    try:
                        if urlopen(smoke.BASE+'/healthz',timeout=1).status==200:
                            break
                    except OSError:
                        if proc.poll() is not None:
                            raise RuntimeError(proc.stdout.read().decode())
                        time.sleep(.05)
                else:
                    raise AssertionError('Development server did not start')
                verify()
            finally:
                proc.terminate()
                proc.communicate(timeout=10)
    print('PASS: owner-only receipt, safe card transfer masks and usernames, normal Pay hold/refund and burn projection.')
