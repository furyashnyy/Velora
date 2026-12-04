"""Disposable SQLite: actual merchant consent, due posting and old fee snapshots."""
import sqlite3
import threading
import unittest

import sqlite_network_test as fixture
from sqlite_core_test import connect, uid


FUND='8c111b8d-4fdc-4c75-8cfe-0c28eadabce4'


class TariffSubscriptions(unittest.TestCase):
    def setUp(self):
        self.f=fixture.Network()
        self.f.setUp()
        self.addCleanup(self.f.tearDown)
        self.db=self.f.db

    def plan(self,version=1,price=1200,bps=350):
        p=uid()
        self.db.execute("""INSERT INTO tariff_subscription_plans
          (id,family,version,title,amount_minor,period_days,card_bps,actor_id)
          VALUES(?,'example',?,'Acquiring',?,30,?,?)""", (p,version,price,bps,self.f.w))
        return p

    def offer(self,plan):
        s=uid()
        self.db.execute("INSERT INTO tariff_subscriptions(id,merchant_id,plan_id,offered_by) VALUES(?,?,?,?)",
            (s,self.f.m,plan,self.f.w))
        return s

    def decision(self,s,op,actor=None,version=1,confirmed=None):
        self.db.execute("""INSERT INTO tariff_subscription_decisions
          (id,subscription_id,actor_id,idempotency_key,operation,plan_version,confirmed)
          VALUES(?,?,?,?,?,?,?)""",(uid(),s,actor or self.f.u,uid(),op,version,
          op=='accept' if confirmed is None else confirmed))

    def due(self,s,db=None):
        return (db or self.db).execute('SELECT due_at FROM tariff_subscriptions WHERE id=?',(s,)).fetchone()[0]

    def charge(self,s,due,db=None,forced_amount=None):
        db=db or self.db
        cid=uid()
        changed=db.execute("""INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,amount_minor,paid_from,paid_until,reason)
          SELECT ?,s.id,?,?,?,coalesce(?,p.amount_minor),unixepoch(),unixepoch()+p.period_days*86400,'Fixture billing'
          FROM tariff_subscriptions s JOIN tariff_subscription_plans p ON p.id=s.plan_id WHERE s.id=?""",
          (cid,self.f.w,uid(),due,forced_amount,s)).rowcount
        assert changed==1
        return cid

    def rate(self,p):
        return self.db.execute('SELECT card_bps FROM payment_tariff_rates WHERE id=?',(p,)).fetchone()[0]

    def test_offer_is_not_consent_and_explicit_current_version_is_required(self):
        p=self.plan()
        s=self.offer(p)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'installment unavailable'):
            self.charge(s,1)
        for actor,version,confirmed in [(self.f.w,1,1),(self.f.u,2,1),(self.f.u,1,0)]:
            with self.assertRaisesRegex(sqlite3.IntegrityError,'invalid subscription decision'):
                self.decision(s,'accept',actor=actor,version=version,confirmed=confirmed)
        self.assertEqual(self.f.bal(FUND),0)
        self.assertEqual(self.f.bal(self.f.ca),135000)

    def test_paid_membership_changes_only_future_authorizations_and_cancels_billing(self):
        p=self.plan()
        s=self.offer(p)
        self.decision(s,'accept')
        old=self.f.intent(10000)
        old_event=self.f.authorize(old,10000)
        self.assertEqual(self.rate(old),200)
        prior=self.due(s)
        receipt=self.charge(s,prior)
        self.assertEqual((self.f.bal(self.f.ca),self.f.bal(FUND)),(133800,1200))
        self.assertEqual(self.db.execute("SELECT event_type FROM settlement_batches WHERE id=?",(receipt,)).fetchone()[0],
                         'tariff_subscription_charge')
        self.assertGreater(self.due(s),prior)
        new=self.f.intent(10000)
        new_event=self.f.authorize(new,10000)
        self.assertEqual(self.rate(new),350)
        fees=[self.db.execute('SELECT fee_minor FROM payment_actions WHERE id=?',(x,)).fetchone()[0] for x in [old_event,new_event]]
        self.assertEqual(fees,[200,350])
        self.assertEqual(self.db.execute("SELECT fast_bps FROM payment_tariff_rates WHERE id=?",(new,)).fetchone()[0],0)
        self.decision(s,'cancel')
        self.assertEqual(self.rate(self.f.intent(10000)),200)
        merchant_balance=self.f.bal(self.f.ca)
        for pid in (old,new):
            self.f.act(pid,'captured',self.f.u)
            self.f.act(pid,'refunded',self.f.u)
        self.assertEqual(self.f.bal(self.f.ca),merchant_balance)
        self.assertEqual(self.f.bal(FUND),1200)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'installment unavailable'):
            self.charge(s,self.due(s))

    def test_immutable_versions_and_single_active_subscription(self):
        first=self.plan()
        s=self.offer(first)
        self.decision(s,'accept')
        second=self.plan(version=2,price=3000,bps=250)
        other=self.offer(second)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'invalid subscription decision'):
            self.decision(other,'accept',version=2)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'immutable subscription plan'):
            self.db.execute('UPDATE tariff_subscription_plans SET amount_minor=1 WHERE id=?',(first,))
        self.db.execute('UPDATE tariff_subscription_plans SET retired=1 WHERE id=?',(first,))
        self.charge(s,self.due(s))
        self.assertEqual(self.f.bal(FUND),1200)
        self.assertEqual(self.rate(self.f.intent(10000)),350)

    def test_payment_cannot_overdraw_and_due_does_not_advance(self):
        s=self.offer(self.plan(price=136000))
        self.decision(s,'accept')
        due=self.due(s)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'insufficient funds'):
            self.charge(s,due)
        self.assertEqual(self.due(s),due)
        self.assertEqual((self.f.bal(self.f.ca),self.f.bal(FUND)),(135000,0))
        self.assertFalse(self.db.execute('SELECT 1 FROM tariff_subscription_charges').fetchone())

    def test_same_installment_cannot_post_twice_and_wrong_amount_is_rejected(self):
        s=self.offer(self.plan())
        self.decision(s,'accept')
        due=self.due(s)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'installment unavailable'):
            self.charge(s,due,forced_amount=10)
        barrier=threading.Barrier(2)
        results=[]
        def attempt():
            db=connect(self.f.path)
            try:
                barrier.wait(timeout=5)
                self.charge(s,due,db=db)
                results.append('posted')
            except sqlite3.IntegrityError as e:
                results.append(str(e))
            finally:
                db.close()
        threads=[threading.Thread(target=attempt) for _ in range(2)]
        for t in threads:t.start()
        for t in threads:t.join(timeout=10)
        self.assertCountEqual(results,['posted','subscription installment unavailable'])
        self.assertEqual(self.f.bal(FUND),1200)

    def test_paused_merchant_cannot_be_charged(self):
        s=self.offer(self.plan())
        self.decision(s,'accept')
        self.db.execute('INSERT INTO control_merchant_restrictions(merchant_id) VALUES(?)',(self.f.m,))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'installment unavailable'):
            self.charge(s,self.due(s))
        self.assertEqual(self.f.bal(FUND),0)
