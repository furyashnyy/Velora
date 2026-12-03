"""Direct SQLite proof that every insert surface respects shop authorization policy."""
import sqlite3
import unittest

import sqlite_network_test as fixture
from sqlite_core_test import uid


class MerchantAuthorization(unittest.TestCase):
    legacy = False
    setUp = fixture.Network.setUp
    tearDown = fixture.Network.tearDown
    pair = fixture.Network.pair
    query = fixture.Network.query
    intent = fixture.Network.intent
    act = fixture.Network.act
    authorize = fixture.Network.authorize
    status = fixture.Network.status

    def estimated(self, terminal=None):
        payment = uid()
        self.db.execute(
            """INSERT INTO payment_intents (id,terminal_id,idem,amount,description,card_authorization)
               VALUES (?,?,?,2500,'Simulated authorization',1)""",
            (payment, terminal or self.t, uid()),
        )
        return payment

    def test_shop_projection_and_gate_only_on_new_estimated(self):
        shop = self.query('merchants', self.u)['items'][0]
        self.assertIs(shop['card_authorization_enabled'], True)
        self.assertIsNone(shop['authorization_amount_minor'])
        self.assertEqual(self.query('merchants', self.v)['items'], [])
        self.db.execute("INSERT INTO terminal_authorization_defaults VALUES (?,1500)", (self.t,))
        before = self.estimated()
        bps=self.db.execute('SELECT card_bps FROM payment_tariff_rates WHERE id=?',(before,)).fetchone()[0]
        self.db.execute(
            """INSERT INTO payment_actions
               (id,payment_id,action,actor,card_id,expected_amount,payment_method,fee_bps,fee_minor,issuer_hold_seconds)
               VALUES (?,?,'authorized',?,?,2500,'card',?,?,900)""",
            (uid(),before,self.v,self.card,bps,(2500*bps+5000)//10000),
        )
        self.db.execute(
            """INSERT INTO merchant_authorization_settings(merchant_id,enabled,amount_minor,version)
               VALUES (?,0,3200,1)""", (self.m,),
        )
        shop = self.query('merchants', self.u)['items'][0]
        self.assertIs(shop['card_authorization_enabled'], False)
        self.assertEqual(shop['authorization_amount_minor'], '3200')
        self.assertEqual(shop['terminals'][0]['authorization_amount_minor'], '1500')
        count = self.db.execute('SELECT count(*) FROM payment_intents').fetchone()[0]
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'merchant_card_authorization_disabled'):
            self.estimated()
        self.assertEqual(self.db.execute('SELECT count(*) FROM payment_intents').fetchone()[0], count)
        self.assertEqual(self.status(self.intent()), 'pending')
        self.db.execute(
            """INSERT INTO payment_actions (id,payment_id,action,actor,capture_amount)
               VALUES (?,?,'captured',?,2000)""", (uid(), before, self.u),
        )
        self.assertEqual(self.status(before), 'captured')
        self.db.execute("UPDATE merchant_authorization_settings SET enabled=1,version=2 WHERE merchant_id=?", (self.m,))
        self.assertEqual(self.status(self.estimated()), 'pending')

    def test_audit_entries_cannot_change(self):
        self.db.execute(
            """INSERT INTO merchant_authorization_events (merchant_id,version,actor,enabled,amount_minor)
               VALUES (?,1,?,0,3200)""", (self.m, self.u),
        )
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'immutable merchant authorization event'):
            self.db.execute("UPDATE merchant_authorization_events SET enabled=1 WHERE merchant_id=?", (self.m,))
        with self.assertRaisesRegex(sqlite3.IntegrityError, 'immutable merchant authorization event'):
            self.db.execute("DELETE FROM merchant_authorization_events WHERE merchant_id=?", (self.m,))


if __name__ == '__main__':
    unittest.main()
