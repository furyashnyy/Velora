"""Equity redemption and final license closure on a disposable migrated SQLite."""
import json
from pathlib import Path
import sqlite3
import unittest


MIGRATIONS = Path(__file__).resolve().parents[1] / "experiments/sqlite-core/migrations"
CURRENCY = "SIM:VLR"
SOURCE = "founder-acc"
BANK = "bank-founding-app"
OLD_ASSET = "00000000-0000-4000-8000-000000000003"
OLD_LIABILITY = "00000000-0000-4000-8000-000000000002"


class BankLiquidationTest(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(":memory:")
        self.addCleanup(self.db.close)
        self.db.execute("PRAGMA foreign_keys=ON")
        self.db.execute("PRAGMA recursive_triggers=ON")
        for path in sorted(MIGRATIONS.glob("*.sql")):
            self.db.executescript(path.read_text())
        self.db.executescript("""
          INSERT INTO users(id,username,password_hash) VALUES
            ('founder','testfounder','$argon2id$fixture'),('a','regulatora','$argon2id$fixture'),
            ('b','regulatorb','$argon2id$fixture'),('customer','testcustomer','$argon2id$fixture');
          INSERT INTO regulator_members(user_id) VALUES('founder'),('a'),('b');
          UPDATE settings SET value=100000000 WHERE key='starter_grant_minor';
          INSERT INTO accounts(id,book,currency,kind,owner_id)
             VALUES('founder-acc','velora','SIM:VLR','deposit','founder');
          INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,actor,debit,credit,amount)
             VALUES('test-grant','velora','SIM:VLR','grant','test-grant','founder',
             '00000000-0000-4000-8000-000000000004','founder-acc',100000000);
          INSERT INTO accounts(id,book,currency,kind) VALUES
             ('founder-capital','velora','SIM:VLR','fund'),('founder-collateral','velora','SIM:VLR','fund');
          INSERT INTO bank_applications(id,founder,name,name_key,idem,tariff_version,fee,capital,collateral,source,capital_account,collateral_account)
             VALUES('founding-app','founder','Registry Bank','registry bank','app-key',1,1000000,10000000,1000000,
             'founder-acc','founder-capital','founder-collateral');
          INSERT INTO bank_decisions(application_id,reviewer,decision,reason)
             VALUES('founding-app','a','approve','Original approved funding');
        """)

    def proposer(self, who="a", bank=BANK):
        return self.db.execute(
            "INSERT INTO control_bank_liquidation_requests(id,bank_id,requester,reason) VALUES('wind-down',?,?, 'Bank winding down')",
            (bank, who))

    def approval(self, who="b"):
        return self.db.execute("""
          INSERT INTO control_bank_liquidation_decisions(request_id,reviewer,decision,reason)
          VALUES('wind-down',?,'approve','Independent regulator confirmed')
        """, (who,))

    def amount(self, account):
        return self.db.execute("SELECT balance FROM account_balances WHERE id=?", (account,)).fetchone()[0]

    def move(self, amount, from_founder):
        direction = "in" if from_founder else "out"
        src, a_asset, a_liab, dst, b_asset, b_liab, a_book, b_book = (
            (SOURCE, OLD_ASSET, OLD_LIABILITY, "cust-acc", BANK+"-asset", BANK+"-liability", "velora", BANK)
            if from_founder else
            ("cust-acc", BANK+"-asset", BANK+"-liability", SOURCE, OLD_ASSET, OLD_LIABILITY, BANK, "velora")
        )
        legs = [
            (a_book, src, a_asset),
            ("cb-vlr", a_liab, b_liab),
            (b_book, b_asset, dst),
        ]
        rows = [dict(id=f"test-{direction}-{i}", book=book, debit=debit, credit=credit,
                     amount=amount, currency=CURRENCY) for i, (book,debit,credit) in enumerate(legs)]
        self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'rtgs','founder',?)",
                        ("test-"+direction,json.dumps(rows)))

    def test_refusal_until_money_and_active_cards_are_drained_and_history_remains(self):
        self.db.execute("INSERT INTO accounts VALUES('cust-acc',?,'SIM:VLR','customer','deposit')", (BANK,))
        self.proposer()
        self.move(29, True)
        with self.assertRaisesRegex(sqlite3.IntegrityError, "liquidation unavailable"):
            self.approval()
        self.assertEqual(self.amount("cust-acc"),29)
        self.assertEqual(self.db.execute("SELECT count(*) FROM control_bank_liquidation_decisions").fetchone()[0],0)
        self.assertEqual(self.db.execute("SELECT status FROM institution_licenses WHERE institution_id=?", (BANK,)).fetchone()[0],"active")
        self.move(29,False)
        self.db.execute("""
         INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design,network,currency)
         VALUES('customer-card','customer','cust-acc','fixture-card','azure','velora','SIM:VLR')
        """)
        with self.assertRaisesRegex(sqlite3.IntegrityError, "liquidation unavailable"):
            self.approval()
        self.db.execute("UPDATE virtual_cards SET status='closed',version=version+1 WHERE id='customer-card'")

        prior = self.db.execute("SELECT * FROM settlement_batches ORDER BY id").fetchall()
        before = self.amount(SOURCE)
        with self.assertRaisesRegex(sqlite3.IntegrityError, "independent regulator"):
            self.approval("a")
        with self.assertRaisesRegex(sqlite3.IntegrityError, "independent regulator"):
            self.approval("founder")
        self.approval()
        self.assertEqual(self.amount(SOURCE),before+11000000)
        for account in [BANK+"-asset",BANK+"-equity",BANK+"-liability","founder-collateral","founder-capital","cust-acc"]:
            self.assertEqual(self.amount(account),0,account)
        self.assertEqual(self.db.execute("SELECT status FROM institution_licenses WHERE institution_id=?", (BANK,)).fetchone()[0],"revoked")
        self.assertEqual(self.db.execute("SELECT id FROM virtual_cards WHERE id='customer-card'").fetchone(),("customer-card",))
        self.assertEqual(prior,self.db.execute("SELECT * FROM settlement_batches WHERE id!='wind-down' ORDER BY id").fetchall())
        self.assertEqual(self.db.execute("SELECT count(*) FROM journal WHERE correlation='wind-down'").fetchone()[0],4)
        self.assertEqual(self.db.execute("PRAGMA foreign_key_check").fetchall(), [])
        with self.assertRaisesRegex(sqlite3.IntegrityError, "bank liquidated"):
            self.db.execute("UPDATE institution_licenses SET status='active' WHERE institution_id=?", (BANK,))
        with self.assertRaisesRegex(sqlite3.IntegrityError, "bank liquidated"):
            self.db.execute("INSERT INTO accounts VALUES('new-deposit',?,'SIM:VLR','founder','deposit')", (BANK,))
        with self.assertRaisesRegex(sqlite3.IntegrityError, "bank liquidated"):
            self.db.execute("""
              INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES('new-move','rtgs','a',
                json_array(json_object('id','new-pair','book','cb-vlr','currency','SIM:VLR',
                  'debit',?,'credit',?,'amount',1)))
            """,(OLD_LIABILITY,BANK+"-liability"))
        with self.assertRaises(sqlite3.IntegrityError):
            self.approval()

    def test_platform_and_founder_cannot_request(self):
        for who, bank in [("a","velora"),("founder",BANK),("customer",BANK)]:
            with self.assertRaisesRegex(sqlite3.IntegrityError,"unavailable or unauthorized"):
                self.proposer(who,bank)
        self.assertEqual(self.db.execute("SELECT count(*) FROM control_bank_liquidation_requests").fetchone()[0],0)


if __name__ == "__main__":
    unittest.main()
