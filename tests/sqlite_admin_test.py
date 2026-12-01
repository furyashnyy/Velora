"""Regression coverage for administrator ledger and card guards.

Uses a disposable SQLite database and the existing synthetic account fixtures.
Run with: python3 -m unittest discover -s tests -p 'sqlite_admin_test.py'
"""
import json
import pathlib
import sqlite3
import tempfile
import unittest
from sqlite_core_test import connect, register, uid

ROOT = pathlib.Path(__file__).resolve().parents[1] / 'experiments/sqlite-core/migrations'


class AdminGuards(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.db = connect(pathlib.Path(self.tmp.name) / 'admin.db')
        for migration in sorted(ROOT.glob('*.sql')):
            self.db.executescript(migration.read_text())
        self.reviewer, _ = register(self.db, 'admin_fixture', b'a' * 32)
        self.customer, self.account = register(self.db, 'customer_fixture', b'b' * 32)

    def tearDown(self):
        self.db.close()
        self.tmp.cleanup()

    def balance(self, account):
        return self.db.execute('SELECT balance FROM account_balances WHERE id=?', (account,)).fetchone()[0]

    def test_balance_adjustment_requires_record_and_preserves_reserves(self):
        equity, asset, liability = self.db.execute(
            "SELECT equity,asset,liability FROM cb_facilities WHERE cb='cb-vlr'"
        ).fetchone()
        old = self.balance(self.account)
        old_asset, old_liability = self.balance(asset), self.balance(liability)
        key = uid()
        pairs = [
            dict(id=uid(), book='cb-vlr', currency='SIM:VLR', debit=equity, credit=liability, amount=1500),
            dict(id=uid(), book='velora', currency='SIM:VLR', debit=asset, credit=self.account, amount=1500),
        ]
        statement = "INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'admin_balance_credit',?,?)"
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(statement, (key, self.reviewer, json.dumps(pairs)))
        self.db.execute('BEGIN IMMEDIATE')
        self.db.execute(
            'INSERT INTO admin_balance_changes(id,telegram_admin_id,reviewer,account_id,delta,before_minor,after_minor,reason) VALUES(?,?,?,?,?,?,?,?)',
            (key, 12345, self.reviewer, self.account, 1500, old, old + 1500, 'Fixture correction'),
        )
        self.db.execute(statement, (key, self.reviewer, json.dumps(pairs)))
        self.db.execute('COMMIT')
        self.assertEqual(self.balance(self.account), old + 1500)
        self.assertEqual(self.balance(asset), old_asset - 1500)
        self.assertEqual(self.balance(liability), old_liability + 1500)
        self.assertEqual(self.balance(asset) + self.balance(liability), 0)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('DELETE FROM admin_balance_changes WHERE id=?', (key,))
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(), [])

    def test_admin_card_freeze_cannot_be_released_by_customer(self):
        card = uid()
        self.db.execute(
            "INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design) VALUES(?,?,?,?, 'azure')",
            (card, self.customer, self.account, uid()),
        )
        self.db.execute("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,'issued',1)", (uid(), card, self.customer))
        self.db.execute('BEGIN IMMEDIATE')
        self.db.execute("INSERT INTO admin_card_locks(card_id,telegram_admin_id,reason) VALUES(?,12345,'Fixture freeze')", (card,))
        self.db.execute("UPDATE virtual_cards SET status='frozen',version=2 WHERE id=?", (card,))
        self.db.execute("INSERT INTO admin_card_events(card_id,version,reviewer,telegram_admin_id,action,reason) VALUES(?,2,?,12345,'frozen','Fixture freeze')", (card, self.reviewer))
        self.db.execute("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,'frozen',2)", (uid(), card, self.reviewer))
        self.db.execute('COMMIT')
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE virtual_cards SET status='active',version=3 WHERE id=?", (card,))
        self.assertEqual(self.db.execute('SELECT status,version FROM virtual_cards WHERE id=?', (card,)).fetchone(), ('frozen', 2))
        self.db.execute('BEGIN IMMEDIATE')
        self.db.execute('DELETE FROM admin_card_locks WHERE card_id=?', (card,))
        self.db.execute("UPDATE virtual_cards SET status='active',version=3 WHERE id=?", (card,))
        self.db.execute("INSERT INTO admin_card_events(card_id,version,reviewer,telegram_admin_id,action,reason) VALUES(?,3,?,12345,'active','Fixture release')", (card, self.reviewer))
        self.db.execute("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,'active',3)", (uid(), card, self.reviewer))
        self.db.execute('COMMIT')
        self.assertEqual(self.db.execute('SELECT status FROM virtual_cards WHERE id=?', (card,)).fetchone(), ('active',))


if __name__ == '__main__':
    unittest.main()
