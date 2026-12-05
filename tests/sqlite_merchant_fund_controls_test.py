"""Financial release, guarded reserve payouts, and reconciliation on disposable SQLite."""
import json
import sqlite3
import time
import unittest

import sqlite_network_test as network
from sqlite_core_test import uid


class MerchantFunds(unittest.TestCase):
    def setUp(self):
        self.fx = network.Network()
        self.fx.setUp()
        self.addCleanup(self.fx.tearDown)
        self.db = self.fx.db

    def policy(self, bps=2500):
        self.db.execute(
            "INSERT INTO control_reserve_policies(merchant_id,basis_points,hold_seconds,changed_by,reason)"
            " VALUES(?,?,60,?,'Tier 1 merchant') "
            " ON CONFLICT(merchant_id) DO UPDATE SET basis_points=excluded.basis_points",
            (self.fx.m, bps, self.fx.u),
        )

    def purchase(self):
        p = self.fx.intent()
        self.fx.authorize(p)
        return p

    def payout(self, n, destination=None, key=None):
        self.db.execute(
            "INSERT INTO control_payouts(id,merchant_id,actor,idempotency_key,destination_id,amount,reason)"
            " VALUES(?,?,?,?,?,?,'Operator payout')",
            (uid(), self.fx.m, self.fx.w, key or uid(), destination or self.fx.a, n),
        )

    def test_exact_reserve_after_capture_and_guarded_payout(self):
        self.policy()
        p = self.purchase()
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_reserves").fetchone()[0], 0)
        self.fx.act(p, "captured", self.fx.u)
        amount, account, bps = self.db.execute(
            "SELECT amount,account_id,basis_points FROM control_reserves WHERE payment_id=?", (p,)
        ).fetchone()
        self.assertEqual((amount, bps), (3013, 2500))
        self.assertEqual(self.fx.bal(self.fx.ca), 135000 + 12054 - 3013)
        self.assertEqual(self.fx.bal(account), 3013)
        self.policy(9000)
        self.assertEqual(self.fx.bal(account), 3013)
        before = self.fx.bal(self.fx.a)
        with self.assertRaises(sqlite3.IntegrityError):
            self.payout(self.fx.bal(self.fx.ca) + 1)
        with self.assertRaises(sqlite3.IntegrityError):
            self.payout(10, self.fx.b)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_payouts").fetchone()[0], 0)
        k = uid()
        self.payout(120, key=k)
        with self.assertRaises(sqlite3.IntegrityError):
            self.payout(120, key=k)
        self.assertEqual(self.fx.bal(self.fx.a), before + 120)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_payouts").fetchone()[0], 1)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_reconciliation").fetchone()[0], 0)

    def test_release_refund_even_when_reserved_proceeds_are_all_that_remain(self):
        self.policy(10000)
        p = self.purchase()
        self.fx.act(p, "captured", self.fx.u)
        self.payout(self.fx.bal(self.fx.ca))
        self.assertEqual(self.fx.bal(self.fx.ca), 0)
        self.fx.act(p, "refunded", self.fx.u)
        self.assertEqual(self.fx.bal(self.fx.b), 50000)
        self.assertEqual(self.fx.bal(self.fx.ca), 0)
        self.assertEqual(self.db.execute("SELECT cause FROM control_reserve_releases").fetchone()[0], "payment_return")

    def test_maturity_exact_once_and_no_early_release(self):
        self.policy()
        p = self.purchase()
        self.fx.act(p, "captured", self.fx.u)
        stmt = "INSERT INTO control_reserve_releases(payment_id,id,cause) VALUES(?,?,'matured')"
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(stmt, (p, uid()))
        release_at = self.db.execute(
            "SELECT release_at FROM control_reserves WHERE payment_id=?", (p,)
        ).fetchone()[0]
        self.db = network.connect(self.fx.path)
        self.addCleanup(self.db.close)
        self.db.create_function("unixepoch", 0, lambda: max(release_at, int(time.time())))
        self.db.execute(stmt, (p, uid()))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(stmt, (p, uid()))
        self.assertEqual(self.fx.bal(self.fx.ca), 147054)
        record = self.db.execute("SELECT status,released_at FROM control_reserve_overview").fetchone()
        self.assertEqual(record, ("released", max(release_at, int(time.time()))))

    def test_reconciliation_identifies_real_mismatches(self):
        p = self.purchase()
        hold, expected = self.db.execute(
            "SELECT hold_account,amount FROM payment_intents WHERE id=?", (p,)
        ).fetchone()
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_reconciliation").fetchone()[0], 0)
        # Model DB damage only in this isolated test, bypassing normal operation.
        self.db.execute(
            "INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'rtgs',?,?)",
            (uid(), self.fx.u, json.dumps([self.fx.pair(hold, self.fx.ca, 25)])),
        )
        self.assertEqual(
            self.db.execute("SELECT id,kind,expected_minor,observed_minor FROM control_reconciliation").fetchall(),
            [("hold:" + p, "payment_hold", str(expected), str(expected - 25))],
        )

    def refund(self, p, n, fee, draw, key=None, db=None):
        db = db or self.db
        db.execute(
            "INSERT INTO control_payment_returns"
            "(id,payment_id,kind,source,actor,idempotency_key,amount,fee,reserve_draw,reason,single_payer_credit)"
            " VALUES(?,?,'refund','control',?,?,?,?,?,'Operator refund',1)",
            (uid(), p, self.fx.w, key or uid(), n, fee, draw),
        )

    def dispute(self, p, n):
        d = uid()
        self.db.execute(
            "INSERT INTO control_disputes(id,payment_id,opened_by,reason,amount) VALUES(?,?,?,'Cardholder request',?)",
            (d, p, self.fx.w, n),
        )
        return d

    def decide(self, d, outcome):
        self.db.execute(
            "INSERT INTO control_dispute_decisions(dispute_id,id,actor,outcome,reason)"
            " VALUES(?,?,?,?,'Operator investigation')", (d, uid(), self.fx.u, outcome),
        )

    def test_partial_refund_and_dispute_keep_exact_balances_and_read_status(self):
        self.policy()
        p = self.purchase()
        self.fx.act(p, "captured", self.fx.u)
        k = uid()
        self.refund(p, 1000, 20, 980, key=k)
        with self.assertRaises(sqlite3.IntegrityError):
            self.refund(p, 1000, 20, 980, key=k)
        self.assertEqual(self.fx.bal(self.fx.b), 38700)
        payer = [x for x in self.fx.query("history", self.fx.v, None, None, None, 101)["items"] if x["type"]=="payment_partial_return"]
        self.assertEqual([(x["amount_minor"],x["receipt_kind"]) for x in payer],[("1000","velora_pay")])
        self.assertEqual(self.fx.query("receipt", self.fx.v, payer[0]["id"], self.fx.b)["details"]["merchant_name"], "Company")
        d = self.dispute(p, 500)
        self.db.execute(
            "INSERT INTO control_dispute_evidence(id,dispute_id,actor,evidence)"
            " VALUES(?,?,?,'Expected receipt reference')", (uid(), d, self.fx.u),
        )
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(
                "INSERT INTO control_payment_returns"
                "(id,payment_id,kind,source,actor,idempotency_key,dispute_id,amount,fee,reserve_draw,reason)"
                " VALUES(?,?,'chargeback','dispute',?,?,?,500,10,490,'Forged decision')",
                (uid(), p, self.fx.w, uid(), d),
            )
        self.decide(d, "upheld")
        self.assertEqual(self.fx.bal(self.fx.b), 39200)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_reconciliation").fetchone()[0], 0)
        self.assertEqual(self.fx.query("payment_detail", self.fx.v, p)["returned_amount_minor"], "1500")
        with self.assertRaises(sqlite3.IntegrityError):
            self.fx.act(p, "refunded", self.fx.u)
        with self.assertRaises(sqlite3.IntegrityError):
            self.refund(p, 10801, 216, 1543)
        self.refund(p, 10800, 216, 1543)
        self.assertEqual(self.fx.bal(self.fx.b), 50000)
        self.assertEqual(self.fx.bal(self.fx.ca), 135000)
        self.assertEqual(self.fx.query("payment_detail", self.fx.v, p)["status"], "refunded")
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_reconciliation").fetchone()[0], 0)

    def test_failed_chargeback_rolls_back_decision_and_every_movement(self):
        p = self.purchase()
        self.fx.act(p, "captured", self.fx.u)
        d = self.dispute(p, 1000)
        self.payout(self.fx.bal(self.fx.ca))
        before = self.fx.bal(self.fx.b)
        with self.assertRaises(sqlite3.IntegrityError):
            self.decide(d, "upheld")
        self.assertEqual(self.db.execute("SELECT status FROM control_dispute_overview").fetchone()[0], "open")
        self.assertEqual(self.fx.bal(self.fx.b), before)
        self.assertEqual(self.db.execute("SELECT COUNT(*) FROM control_payment_returns").fetchone()[0], 0)
        self.decide(d, "rejected")
        self.assertEqual(self.db.execute("SELECT status FROM control_dispute_overview").fetchone()[0], "rejected")

    def test_parallel_refunds_never_exceed_captured_amount(self):
        import threading
        p = self.purchase()
        self.fx.act(p, "captured", self.fx.u)
        gate = threading.Barrier(2)
        out = []

        def attempt():
            db = network.connect(self.fx.path)
            gate.wait()
            try:
                self.refund(p, 8000, 160, 0, db=db)
                out.append("completed")
            except sqlite3.IntegrityError:
                out.append("rejected")
            finally:
                db.close()

        workers = [threading.Thread(target=attempt) for _ in range(2)]
        for t in workers:
            t.start()
        for t in workers:
            t.join()
        self.assertEqual(sorted(out), ["completed", "rejected"])
        self.assertEqual(self.fx.bal(self.fx.b), 45700)

    def test_scheduled_payout_leaves_retain_and_reserved_proceeds_untouched(self):
        self.policy()
        p = self.purchase()
        self.fx.act(p, "captured", self.fx.u)
        now = self.db.execute("SELECT unixepoch()").fetchone()[0]
        self.db.execute(
            "INSERT INTO control_payout_schedules"
            "(merchant_id,enabled,interval_seconds,minimum,maximum,retained,next_run_at,changed_by,reason)"
            " VALUES(?,1,3600,100,43000,130000,?,?,'Schedule merchant payouts')",
            (self.fx.m, now-1, self.fx.w),
        )
        start_company, start_wallet = self.fx.bal(self.fx.ca), self.fx.bal(self.fx.a)
        due, amount = self.db.execute(
            "SELECT next_run_at,amount FROM control_payout_due_amount WHERE merchant_id=?", (self.fx.m,)
        ).fetchone()
        self.assertEqual(amount, start_company-130000)
        insert = "INSERT INTO control_payout_runs(id,merchant_id,due_at,status,amount) VALUES(?,?,?,'completed',?)"
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(insert, (uid(), self.fx.m, due, amount+1))
        self.db.execute(insert, (uid(), self.fx.m, due, amount))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(insert, (uid(), self.fx.m, due, amount))
        self.assertEqual(self.fx.bal(self.fx.a), start_wallet+amount)
        self.assertEqual(self.fx.bal(self.fx.ca), 130000)
        self.assertEqual(self.db.execute("SELECT count(*) FROM control_payout_due_amount").fetchone()[0], 0)
        self.assertEqual(self.db.execute("SELECT status FROM control_reserve_overview").fetchone()[0], "held")

    def test_automatic_capture_policy_snapshots_only_fixed_new_intents(self):
        old = self.fx.intent()
        self.db.execute(
            "INSERT INTO control_auto_capture_policies(merchant_id,enabled,changed_by,reason)"
            " VALUES(?,1,?,'Enable automatic captures')", (self.fx.m, self.fx.u)
        )
        fixed = self.fx.intent()
        hold,verify,estimate = uid(),uid(),uid()
        for payment,seconds,verification_only,card_authorization in [(hold,240,0,0),(verify,240,1,0),(estimate,None,0,1)]:
            self.db.execute(
                "INSERT INTO payment_intents(id,terminal_id,idem,amount,description,authorization_hold_seconds,"
                " verification_only,card_authorization) VALUES(?,?,?,300,'Test intent',?,?,?)",
                (payment,self.fx.t,uid(),seconds,verification_only,card_authorization),
            )
        self.db.execute("UPDATE control_auto_capture_policies SET enabled=0 WHERE merchant_id=?", (self.fx.m,))
        new = self.fx.intent()
        self.assertEqual(self.db.execute("SELECT payment_id FROM control_auto_capture_intents").fetchall(), [(fixed,)])
        self.assertEqual(len({old,fixed,hold,verify,estimate,new}), 6)

    def test_upgrade_0056_preserves_split_receipts_and_webhook_retry_leases(self):
        import pathlib
        import tempfile
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as d:
            root = pathlib.Path(d)
            (root/"migrations").mkdir()
            sql = sorted((network.ROOT/"migrations").glob("*.sql"))
            for path in sql:
                if path.name[:4] < "0057":
                    (root/"migrations"/path.name).symlink_to(path)
            old = network.Network()
            with patch.object(network, "ROOT", root):
                old.setUp()
            self.addCleanup(old.tearDown)
        db = old.db
        db.execute(
            "INSERT INTO control_reserve_policies(merchant_id,basis_points,hold_seconds,changed_by,reason)"
            " VALUES(?,2500,60,?,'Tier 1 merchant')", (old.m, old.u),
        )
        db.execute("INSERT INTO pay_webhook_targets(terminal_id,version) VALUES(?,'legacy')", (old.t,))
        p = old.intent()
        old.authorize(p)
        old.act(p,"captured",old.u)
        event = uid()
        db.execute(
            "INSERT INTO control_payment_returns"
            "(id,payment_id,kind,source,actor,idempotency_key,amount,fee,reserve_draw,reason)"
            " VALUES(?,?,'refund','control',?,?,800,16,784,'0056 refund')", (event,p,old.w,uid())
        )
        db.execute("UPDATE pay_webhook_events SET attempts=3,lease_until=unixepoch()+60")
        old_pairs = db.execute("SELECT pairs FROM settlement_batches WHERE id=?", (event,)).fetchone()
        old_hooks = db.execute(
            "SELECT id,version,payload,attempts,lease_until FROM pay_webhook_events ORDER BY id"
        ).fetchall()
        db.executescript(next(x for x in sql if x.name[:4]=="0057").read_text())
        self.assertEqual(db.execute("SELECT pairs FROM settlement_batches WHERE id=?", (event,)).fetchone(),old_pairs)
        self.assertEqual(db.execute("SELECT single_payer_credit FROM control_payment_returns").fetchone()[0],0)
        self.assertEqual(db.execute("SELECT count(*) FROM control_reconciliation").fetchone()[0],0)
        self.assertEqual(
            db.execute("SELECT id,version,payload,attempts,lease_until FROM pay_webhook_events ORDER BY id").fetchall(),
            old_hooks,
        )
        self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(),[])
