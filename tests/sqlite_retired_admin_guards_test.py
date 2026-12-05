"""Regression coverage for historical ledger, card and audit guards after admin removal.

Uses a disposable SQLite database and the existing synthetic account fixtures.
Run with: python3 -m unittest discover -s tests -p 'sqlite_retired_admin_guards_test.py'
"""
import json
import pathlib
import sqlite3
import tempfile
import unittest
from sqlite_core_test import connect, register, uid

REPO = pathlib.Path(__file__).resolve().parents[1]
ROOT = REPO / 'experiments/sqlite-core/migrations'
class HistoricalAdminGuards(unittest.TestCase):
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

    def test_isolated_admin_principal_and_support_reply(self):
        principal = uid()
        self.db.execute(
            "INSERT INTO users(id,username,password_hash,telegram_only,email_verified,deleted_at) VALUES(?,?,'$argon2id$disabled-system-principal',1,0,unixepoch())",
            (principal, 'sysadm_' + principal.replace('-', '')[:24]),
        )
        self.db.execute("INSERT INTO admin_principals(telegram_admin_id,user_id) VALUES(12345,?)", (principal,))
        for statement, values in [
            ("INSERT INTO sessions VALUES(?,?,unixepoch()+600)", (b'p' * 32, principal)),
            ("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,12345)", (principal,)),
            ("INSERT INTO regulator_members(user_id) VALUES(?)", (principal,)),
            ("INSERT INTO support_agents(user_id) VALUES(?)", (principal,)),
            ("UPDATE users SET deleted_at=NULL WHERE id=?", (principal,)),
            ("INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(?,'velora','SIM:VLR',?,'deposit')", (uid(), principal)),
        ]:
            with self.assertRaises(sqlite3.IntegrityError):
                self.db.execute(statement, values)
        ticket = uid()
        self.db.execute("INSERT INTO support_tickets(id,owner_id,subject,status) VALUES(?,?,?,'open')", (ticket, self.customer, 'Fixture question'))
        msg = uid()
        statement = "INSERT INTO support_messages(id,ticket,sender,sender_kind,body) VALUES(?,?,?,'agent','Fixture response')"
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(statement, (msg, ticket, principal))
        self.db.execute("INSERT INTO admin_support_replies(message_id,ticket,principal,telegram_admin_id) VALUES(?,?,?,12345)", (msg, ticket, principal))
        self.db.execute(statement, (msg, ticket, principal))
        self.assertEqual(self.db.execute("SELECT agent_id FROM support_tickets WHERE id=?", (ticket,)).fetchone(), (None,))
        self.assertEqual(self.db.execute("SELECT sender_kind,body FROM support_messages WHERE id=?", (msg,)).fetchone(), ('agent', 'Fixture response'))
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(), [])


    def test_historical_system_audit_is_immutable(self):
        operation = uid()
        self.db.execute(
            "INSERT INTO admin_operations(operation_id,telegram_admin_id,target_kind,target_id,target_label,action,fields) VALUES(?,12345,'system',?,'Background jobs','system_request','{}')",
            (uid(), operation),
        )
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'immutable admin operation'):
            self.db.execute("UPDATE admin_operations SET action='changed' WHERE target_id=?", (operation,))
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'immutable admin operation'):
            self.db.execute("DELETE FROM admin_operations WHERE target_id=?", (operation,))


if __name__ == '__main__':
    unittest.main()
