"""Only independently approved, paid virtual operating expenses affect the budget."""
import concurrent.futures
import json
from pathlib import Path
import sqlite3
import tempfile
import threading
import unittest

from sqlite_core_test import connect, register, uid


class OperatingExpenses(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.path = Path(self.tmp.name) / "budget.sqlite3"
        self.db = connect(self.path)
        self.db.execute("PRAGMA journal_mode=WAL")
        migrations = Path(__file__).resolve().parents[1] / "experiments/sqlite-core/migrations"
        for migration in sorted(migrations.glob("*.sql")):
            self.db.executescript(migration.read_text())
        self.maker, self.source = register(self.db, "maker", b"a"*32)
        self.checker, self.checking = register(self.db, "checker", b"b"*32)
        self.vendor, self.dest = register(self.db, "vendor", b"c"*32)

    def tearDown(self):
        self.db.close()
        self.tmp.cleanup()

    def request(self, kind, amount, account, reference=None):
        rid = uid()
        self.db.execute("""INSERT INTO operating_requests
          (id,kind,account_id,proposer,amount_minor,category,reference,reason)
          VALUES(?,?,?,?,?,?,?,'Fixture purchase or funding')""",
          (rid, kind, account, self.maker, amount, "funding" if kind=="fund" else "support",
           reference or rid.upper()))
        return rid

    def decide(self, rid, actor=None, decision="approve", db=None):
        did = uid()
        (db or self.db).execute("""INSERT INTO operating_decisions(id,request_id,reviewer,decision,reason)
                      VALUES(?,?,?,?,'Checked fixture document')""",(did,rid,actor or self.checker,decision))
        return did

    def fund(self,n=1000):
        rid=self.request("fund",n,self.source)
        self.decide(rid)
        return rid

    def balance(self,acct):
        return self.db.execute("SELECT balance FROM account_balances WHERE id=?", (acct,)).fetchone()[0]

    def test_only_voluntary_owned_deposit_funded_not_fees_or_customer_money(self):
        for acct in (self.dest,"00000000-0000-4000-8000-000000000005","8c111b8d-4fdc-4c75-8cfe-0c28eadabce4"):
            with self.assertRaisesRegex(sqlite3.IntegrityError,"operating_ineligible"):
                self.request("fund",1,acct)
        fund = self.fund()
        with self.assertRaisesRegex(sqlite3.IntegrityError,"operating_ineligible"):
            self.request("expense",5,self.source)
        r=self.request("expense",50,self.checking)
        with self.assertRaisesRegex(sqlite3.IntegrityError,"operating_ineligible"):
            self.decide(r)
        self.assertEqual(self.balance(fund),1000)

    def test_document_approvals_and_exact_balances(self):
        fund=self.fund(900)
        rid=self.request("expense",235,self.dest,"SUP-24")
        with self.assertRaises(sqlite3.IntegrityError):
            self.request("expense",235,self.dest,"SUP-24")
        with self.assertRaisesRegex(sqlite3.IntegrityError,"independent_review_required"):
            self.decide(rid,self.maker)
        self.assertEqual((self.balance(fund),self.balance(self.dest)),(900,100000))
        paid=self.decide(rid)
        with self.assertRaises(sqlite3.IntegrityError):
            self.decide(rid)
        self.assertEqual((self.balance(fund),self.balance(self.dest)),(665,100235))
        kind,actor,pairs=self.db.execute("SELECT event_type,actor,pairs FROM settlement_batches WHERE id=?",(paid,)).fetchone()
        self.assertEqual((kind,actor),("operating_expense_paid",self.checker))
        self.assertEqual(json.loads(pairs),[dict(id=paid,book="velora",currency="SIM:VLR",debit=fund,credit=self.dest,amount=235)])
        for sql in ("UPDATE operating_requests SET amount_minor=1","DELETE FROM operating_decisions","DELETE FROM operating_budgets"):
            with self.assertRaisesRegex(sqlite3.IntegrityError,"immutable"):
                self.db.execute(sql)

    def test_denial_and_ineligible_at_decision_do_not_consume_cash(self):
        fund=self.fund()
        rid=self.request("expense",200,self.dest)
        self.db.execute("INSERT INTO admin_suspensions(user_id,actor_id) VALUES(?,?)",(self.vendor,self.checker))
        with self.assertRaisesRegex(sqlite3.IntegrityError,"operating_ineligible"):
            self.decide(rid)
        did=self.decide(rid,decision="reject")
        self.assertIsNone(self.db.execute("SELECT 1 FROM settlement_batches WHERE id=?",(did,)).fetchone())
        self.assertEqual(self.balance(fund),1000)

    def test_cannot_deplete_budget_with_other_event(self):
        fund=self.fund(123)
        tx=uid()
        with self.assertRaisesRegex(sqlite3.IntegrityError,"isolated_operating_budget"):
            self.db.execute("INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,actor,debit,credit,amount) VALUES(?,'velora','SIM:VLR','transfer',?,?,?,?,1)",
                            (tx,tx,self.maker,fund,self.dest))
        with self.assertRaisesRegex(sqlite3.IntegrityError,"operating_invalid_settlement"):
            self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'operating_expense_paid',?,?)",
                            (tx,self.checker,json.dumps([dict(id=tx,book="velora",currency="SIM:VLR",debit=fund,credit=self.dest,amount=1)])))
        self.assertEqual(self.balance(fund),123)

    def test_concurrent_competing_expenses_do_not_overspend(self):
        fund=self.fund(1000)
        requests=[self.request("expense",800,self.dest) for _ in range(2)]
        barrier=threading.Barrier(2)
        def run(rid):
            db=connect(self.path)
            try:
                barrier.wait(timeout=4)
                self.decide(rid,db=db)
                return "settled"
            except sqlite3.IntegrityError as e:
                self.assertIn("insufficient funds",str(e))
                return "pending"
            finally:
                db.close()
        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            self.assertCountEqual(pool.map(run,requests),["pending","settled"])
        self.assertEqual((self.balance(fund),self.balance(self.dest)),(200,100800))
        statuses=self.db.execute("SELECT status FROM operating_request_resource WHERE kind='expense'").fetchall()
        self.assertCountEqual(statuses,[("pending",),("settled",)])
