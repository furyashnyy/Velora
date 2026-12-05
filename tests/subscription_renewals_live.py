"""Run a real loopback binary, real owner HTTP, wall clock and independent SQLite settlement.

The disposable fixture alone backdates its first paid 7-day period. Production SQL and the
running timer use the unmodified system clock. No live mail, Telegram or payment endpoints.
"""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import tempfile
import time

from control_center_live import BANK, DEV, MERCHANT, PAY, TERMINAL, ROOT, TEST_BOT, api, bank_cookie, ok, run
from sqlite_core_test import register, transfer, uid
from sqlite_network_test import TREASURY

DAY=86400
FUND='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4'


def merchant(db,index,price,due,paid=True):
    # All company money is created through normal, guarded simulation formation and grant flows.
    tokens=[secrets.token_hex(32) for i in range(3)]
    hashes=[hashlib.sha256(t.encode()).digest() for t in tokens]
    people=[register(db,f'qa_ren_{index}_{i}',h) for i,h in enumerate(hashes)]
    owner,personal=people[0]
    for i,(_,a) in enumerate(people[1:],1):transfer(db,hashes[i],uid(),a,personal,100000)
    company,account,mid,plan,sub=[uid() for _ in range(5)]
    db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')",(account,))
    db.execute("INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,1,50000,200000)",
      (company,owner,'Test '+str(index),'test '+str(index),account,uid()))
    def pair(src,dst,n):return dict(id=uid(),book='velora',currency='SIM:VLR',debit=src,credit=dst,amount=n)
    db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_formation',?,?)",
        (company,owner,json.dumps([pair(personal,TREASURY,50000),pair(personal,account,200000)])))
    db.execute("INSERT INTO merchants(id,company_id,idem,fee,tariff_version) VALUES(?,?,?,10000,1)",(mid,company,uid()))
    # Historical setup uses exact immutable events, not UPDATE/disabled triggers.
    first=due-7*DAY
    db.create_function('unixepoch',0,lambda:first)
    db.execute("INSERT INTO tariff_subscription_plans(id,family,version,title,amount_minor,period_days,card_bps,actor_id) VALUES(?,?,1,'Тариф для магазина',?,7,350,?)",
      (plan,'qa-'+str(index),price,people[1][0]))
    db.execute("INSERT INTO tariff_subscriptions(id,merchant_id,plan_id,offered_by) VALUES(?,?,?,?)",(sub,mid,plan,people[1][0]))
    db.execute("INSERT INTO tariff_subscription_decisions(id,subscription_id,actor_id,idempotency_key,operation,plan_version,confirmed) VALUES(?,?,?,?,'accept',1,1)",
      (uid(),sub,owner,uid()))
    if paid:
        db.execute("""INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
          VALUES(?,?,?,?,?,?,unixepoch(),unixepoch()+7*86400,'Оплата тестового периода')""",(uid(),sub,people[1][0],uid(),first,price))
    db.create_function('unixepoch',0,lambda:int(time.time()))
    return dict(token=tokens[0],merchant=mid,owner=owner,account=account,sub=sub,plan=plan,
      terms=dict(operation='enable',subscription_id=sub,plan_id=plan,version=1,amount_minor=str(price),
        period_days=7,first_due=due,max_count=1,expires_at=due+DAY,confirmed=True))


def go(binary,env):
    with sqlite3.connect(env['SQLITE_PATH'],isolation_level=None) as db:
        db.execute('PRAGMA foreign_keys=ON');db.execute('PRAGMA recursive_triggers=ON')
        due=int(time.time())+20
        good,poor,stopped,unpaid=[merchant(db,index,price,due,paid) for index,(price,paid)
          in enumerate([(1200,True),(120000,True),(1200,True),(1200,False)])]
        expired=merchant(db,4,1200,due-2*DAY)
        # Existing payment expiry must finish even while another merchant's renewal fails.
        terminal,invoice=uid(),uid()
        db.execute("INSERT INTO payment_terminals(id,merchant_id,idem,name,fee,tariff_version) VALUES(?,?,?,'Fixture',5000,1)",(terminal,good['merchant'],uid()))
        db.execute("""INSERT INTO payment_intents(id,terminal_id,idem,amount,description,created_at,expires_at,changed_at)
          VALUES(?,?,?,100,'Fixture',?,?,?)""",(invoice,terminal,uid(),due-900,due,due-900))
        def expired_payment():return db.execute('SELECT status FROM payment_intents WHERE id=?',(invoice,)).fetchone()[0]=='expired'
        def charge_count(m):return db.execute('SELECT count(*) FROM tariff_subscription_charges WHERE subscription_id=?',(m['sub'],)).fetchone()[0]
        def call(port,m,payload,key=None,extra=None):
            return api(port,f"/api/v1/network/merchants/{m['merchant']}/subscription-renewals",payload,
              headers={**bank_cookie(m['token']),'Idempotency-Key':key or uid(),**(extra or {})},host=MERCHANT)
        def info(port,m):
            return ok(api(port,f"/api/v1/network/merchants/{m['merchant']}/subscriptions",
              headers=bank_cookie(m['token']),host=MERCHANT))['items'][0]

        # A legitimately granted mandate from a previous installation, offline beyond its grace.
        old=uid();first=expired['terms']['first_due']
        db.create_function('unixepoch',0,lambda:first-3600)
        db.execute("""INSERT INTO subscription_renewal_mandates(id,subscription_id,owner_id,plan_id,version,amount_minor,period_days,first_due,max_count,expires_at)
          VALUES(?,?,?,?,1,1200,7,?,1,?)""",(old,expired['sub'],expired['owner'],expired['plan'],first,first+DAY))
        db.create_function('unixepoch',0,lambda:int(time.time()))
        with run(binary,{**env,'VELORA_SUBSCRIPTION_RENEWALS':'0'}) as port:
            assert info(port,expired)['renewal']['status']=='expired'
            assert ok(call(port,expired,expired['terms'],old))['status']=='expired'
            assert call(port,good,good['terms'])[0]==503
        with run(binary,env) as port:
            assert info(port,good)['renewal'] is None
            assert call(port,good,{**good['terms'],'confirmed':False})[0]==400
            assert call(port,good,good['terms'],extra={'Origin':'https://else.invalid'})[0]==403
            assert call(port,good,good['terms'],extra=bank_cookie(poor['token']))[0]==404
            assert call(port,unpaid,unpaid['terms'])[0]==409
            assert call(port,good,{**good['terms'],'amount_minor':'10'})[0]==409
            keys=[uid() for m in (good,poor,stopped)]
            for m,k in zip([good,poor,stopped],keys):
                assert ok(call(port,m,m['terms'],k))=={'id':k,'status':'active'}
                assert charge_count(m)==1
            assert ok(call(port,stopped,dict(operation='revoke',subscription_id=stopped['sub'],mandate_id=keys[2])))['status']=='revoked'
            assert ok(call(port,stopped,stopped['terms'],keys[2]))['status']=='revoked'
            deadline=time.monotonic()+45
            while time.monotonic()<deadline:
                final=[info(port,m)['renewal']['status'] for m in (good,poor)]
                if final==['completed','insufficient_funds'] and expired_payment():break
                time.sleep(2)
            assert final==['completed','insufficient_funds'],final
            assert expired_payment(), 'unrelated checkout expiry did not run'
            assert [charge_count(m) for m in (good,poor,stopped,unpaid,expired)]==[2,1,1,0,1]
            assert db.execute("SELECT actor_id,idempotency_key FROM tariff_subscription_charges WHERE idempotency_key LIKE 'renewal:%'").fetchall()==[(good['owner'],'renewal:'+keys[0]+':'+str(due))]
            assert db.execute("SELECT count(*) FROM settlement_batches WHERE event_type='tariff_subscription_charge'").fetchone()==(5,)
            assert db.execute("SELECT balance FROM account_balances WHERE id=?",(FUND,)).fetchone()==(124800,)
            assert not db.execute('PRAGMA foreign_key_check').fetchall()


@contextmanager
def environment(binary):
    with tempfile.TemporaryDirectory(prefix='velora-renewal-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        env=dict(PATH=os.environ['PATH'],APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',
          SQLITE_PATH=str(Path(tmp)/'test.sqlite3'),ALLOWED_HOSTS=','.join(['example.test',BANK,PAY,TERMINAL,MERCHANT,DEV]),
          BANK_HOST=BANK,LANDING_HOST='example.test',PAY_HOST=PAY,MERCHANT_HOST=MERCHANT,
          TERMINAL_HOST=TERMINAL,DEVELOPERS_HOST=DEV,VELORA_LOG_HTTP='false',
          VELORA_MFA_KEY=secrets.token_hex(32),TELEGRAM_BOT_TOKEN=TEST_BOT,TELEGRAM_MINI_ORIGIN='https://'+BANK,
          VELORA_TELEGRAM_POLLING='0')
        subprocess.run([binary,'--init'],env=env,check=True,timeout=30)
        yield env


def main():
    binary=Path(os.environ.get('VELORA_HOST_TEST_BINARY',ROOT/'target/debug/velora-server'))
    with environment(binary) as env:go(binary,env)
    print('PASS: real clock isolated renewal, owner consent/revoke, stale replay, service kill switch and exact virtual balances')


if __name__=='__main__':main()
