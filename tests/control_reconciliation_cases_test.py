"""Isolated observation fixtures: exercise the case rules, never edit a ledger."""
from pathlib import Path
import sqlite3
import unittest

MIGRATION = (Path(__file__).resolve().parents[1] /
             "experiments/sqlite-core/migrations/0087_control_reconciliation_cases.sql")


class Cases(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute("PRAGMA foreign_keys=ON")
        # A controlled read-source fixture models what the existing detector
        # reports before/after legitimate recovery; no settlement tables exist.
        self.db.executescript("""
          CREATE TABLE users(id TEXT PRIMARY KEY NOT NULL);
          CREATE TABLE currencies(code TEXT PRIMARY KEY NOT NULL);
          CREATE TABLE accounts(id TEXT PRIMARY KEY,book TEXT,currency TEXT);
          CREATE TABLE bank_reserve_report(id TEXT,currency TEXT,reserve_minor INTEGER,cb_liability_minor INTEGER);
          CREATE TABLE payment_intents(id TEXT,hold_account TEXT);
          CREATE TABLE account_balances(id TEXT);
          CREATE TABLE control_reserves(payment_id TEXT,account_id TEXT);
          CREATE TABLE control_merchant_legs(id TEXT,event_type TEXT,debit TEXT,credit TEXT);
          CREATE TABLE payment_actions(id TEXT,payment_id TEXT,action TEXT);
          CREATE TABLE control_payment_returns(id TEXT,payment_id TEXT);
          CREATE TABLE payment_context(id TEXT,buyer_account TEXT,merchant_account TEXT);
          CREATE TABLE control_adjustment_proposals(id TEXT PRIMARY KEY NOT NULL,kind TEXT,source_id TEXT,target_id TEXT);
          CREATE TABLE control_adjustment_outcomes(proposal_id TEXT,decision TEXT,approver TEXT);
          CREATE VIEW control_reconciliation AS SELECT 'bank:'||id AS id,'bank_reserve' AS kind,
             id AS subject_id,currency,CAST(reserve_minor AS TEXT) AS expected_minor,CAST(cb_liability_minor AS TEXT) AS observed_minor
          FROM bank_reserve_report WHERE reserve_minor<>cb_liability_minor OR reserve_minor<0;
          INSERT INTO users VALUES('discovery'),('reviewer');
          INSERT INTO currencies VALUES('SIM:VLR');
          INSERT INTO bank_reserve_report VALUES('test-bank','SIM:VLR',100,70);
          INSERT INTO accounts VALUES('bank-deposit','test-bank','SIM:VLR'),('bank-target','test-bank','SIM:VLR'),
            ('other-deposit','other-bank','SIM:VLR'),('other-target','other-bank','SIM:VLR');
          INSERT INTO control_adjustment_proposals VALUES('related','transfer','bank-deposit','bank-target'),
            ('unrelated','transfer','other-deposit','other-target'),('not-a-correction','reserve','bank-deposit',NULL);
        """)
        self.db.executescript(MIGRATION.read_text())

    def open(self, case="case", discrepancy="bank:test-bank"):
        return self.db.execute("""INSERT INTO control_reconciliation_cases(id,discrepancy_id,kind,subject_id,currency,
           opened_expected_minor,opened_observed_minor,opened_by,reason)
          SELECT ?,id,kind,subject_id,currency,expected_minor,observed_minor,'discovery','Actual case opened'
          FROM control_reconciliation WHERE id=?""", (case, discrepancy)).rowcount

    def snapshot(self):
        return self.db.execute("""SELECT status,live_state,expected_minor,observed_minor,last_outcome
          FROM control_reconciliation_case_current WHERE id='case'""").fetchone()

    def check(self, key, kind="recheck", actor="reviewer", outcome=None):
        return self.db.execute("""INSERT INTO control_reconciliation_case_checks
          (id,case_id,actor,action,outcome,expected_minor,observed_minor,reason)
          SELECT ?,v.id,?,?,COALESCE(?,v.live_state),v.expected_minor,v.observed_minor,'Read detector again'
          FROM control_reconciliation_case_current v WHERE v.id='case'""", (key,actor,kind,outcome))

    def test_scoped_evidence_is_never_repair_or_closure(self):
        self.assertEqual(self.open(discrepancy="nonexistent"),0)
        self.assertEqual(self.open(),1)
        with self.assertRaisesRegex(sqlite3.IntegrityError, "case already open"):
            self.open("duplicate")
        for proposal in ["unrelated","not-a-correction"]:
            with self.assertRaisesRegex(sqlite3.IntegrityError,"unrelated adjustment"):
                self.db.execute("INSERT INTO control_reconciliation_case_links(case_id,proposal_id,actor,reason) VALUES ('case',?,'reviewer','Reference evidence')", (proposal,))
        self.db.execute("INSERT INTO control_reconciliation_case_links(case_id,proposal_id,actor,reason) VALUES ('case','related','reviewer','Reference evidence')")
        self.db.execute("INSERT INTO control_adjustment_outcomes VALUES ('related','approve','reviewer')")
        with self.assertRaisesRegex(sqlite3.IntegrityError, "recheck changed"):
            self.check("fabricated", outcome="matched")
        self.check("observed")
        with self.assertRaises(sqlite3.IntegrityError):
            self.check("not-fixed",kind="close")
        self.assertEqual(self.snapshot(),("investigating","mismatch","100","70","mismatch"))

    def test_only_live_anchored_and_independently_reviewed_match_closes(self):
        self.open()
        self.db.execute("DELETE FROM bank_reserve_report")
        self.check("anchor-lost")
        self.assertEqual(self.snapshot(),("investigating","anchor_missing",None,None,"anchor_missing"))
        with self.assertRaises(sqlite3.IntegrityError):
            self.check("cannot-close",kind="close")
        self.db.execute("INSERT INTO bank_reserve_report VALUES('test-bank','SIM:VLR',100,100)")
        with self.assertRaisesRegex(sqlite3.IntegrityError, "latest recheck"):
            self.check("unrecorded-match",kind="close")
        self.check("verified")
        with self.assertRaisesRegex(sqlite3.IntegrityError, "independent reviewer"):
            self.check("self-approve",kind="close",actor="discovery")
        self.db.execute("UPDATE bank_reserve_report SET cb_liability_minor=98")
        with self.assertRaises(sqlite3.IntegrityError):
            self.check("stale-good",kind="close")
        self.db.execute("UPDATE bank_reserve_report SET cb_liability_minor=100")
        self.check("new-good")
        self.check("closed",kind="close")
        self.assertEqual(self.snapshot(),("resolved","matched",None,None,"matched"))
        self.db.execute("UPDATE bank_reserve_report SET cb_liability_minor=81")
        self.assertEqual(self.snapshot()[:2],("resolved","mismatch"))
        self.assertEqual(self.open("recurrence"),1)
        with self.assertRaisesRegex(sqlite3.IntegrityError,"immutable reconciliation"):
            self.db.execute("DELETE FROM control_reconciliation_case_checks WHERE id='closed'")
        with self.assertRaisesRegex(sqlite3.IntegrityError,"immutable reconciliation"):
            self.db.execute("UPDATE control_reconciliation_cases SET opened_expected_minor='0' WHERE id='case'")


if __name__ == "__main__":
    unittest.main()
