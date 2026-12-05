"""A 0053 database keeps prior administrative restrictions when 0058 is installed."""
from pathlib import Path
import sqlite3
import unittest


MIGRATIONS = Path(__file__).resolve().parents[1] / "experiments/sqlite-core/migrations"


class RegistryUpgrade(unittest.TestCase):
    def test_import_of_legacy_locks_keeps_real_identities_and_guards(self):
        with sqlite3.connect(":memory:") as db:
            db.execute("PRAGMA foreign_keys=ON")
            for path in sorted(MIGRATIONS.glob("*.sql")):
                if int(path.name.split("_", 1)[0]) <= 53:
                    db.executescript(path.read_text())
            db.executescript("""
                INSERT INTO users(id,username,password_hash) VALUES
                  ('customer','legacycustomer','$argon2id$fixture'),
                  ('operator','newoperator','$argon2id$fixture');
                INSERT INTO accounts(id,book,currency,owner_id,kind)
                  VALUES('old-card-account','velora','SIM:VLR','customer','deposit');
                INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design,network,currency)
                  VALUES('old-card','customer','old-card-account','fixture-key','azure','velora','SIM:VLR');
                INSERT INTO admin_suspensions(user_id,telegram_admin_id,created_at)
                  VALUES('customer',123,1730000001);
                INSERT INTO admin_card_locks(card_id,telegram_admin_id,reason,created_at)
                  VALUES('old-card',123,'legacy fixture',1730000002);
            """)
            db.executescript("BEGIN;\n" + (MIGRATIONS / "0058_control_registry_holds.sql").read_text() + "\nCOMMIT;")
            self.assertEqual(db.execute("PRAGMA foreign_key_check").fetchall(), [])
            self.assertEqual(db.execute("PRAGMA legacy_alter_table").fetchone(), (0,))
            self.assertEqual(db.execute(
                "SELECT user_id,telegram_admin_id,created_at,actor_id FROM admin_suspensions"
            ).fetchall(), [("customer",123,1730000001,None)])
            self.assertEqual(db.execute(
                "SELECT card_id,telegram_admin_id,reason,created_at,actor_id FROM admin_card_locks"
            ).fetchall(), [("old-card",123,"legacy fixture",1730000002,None)])
            with self.assertRaisesRegex(sqlite3.IntegrityError, "admin_suspended"):
                db.execute("INSERT INTO sessions VALUES(randomblob(32),'customer',unixepoch()+900)")
            self.assertEqual(db.execute(
                "SELECT count(*) FROM payment_eligible_cards WHERE id='old-card'").fetchone(), (0,))
            db.execute("DELETE FROM admin_suspensions WHERE user_id='customer'")
            db.execute("DELETE FROM admin_card_locks WHERE card_id='old-card'")
            self.assertEqual(db.execute(
                "SELECT count(*) FROM payment_eligible_cards WHERE id='old-card'").fetchone(), (1,))
            db.execute("INSERT INTO admin_card_locks(card_id,actor_id,reason) VALUES('old-card','operator','admin action')")
            self.assertEqual(db.execute(
                "SELECT count(*) FROM payment_eligible_cards WHERE id='old-card'").fetchone(), (0,))
            db.execute("INSERT INTO admin_suspensions(user_id,actor_id) VALUES('customer','operator')")
            with self.assertRaisesRegex(sqlite3.IntegrityError, "admin_suspended"):
                db.execute("INSERT INTO sessions VALUES(randomblob(32),'customer',unixepoch()+900)")
            with self.assertRaises(sqlite3.IntegrityError):
                db.execute("INSERT INTO admin_suspensions(user_id,actor_id,telegram_admin_id) VALUES('operator','operator',123)")


if __name__ == "__main__":
    unittest.main()
