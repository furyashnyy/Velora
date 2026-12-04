"""Signed Telegram Control and merchant cookie HTTP; real SQLite, no external traffic."""
from pathlib import Path
import os
import secrets
import sqlite3
import time

from control_center_live import TEST_TELEGRAM
from control_center_live import (MERCHANT,PREFIX,ROOT,admin_step_up,api,attach_test_telegram,
                                 bank_cookie,ok,prepare_merchant,run,signed_telegram)
from mfa_smoke import totp
from sqlite_core_test import uid
from subscription_renewals_live import DAY,environment,merchant


def main():
    binary=Path(os.environ.get('VELORA_HOST_TEST_BINARY',ROOT/'target/debug/velora-server'))
    profile={'username':'qa_installment_admin','password':secrets.token_hex(18)}
    with environment(binary) as env:
        path=env['SQLITE_PATH']
        with run(binary,env) as port:
            token=ok(api(port,'/api/v1/auth/register',profile))['token']
            auth={'Authorization':'Bearer '+token}
            secret=ok(api(port,'/api/v1/security/mfa/begin',{'password':profile['password']},headers=auth))['secret']
            used=int(time.time())//30
            ok(api(port,'/api/v1/security/mfa/confirm',{'code':totp(secret,used)},headers=auth))
        aid=attach_test_telegram(path,profile['username'])
        with run(binary,{**env,'TELEGRAM_OWNER_ID': str(TEST_TELEGRAM)}) as port:
            mid,a=prepare_merchant(port,path,89)
            with sqlite3.connect(path,isolation_level=None) as db:
                db.execute('PRAGMA foreign_keys=ON');db.execute('PRAGMA recursive_triggers=ON')
                first=int(time.time())-26*7*DAY
                old=merchant(db,97,5,first)
                for i in range(26):
                    due=first+i*7*DAY
                    db.create_function('unixepoch',0,lambda:due)
                    db.execute("""INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
                        VALUES(?,?,?,?,?,5,unixepoch(),unixepoch()+7*86400,'Оплата тестового периода')""",(uid(),old['sub'],old['owner'],uid(),due))
                db.create_function('unixepoch',0,lambda:int(time.time()))
                company_balance=lambda:db.execute("""SELECT b.balance FROM merchants m JOIN companies c ON c.id=m.company_id
                  JOIN account_balances b ON b.id=c.account_id WHERE m.id=?""",(mid,)).fetchone()[0]
                opening=company_balance()
                status,_,cookie=admin_step_up(port,{'password':profile['password'],'code':totp(secret,used+1),'init_data':signed_telegram()})
                assert status==200,status
                admin=cookie.split(';',1)[0].split('=',1)[1]
                csrf=ok(api(port,PREFIX+'/bootstrap',cookie=admin))['csrf']
                def call(record,action,payload,key=None,session=admin):
                    return api(port,f'{PREFIX}/resources/tariff-subscriptions/{record}/actions/{action}',
                               {**payload,'reason':'Проверка расчёта'},session,
                               {'X-CSRF-Token':csrf,'Idempotency-Key':key or uid()})
                pid=ok(call('new','publish',{'family':'qa-returns','title':'Возвраты QA','amount_minor':'1501','period_days':30,'card_bps':350}))['id']
                split={'expected_version':0,'operations_bps':3333};key=uid()
                assert ok(call(pid,'set-installment-split',split,key))['version']==1
                assert ok(call(pid,'set-installment-split',split,key))['version']==1
                assert call(pid,'set-installment-split',split)[0]==409
                assert call(pid,'set-installment-split',{**split,'operations_bps':11000,'expected_version':1})[0]==400
                sub=ok(call('new','offer',{'plan_id':pid,'merchant_id':mid}))['id']
                path_merchant=f'/api/v1/network/merchants/{mid}/subscriptions'
                mh=bank_cookie(a['Authorization'].split(' ',1)[1])
                def merchant_get(q=''):return api(port,path_merchant+q,headers=mh,host=MERCHANT)
                def detail():return ok(api(port,f'{PREFIX}/resources/tariff-subscriptions/{sub}',cookie=admin))
                ok(api(port,path_merchant,{'subscription_id':sub,'operation':'accept','version':1,'confirmed':True},
                       headers={**mh,'Idempotency-Key':uid()},host=MERCHANT))
                original=detail()['record']['due_at']
                ok(call(sub,'charge',{'due_at':original}))
                charge=detail()['record']['charges'][0];cid=charge['id']
                assert charge['allocation']['platform_minor']=='1001' and charge['allocation']['operations_minor']=='500'
                assert company_balance()==opening-1501
                assert api(port,f'{PREFIX}/resources/tariff-subscriptions/{sub}',headers=mh)[0]==403
                assert call(sub,'refund-installment',dict(charge_id=cid,amount_minor='1'),session=None)[0]==403
                assert call(sub,'refund-installment',dict(charge_id=uid(),amount_minor='1'))[0]==404
                assert call(sub,'refund-installment',dict(charge_id=cid,amount_minor='1502'))[0]==409
                assert call(sub,'refund-installment',dict(charge_id=cid,amount_minor=50))[0]==400
                assert ok(call(pid,'set-installment-split',{'expected_version':1,'operations_bps':0}))['version']==2
                attempt=dict(charge_id=cid,amount_minor='401');key=uid()
                first_refund=ok(call(sub,'refund-installment',attempt,key))
                assert ok(call(sub,'refund-installment',attempt,key))==first_refund
                assert call(sub,'refund-installment',{**attempt,'amount_minor':'400'},key)[0]==409
                partial=detail()['record']['charges'][0]
                assert partial['refundable_minor']=='1100' and partial['refund_count']==1
                assert partial['allocation']['version']==1 and partial['allocation']['operations_remaining_minor']=='367'
                assert company_balance()==opening-1100
                assert ok(call(sub,'refund-installment',{**attempt,'amount_minor':'1100'}))['status']=='refunded'
                assert company_balance()==opening
                final=detail()['record']['charges'][0]
                assert final['paid_until']==charge['paid_until'] and final['refunded_minor']=='1501'
                assert db.execute("""SELECT action,count(*) FROM control_audit WHERE action IN ('tariff-subscriptions.refund-installment',
                    'tariff-subscriptions.set-installment-split') GROUP BY action ORDER BY action""").fetchall()==[
                        ('tariff-subscriptions.refund-installment',2),('tariff-subscriptions.set-installment-split',2)]
                visible=ok(merchant_get())['items'][0]['charges'][0]
                assert 'allocation' not in visible and 'mandate_id' not in visible and 'reason' not in visible['refunds'][0]
                assert visible['refunded_minor']=='1501'
                assert merchant_get('?charge_subscription='+old['sub'])[0]==404
                assert merchant_get('?charge_subscription='+sub+'&charge_before='+uid())[0]==404
                hist=f"/api/v1/network/merchants/{old['merchant']}/subscriptions?charge_subscription={old['sub']}"
                old_cookie=bank_cookie(old['token'])
                page1=ok(api(port,hist,headers=old_cookie,host=MERCHANT))
                assert len(page1['charges'])==25 and page1['charge_count']==27 and page1['next_before']
                page2=ok(api(port,hist+'&charge_before='+page1['next_before'],headers=old_cookie,host=MERCHANT))
                assert len(page2['charges'])==2 and page2['next_before'] is None
                assert not {x['id'] for x in page1['charges']} & {x['id'] for x in page2['charges']}
                assert api(port,hist+'&charge_before='+cid,headers=old_cookie,host=MERCHANT)[0]==404
                reports=ok(api(port,PREFIX+'/resources/reports',cookie=admin))['rows']
                report=next(row for row in reports if row['subscription_refunds_minor']=='1501')
                assert report['subscription_allocated_minor']=='500' and report['subscription_allocations_recouped_minor']=='500'
                assert int(report['subscription_income_minor'])==int(report['subscription_gross_minor'])-1501
                assert db.execute('PRAGMA foreign_key_check').fetchall()==[]
    print('PASS: signed Control split/partial/full/audit/replay; Merchant isolation and cursor; exact report accounting')


if __name__=='__main__':main()
