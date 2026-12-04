"""Exact keyset ordering and scope on the production history SQL; synthetic postings only."""
import json
from pathlib import Path
import sqlite3
import unittest

QUERIES = Path(__file__).resolve().parents[1] / 'experiments/sqlite-core/queries'


class HistoryPages(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.db.executescript('''
            CREATE TABLE owned_postings(user_id,journal_id,account_id,bank,event_type,currency,amount,created_at,correlation);
            CREATE TABLE card_transfer_receipts(id,from_id,to_id);
            CREATE TABLE control_payment_returns(id,payment_id);
            CREATE TABLE payment_intents(id,buyer,card_id);
            CREATE TABLE virtual_cards(id,account_id);
            CREATE TABLE payment_actions(payment_id,action,payment_method);
        ''')
        for identity in ('alice','bob'):
            for journal in range(60):
                for account in range(2):
                    self.db.execute('INSERT INTO owned_postings VALUES (?,?,?,?,?,?,?,?,?)',
                        (identity, f'{journal:04}', f'{account:04}', 'velora', 'transfer',
                         'SIM:VLR', journal+account, 1750000000, 'legacy'))

    def test_exact_keyset_with_same_second_and_same_journal(self):
        for file, page_size, journal_key in (('history.sql',100,'id'),('mini_history.sql',50,'journal_id')):
            with self.subTest(file=file):
                sql = (QUERIES / file).read_text()
                now = 1750000000
                # Every pair can share a timestamp; the journal+account tie-breakers matter.
                expected = sorted(((now, f'{j:04}', f'{a:04}') for j in range(60) for a in range(2)),reverse=True)
                def get(before=(None,None,None)):
                    rows = json.loads(self.db.execute(sql,('alice',*before,page_size+1)).fetchone()[0])['items']
                    return [(r['_cursor_epoch'],r[journal_key],r['account_id']) for r in rows]
                got=[]
                after=(None,None,None)
                while True:
                    page=get(after)
                    got.extend(page[:page_size])
                    if len(page)<=page_size:break
                    after=page[page_size-1]
                    self.assertTrue(all(x<after for x in get(after)))
                self.assertEqual(got,expected)


if __name__ == '__main__':
    unittest.main()
