"""Defensive verification of administration policy against real disposable SQLite data."""
import json
import sqlite3
import threading
import unittest

import sqlite_network_test as fixture
from sqlite_core_test import connect, transfer, uid


class ControlRisk(unittest.TestCase):
    def setUp(self):
        self.f = fixture.Network()
        self.f.setUp()
        self.addCleanup(self.f.tearDown)
        self.db = self.f.db

    def limit(self, scope, subject, operation, limit, enabled=1):
        key = uid()
        self.db.execute(
            "INSERT INTO control_financial_limits VALUES(?,?,?,?,'SIM:VLR',?,?)",
            (key,scope,subject,operation,limit,enabled),
        )
        return key

    def test_strictest_applicable_limit_and_no_balance_effect(self):
        f = self.f
        self.limit('user', f.w, 'authorization', 1)
        self.limit('global', '*', 'authorization', 1000)
        self.limit('merchant', f.m, 'authorization', 999, 0)
        key = self.limit('terminal', f.t, 'authorization', 800)
        p = f.intent(1000)
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'product_limit'):
            f.authorize(p, 1000)
        self.assertEqual((f.status(p),f.bal(f.b)), ('pending',50000))
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM payment_actions WHERE payment_id=? AND action='authorized'",(p,)).fetchone()[0],0)
        self.db.execute('UPDATE control_financial_limits SET enabled=0 WHERE id=?',(key,))
        hold = f.authorize(p, 1000)
        self.assertEqual((f.status(p),f.bal(hold),f.bal(f.b)), ('authorized',1000,49000))

    def test_network_method_limit_does_not_affect_card(self):
        f=self.f
        self.limit('network','fast_pay','authorization',100)
        p=f.intent(101)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'product_limit'):
            f.act(p,'authorized',f.v,f.card,101,method='fast_pay')
        self.assertEqual(f.status(p),'pending')
        f.authorize(p,101)
        self.assertEqual(f.status(p),'authorized')

    def test_transfer_policy_blocks_batch_and_legacy_pair_before_money_moves(self):
        f = self.f
        self.limit('bank','velora','transfer',100)
        before=(f.bal(f.b),f.bal(f.a))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'product_limit'):
            transfer(self.db,b'b'*32,uid(),f.b,f.a,101)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'product_limit'):
            self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'transfer',?,?)",
                 (uid(),f.v,json.dumps([f.pair(f.b,f.a,101)])))
        self.assertEqual((f.bal(f.b),f.bal(f.a)),before)
        self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'transfer',?,?)",
             (uid(),f.v,json.dumps([f.pair(f.b,f.a,100)])))
        self.assertEqual((f.bal(f.b),f.bal(f.a)),(before[0]-100,before[1]+100))

    def test_alert_is_committed_only_with_authorization_and_resolution_is_immutable(self):
        f=self.f
        self.db.execute("UPDATE control_fraud_rules SET enabled=1,threshold=1000 WHERE id='large-authorization'")
        p=f.intent(60000)
        with self.assertRaises(sqlite3.IntegrityError):
            f.authorize(p,60000)
        self.assertFalse(self.db.execute('SELECT 1 FROM control_fraud_alerts').fetchone())
        q=f.intent(1000)
        hold=f.authorize(q,1000)
        self.assertEqual(self.db.execute(
            "SELECT kind,status,payment_id,score,amount_minor FROM control_risk_fraud_resource WHERE id=?",(hold,)
        ).fetchone(),('alert','open',q,50,'1000'))
        self.db.execute("INSERT INTO control_fraud_resolutions(alert_id,outcome) VALUES(?,'confirmed')",(hold,))
        self.assertEqual(self.db.execute('SELECT status FROM control_risk_fraud_resource WHERE id=?',(hold,)).fetchone()[0],'confirmed')
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE control_fraud_resolutions SET outcome='cleared' WHERE alert_id=?",(hold,))

    def test_velocity_is_atomic_under_concurrent_authorizations(self):
        f=self.f
        self.db.execute("UPDATE control_fraud_rules SET enabled=1,threshold=1 WHERE id='authorization-velocity'")
        p,q=f.intent(1000),f.intent(1000)
        barrier=threading.Barrier(2)
        results=[]
        def attempt(payment):
            db=connect(f.path)
            try:
                barrier.wait(timeout=5)
                f.act(payment,'authorized',f.v,f.card,1000,db)
                results.append('authorized')
            except sqlite3.IntegrityError as e:
                results.append(str(e))
            finally:
                db.close()
        threads=[threading.Thread(target=attempt,args=(x,)) for x in (p,q)]
        for t in threads:t.start()
        for t in threads:t.join(timeout=10)
        self.assertCountEqual(results,['authorized','product_limit'])
        self.assertEqual(f.bal(f.b),49000)
        self.assertCountEqual([f.status(p),f.status(q)],['authorized','pending'])

    def test_individual_tariff_applies_by_merchant_then_falls_back_without_repricing(self):
        f=self.f
        p=f.intent(1000)
        first=f.authorize(p,1000)
        self.db.execute("INSERT INTO control_merchant_payment_tariffs(merchant_id,qr_free_minor,qr_one_minor,qr_two_minor,card_bps) VALUES(?,0,1,2,400)",(f.m,))
        q=f.intent(1000)
        second=f.authorize(q,1000)
        row=self.db.execute("SELECT id,card_bps,merchant,used_by_checkout FROM control_risk_tariffs_resource WHERE merchant_id=?",(f.m,)).fetchone()
        self.assertEqual(row,(f'merchant:{f.m}',400,'Company',1))
        self.assertEqual(self.db.execute("SELECT fast_bps FROM payment_tariff_rates WHERE id=?",(q,)).fetchone()[0],500)
        self.db.execute("UPDATE control_merchant_payment_tariffs SET enabled=0,version=2 WHERE merchant_id=?",(f.m,))
        r=f.intent(1000)
        third=f.authorize(r,1000)
        self.assertEqual([self.db.execute('SELECT fee_minor FROM payment_actions WHERE id=?',(x,)).fetchone()[0]
            for x in [first,second,third]],[20,40,20])
        self.assertEqual(self.db.execute("SELECT fast_bps FROM payment_tariff_rates WHERE id=?",(r,)).fetchone()[0],0)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'tariff_changed'):
            self.db.execute("UPDATE control_merchant_payment_tariffs SET enabled=1 WHERE merchant_id=?",(f.m,))

    def test_tariff_snapshot_and_currency_specific_treasury(self):
        f=self.f
        p=f.intent(1000)
        first=f.authorize(p,1000)
        self.db.execute("UPDATE payment_tariffs SET card_bps=400,version=version+1 WHERE currency='SIM:VLR'")
        q=f.intent(1000)
        second=f.authorize(q,1000)
        fees=[self.db.execute('SELECT fee_minor FROM payment_actions WHERE id=?',(x,)).fetchone()[0] for x in [first,second]]
        self.assertEqual(fees,[20,40])
        rows=self.db.execute('SELECT currency,reserve_minor,reserve_liability_minor,reconciled FROM control_risk_treasury_resource ORDER BY currency').fetchall()
        self.assertGreaterEqual(len({r[0] for r in rows}),3)
        self.assertTrue(all(isinstance(x[1],str) and x[1]==x[2] and x[3]==1 for x in rows))
