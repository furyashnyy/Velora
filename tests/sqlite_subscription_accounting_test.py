"""Run the shipping SQLite triggers, including multi-connection refund races."""
import concurrent.futures
import json
import sqlite3
import threading
import time
import unittest

import sqlite_tariff_subscriptions_test as fixture
from sqlite_core_test import connect, uid


class InstallmentAccounting(unittest.TestCase):
    def setUp(self):
        self.x=fixture.TariffSubscriptions()
        self.x.setUp()
        self.addCleanup(self.x.doCleanups)
        self.db=self.x.db
        self.now=int(time.time())
        self.db.create_function('unixepoch',0,lambda:self.now)
        self.plan=self.x.plan(price=1201)
        self.sub=self.x.offer(self.plan)
        self.x.decision(self.sub,'accept')

    def configure(self,bps,v):
        self.db.execute("""INSERT INTO subscription_installment_policies(plan_id,version,operations_bps,actor_id,reason)
          VALUES(?,?,?,?,'QA allocation')""",(self.plan,v,bps,self.x.f.w))

    def charge(self):
        return self.x.charge(self.sub,self.x.due(self.sub))

    def refund(self,charge,amount,db=None):
        db=db or self.db
        refund=uid()
        result=db.execute("""INSERT INTO subscription_installment_refunds(id,charge_id,actor_id,request_id,amount_minor,cumulative_minor,reason)
          SELECT ?,x.id,?,?,?,refunded+?,'QA adjustment' FROM subscription_installment_overview x WHERE x.id=?""",
          (refund,self.x.f.w,uid(),amount,amount,charge))
        assert result.rowcount==1
        return refund

    def balances(self,charge):
        return [self.x.f.bal(prefix+charge) for prefix in ['subscription-platform:','subscription-operations:']]

    def test_partial_rounding_full_refund_uses_exact_own_lots(self):
        self.configure(3333,1)
        baseline=self.x.f.bal(self.x.f.ca)
        charge=self.charge()
        self.assertEqual(self.balances(charge),[801,400])
        self.assertEqual(self.x.f.bal(fixture.FUND),0)
        self.assertEqual(self.x.f.bal(self.x.f.ca),baseline-1201)
        self.configure(9999,2)
        for n in [1,599,601]:self.refund(charge,n)
        self.assertEqual(self.balances(charge),[0,0])
        self.assertEqual(self.x.f.bal(self.x.f.ca),baseline)
        self.assertEqual(self.db.execute("SELECT version,operations_bps,refunded,refundable FROM subscription_installment_overview").fetchone(),(1,3333,1201,0))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'installment_refund_exceeds_available'):self.refund(charge,1)
        self.assertFalse(self.db.execute('PRAGMA foreign_key_check').fetchall())

    def test_legacy_and_later_lots_are_disjoint_and_cancel_does_not_block_refund(self):
        legacy=self.charge()
        self.configure(5000,1)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'invalid_installment_allocation'):
            self.db.execute('INSERT INTO subscription_installment_allocations VALUES(?,?,1)',(legacy,self.plan))
        self.now=self.x.due(self.sub)
        current=self.charge()
        self.assertEqual(self.balances(current),[601,600])
        self.x.decision(self.sub,'cancel')
        self.refund(legacy,1201)
        self.assertEqual(self.x.f.bal(fixture.FUND),0)
        self.assertEqual(self.balances(current),[601,600])
        self.refund(current,1201)
        self.assertEqual(self.balances(current),[0,0])

    def test_automatic_renewal_uses_same_settlement_for_split_and_refund(self):
        self.charge()
        m=uid();due=self.x.due(self.sub)
        self.db.execute("""INSERT INTO subscription_renewal_mandates(id,subscription_id,owner_id,plan_id,version,
          amount_minor,period_days,first_due,max_count,expires_at) VALUES(?,?,?,?,1,1201,30,?,1,?)""",
          (m,self.sub,self.x.f.u,self.plan,due,due+86400))
        self.configure(10000,1)
        self.now=due;charge=uid()
        self.db.execute("""INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
          VALUES(?,?,?,?,?,1201,unixepoch(),unixepoch()+30*86400,'Signed automation')""",
          (charge,self.sub,self.x.f.u,'renewal:'+m+':'+str(due),due))
        self.assertEqual(self.x.f.bal('subscription-operations:'+charge),1201)
        self.refund(charge,500)
        self.assertEqual(self.x.f.bal('subscription-operations:'+charge),701)
        self.assertEqual(self.x.f.bal(fixture.FUND),1201)
        self.assertEqual(self.db.execute('SELECT status FROM subscription_renewal_ends').fetchone(),('completed',))
        self.assertEqual(self.x.due(self.sub),due+30*86400)

    def test_two_partial_refunds_racing_cannot_spend_above_installment(self):
        self.configure(2500,1)
        charge=self.charge()
        gate=threading.Barrier(2)
        def run(_):
            db=connect(self.x.f.path)
            db.create_function('unixepoch',0,lambda:self.now)
            try:
                gate.wait(timeout=5)
                self.refund(charge,801,db)
                return True
            except sqlite3.IntegrityError:
                return False
            finally:db.close()
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            self.assertCountEqual(pool.map(run,range(2)),[True,False])
        self.assertEqual(sum(self.balances(charge)),400)

    def test_no_unscoped_lot_debit_or_unlinked_settlement(self):
        self.configure(4000,1);charge=self.charge()
        fund='subscription-operations:'+charge
        for kind in ['company_payment','tariff_subscription_allocation','tariff_subscription_refund']:
            with self.assertRaises(sqlite3.IntegrityError):
                self.db.execute('INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,?,?,?)',
                  (uid(),kind,self.x.f.w,json.dumps([self.x.f.pair(fund,self.x.f.ca,1)])))
        for stmt in ['UPDATE subscription_installment_policies SET operations_bps=1','DELETE FROM subscription_installment_allocations']:
            with self.assertRaises(sqlite3.IntegrityError):self.db.execute(stmt)
        self.assertEqual(self.x.f.bal(fund),480)
