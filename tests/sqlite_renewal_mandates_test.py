"""Exercise the actual production migrations and charge guards on independent DB connections."""
import concurrent.futures
import sqlite3
import threading
import time
import unittest

import sqlite_tariff_subscriptions_test as base
from sqlite_core_test import connect, uid


class Renewals(unittest.TestCase):
    def setUp(self):
        self.x=base.TariffSubscriptions()
        self.x.setUp()
        self.addCleanup(self.x.doCleanups)
        self.db=self.x.db
        self.now=int(time.time())
        self.db.create_function('unixepoch',0,lambda:self.now)
        self.plan=self.x.plan()
        self.sub=self.x.offer(self.plan)
        self.x.decision(self.sub,'accept')

    def issue(self,count=2,**changes):
        due=self.x.due(self.sub)
        g=dict(id=uid(),subscription_id=self.sub,owner_id=self.x.f.u,plan_id=self.plan,version=1,
            amount_minor=1200,period_days=30,first_due=due,max_count=count,expires_at=due+(count-1)*30*86400+86400)
        g.update(changes)
        self.db.execute('INSERT INTO subscription_renewal_mandates('+','.join(g)+') VALUES('+','.join(':'+k for k in g)+')',g)
        return g['id']

    def manual(self):
        self.x.charge(self.sub,self.x.due(self.sub))

    def auto(self,g,due,db=None):
        db=db or self.db
        db.execute("""INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
          VALUES(?,?,?,?,?,1200,unixepoch(),unixepoch()+30*86400,'Оплата по согласию')""",
          (uid(),self.sub,self.x.f.u,'renewal:'+g+':'+str(due),due))

    def test_existing_unpaid_and_inexact_or_excessive_terms_never_grant(self):
        self.assertIsNone(self.db.execute('SELECT 1 FROM subscription_renewal_active').fetchone())
        with self.assertRaises(sqlite3.IntegrityError): self.issue()
        self.manual()
        for bad in [dict(owner_id=self.x.f.v),dict(version=2),dict(amount_minor=1),dict(period_days=31),
                    dict(max_count=13),dict(first_due=self.x.due(self.sub)+1),dict(expires_at=self.now+500*86400)]:
            with self.assertRaises(sqlite3.IntegrityError): self.issue(**bad)
        self.now=self.x.due(self.sub)+86401
        with self.assertRaises(sqlite3.IntegrityError): self.issue()
        self.assertIsNone(self.db.execute('SELECT 1 FROM subscription_renewal_active').fetchone())
        self.assertEqual(self.x.f.bal(base.FUND),1200)

    def test_due_race_manual_and_worker_spend_exactly_once_and_cap_is_real(self):
        self.manual(); g=self.issue(); due=self.x.due(self.sub)
        with self.assertRaises(sqlite3.IntegrityError): self.auto(g,due)
        self.now=due
        barrier=threading.Barrier(2)
        def charge(manual):
            db=connect(self.x.f.path)
            db.create_function('unixepoch',0,lambda:self.now)
            try:
                barrier.wait(timeout=5)
                if manual: self.x.charge(self.sub,due,db=db)
                else: self.auto(g,due,db=db)
                return True
            except sqlite3.IntegrityError: return False
            finally: db.close()
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            self.assertCountEqual(pool.map(charge,[False,True]),[True,False])
        self.assertEqual(self.x.f.bal(base.FUND),2400)
        self.assertEqual(self.db.execute('SELECT remaining FROM subscription_renewal_active').fetchone(),(1,))
        self.now=self.x.due(self.sub)
        self.auto(g,self.now)
        self.assertEqual(self.db.execute('SELECT status FROM subscription_renewal_ends').fetchone(),('completed',))
        self.now=self.x.due(self.sub)
        with self.assertRaises(sqlite3.IntegrityError): self.auto(g,self.now)
        self.assertEqual(self.x.f.bal(base.FUND),3600)

    def test_queue_and_consents_cannot_be_forged_and_cancel_stops_charge(self):
        self.manual(); g=self.issue()
        for stmt in ['UPDATE subscription_renewal_active SET remaining=12','DELETE FROM subscription_renewal_active',
                     'UPDATE subscription_renewal_mandates SET amount_minor=1','DELETE FROM subscription_renewal_mandates']:
            with self.assertRaises(sqlite3.IntegrityError):self.db.execute(stmt)
        self.x.decision(self.sub,'cancel')
        self.assertEqual(self.db.execute('SELECT status FROM subscription_renewal_ends').fetchone(),('cancelled',))
        self.now=self.x.due(self.sub)
        with self.assertRaises(sqlite3.IntegrityError):self.auto(g,self.now)

    def test_overdue_never_autobills(self):
        self.manual(); g=self.issue()
        due=self.x.due(self.sub); self.now=due+86400
        self.assertEqual(self.db.execute('SELECT status FROM subscription_renewal_latest').fetchone(),('expired',))
        with self.assertRaises(sqlite3.IntegrityError):self.auto(g,due)
        self.assertEqual(self.x.f.bal(base.FUND),1200)
