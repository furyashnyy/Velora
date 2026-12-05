"""The merchant query executes the production SQL against real SQLite network fixtures."""
import time
import unittest
import sqlite_network_test as fixture


class MerchantQuery(unittest.TestCase):
    legacy = False
    setUp = fixture.Network.setUp
    tearDown = fixture.Network.tearDown
    pair = fixture.Network.pair
    query = fixture.Network.query
    terminal = fixture.Network.terminal
    intent = fixture.Network.intent
    act = fixture.Network.act
    authorize = fixture.Network.authorize

    def merchant_payments(self, user=None, terminal=None, status=None, search=None, before=None, limit=20, summary=True):
        return self.query('merchant_payments', user or self.u, terminal, status, search,
                          before[0] if before else None, before[1] if before else None,
                          limit + 1, int(summary))

    def test_summary_and_owner_scope(self):
        captured, held = self.intent(5000), self.intent(7000)
        self.authorize(captured, 5000)
        self.act(captured, 'captured', self.u)
        self.authorize(held, 7000)
        page = self.merchant_payments()
        self.assertEqual(page['summary'], {'captured_minor': '5000', 'authorized_minor': '7000'})
        self.assertEqual({row['id'] for row in page['items']}, {captured, held})
        outsider = self.merchant_payments(user=self.v, terminal=self.t)
        self.assertEqual(outsider['items'], [])
        self.assertEqual(outsider['summary'], {'captured_minor': '0', 'authorized_minor': '0'})
        self.act(captured, 'refunded', self.u)
        self.assertEqual(self.merchant_payments()['summary']['captured_minor'], '0')

    def test_expired_orders_and_filtering(self):
        old = self.intent(created=int(time.time()) - 901)
        active = self.intent(7000)
        other_terminal = self.terminal()
        other = self.intent(6000, terminal=other_terminal)
        got = self.merchant_payments(terminal=self.t, status='expired', search='purchase')
        self.assertEqual([row['id'] for row in got['items']], [old])
        got = self.merchant_payments(status='pending', search=active.upper()[:8])
        self.assertEqual([row['id'] for row in got['items']], [active])
        got = self.merchant_payments(terminal=other_terminal, summary=False)
        self.assertEqual([row['id'] for row in got['items']], [other])
        self.assertIsNone(got['summary'])

    def test_keyset_same_timestamp(self):
        current = int(time.time())
        ids = sorted((self.intent(created=current) for _ in range(5)), reverse=True)
        page = self.merchant_payments(limit=2)['items']
        self.assertEqual([row['id'] for row in page], ids[:3])
        last = page[1]
        next_page = self.merchant_payments(before=(last['created_epoch'], last['id']), limit=2)['items']
        self.assertEqual([row['id'] for row in next_page], ids[2:])


if __name__ == '__main__':
    unittest.main()
