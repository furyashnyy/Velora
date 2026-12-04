"""Simulated commission shares are actual protected balances, not displayed percentages."""
import json
import sqlite3
import threading
import unittest

import sqlite_network_test as network
from sqlite_core_test import uid


class Commission(unittest.TestCase):
    def setUp(self):
        self.fx = network.Network()
        self.fx.setUp()
        self.addCleanup(self.fx.tearDown)
        self.db = self.fx.db

    def policy(self, issuer=3500, ops=2000, version=1):
        self.db.execute(
            "INSERT INTO control_commission_policy_versions(merchant_id,version,issuer_bps,operations_bps,actor,reason)"
            " VALUES(?,?,?,?,?,'Synthetic acquiring split')",
            (self.fx.m,version,issuer,ops,self.fx.u),
        )

    def view(self, payment):
        return self.db.execute(
            "SELECT policy_version,captured_fee_minor,issuer_fee_minor,operations_fee_minor,platform_fee_minor,"
            " returned_fee_minor,issuer_reserved_minor,operations_reserved_minor,platform_net_minor,status "
            "FROM control_commission_allocation_overview WHERE id=?", (payment,)
        ).fetchone()

    def compare_reconciliation(self):
        self.assertEqual(self.db.execute("SELECT id FROM control_commission_reconciliation").fetchall(), [])

    def part(self,p,n,fee,db=None):
        db = db or self.db
        db.execute(
            "INSERT INTO control_payment_returns(id,payment_id,kind,source,actor,idempotency_key,amount,fee,reserve_draw,reason,single_payer_credit)"
            " VALUES(?,?,'refund','control',?,?,?,?,0,'Test refund',1)",
            (uid(),p,self.fx.w,uid(),n,fee),
        )

    def test_default_no_movement_and_versioned_hold_then_exact_legacy_full_recoupment(self):
        old = self.fx.intent(200)
        self.fx.authorize(old,200)
        self.policy()
        self.fx.act(old,"captured",self.fx.u)
        self.assertIsNone(self.view(old))
        self.fx.act(old,"refunded",self.fx.u)
        p = self.fx.intent()
        before = self.fx.bal(network.TREASURY)
        self.fx.authorize(p)
        with self.assertRaises(sqlite3.IntegrityError):
            self.policy(6000,1000,3)
        with self.assertRaises(sqlite3.IntegrityError):
            self.policy(6000,5000,2)
        self.policy(6000,1000,2)
        self.assertIsNone(self.view(p))
        self.fx.act(p,"captured",self.fx.u)
        self.assertEqual(self.view(p),(1,'246','86','49','111','0','86','49','111','allocated'))
        self.assertEqual(self.fx.bal(network.TREASURY),before+111)
        self.assertEqual(self.fx.bal('commission-i:'+p),86)
        self.assertEqual(self.fx.bal('commission-o:'+p),49)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(
                "INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'rtgs',?,?)",
                (uid(),self.fx.u,json.dumps([self.fx.pair('commission-i:'+p,self.fx.a,1)])),
            )
        self.fx.act(p,"refunded",self.fx.u)
        self.assertEqual(self.view(p),(1,'246','86','49','111','246','0','0','0','returned'))
        self.assertEqual(self.fx.bal(network.TREASURY),before)
        self.assertEqual(self.fx.bal(self.fx.b),50000)
        self.compare_reconciliation()

    def test_cumulative_partial_and_chargeback_recoupment_exact(self):
        self.policy()
        p=self.fx.intent()
        self.fx.authorize(p)
        self.fx.act(p,"captured",self.fx.u)
        self.part(p,1000,20)
        self.assertEqual(self.view(p),(1,'246','86','49','111','20','79','45','102','partially_returned'))
        d=uid()
        self.db.execute(
            "INSERT INTO control_disputes(id,payment_id,opened_by,reason,amount) VALUES(?,?,?,'Cardholder request',500)",
            (d,p,self.fx.w),
        )
        self.db.execute(
            "INSERT INTO control_dispute_decisions(dispute_id,id,actor,outcome,reason)"
            " VALUES(?,?,?,'upheld','Issue with delivery')", (d,uid(),self.fx.u),
        )
        self.assertEqual(self.view(p),(1,'246','86','49','111','30','76','43','97','partially_returned'))
        self.part(p,10800,216)
        self.assertEqual(self.view(p),(1,'246','86','49','111','246','0','0','0','returned'))
        self.assertEqual(self.fx.bal(self.fx.b),50000)
        self.compare_reconciliation()

    def test_simultaneous_returns_and_rounding_with_all_fee_allocated(self):
        self.policy(10000,0)
        p=self.fx.intent()
        self.fx.authorize(p)
        start=self.fx.bal(network.TREASURY)
        self.fx.act(p,"captured",self.fx.u)
        self.assertEqual(self.fx.bal(network.TREASURY),start)
        self.assertEqual(self.view(p),(1,'246','246','0','0','0','246','0','0','allocated'))
        barrier=threading.Barrier(2)
        results=[]
        def attempt():
            db=network.connect(self.fx.path)
            barrier.wait()
            try:
                self.part(p,8000,160,db)
                results.append(True)
            except sqlite3.IntegrityError:
                results.append(False)
            finally:db.close()
        threads=[threading.Thread(target=attempt) for _ in range(2)]
        for t in threads:t.start()
        for t in threads:t.join()
        self.assertEqual(sorted(results),[False,True])
        self.assertEqual(self.fx.bal(network.TREASURY),start)
        self.assertEqual(self.view(p),(1,'246','246','0','0','160','86','0','0','partially_returned'))
        self.part(p,4300,86)
        self.assertEqual(self.fx.bal(network.TREASURY),start)
        self.assertEqual(self.view(p),(1,'246','246','0','0','246','0','0','0','returned'))
        self.compare_reconciliation()

    def test_small_fee_moves_one_unit_on_every_increment_not_negative(self):
        self.policy(3333,6667)
        p=self.fx.intent(250)
        self.fx.authorize(p,250)
        self.fx.act(p,"captured",self.fx.u)
        self.assertEqual(self.view(p),(1,'5','1','4','0','0','1','4','0','allocated'))
        for _ in range(5): self.part(p,50,1)
        self.assertEqual(self.view(p),(1,'5','1','4','0','5','0','0','0','returned'))
        self.compare_reconciliation()
