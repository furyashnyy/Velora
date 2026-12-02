"""Schema upgrade and immutable synthetic-number boundary."""
import json
import pathlib
import sqlite3
import tempfile
import unittest

from sqlite_core_test import connect, register, uid
from sqlite_settlement_test import pair

CORE=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'

def luhn(number):
    return sum(int(d) if i%2==0 else 2*int(d)-9*(int(d)>4) for i,d in enumerate(number))%10

class CardTransfers(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.db=connect(pathlib.Path(self.tmp.name)/'upgrade.sqlite3')
        self.db.execute('PRAGMA foreign_keys=ON')
        paths=sorted((CORE/'migrations').glob('*.sql'))
        for p in paths:
            if p.name.startswith('0034_'):
                self.migrate=p
                break
            self.db.executescript(p.read_text())
        self.first,self.src=register(self.db,'alice',b'a'*32)
        self.second,self.dst=register(self.db,'bob',b'b'*32)

    def tearDown(self):
        self.db.close()
        self.tmp.cleanup()

    def issue(self, owner, account):
        cid=uid()
        self.db.execute("INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design) VALUES(?,?,?,?,'azure')",(cid,owner,account,uid()))
        return cid

    def test_existing_cards_are_backfilled_once_and_masked(self):
        existing=[self.issue(self.first,self.src),self.issue(self.second,self.dst)]
        self.db.executescript(self.migrate.read_text())
        cid=self.issue(self.first,self.src)
        rows=self.db.execute('SELECT card_id,number FROM virtual_card_numbers').fetchall()
        self.assertEqual({row[0] for row in rows}, {*existing,cid})
        self.assertEqual(len({row[1] for row in rows}),3)
        for _,n in rows:
            self.assertRegex(n,r'^0[0-9]{16}$')
            self.assertEqual(luhn(n),5)
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute("UPDATE virtual_card_numbers SET number=? WHERE card_id=?",('0'*16+'5',cid))
        cards=json.loads(self.db.execute((CORE/'queries/cards.sql').read_text(),(self.first,)).fetchone()[0])['items']
        self.assertTrue(all('number' not in row and len(row['last_four'])==4 for row in cards))
        raw=json.loads(self.db.execute((CORE/'queries/card_detail.sql').read_text(),(cid,self.first)).fetchone()[0])
        self.assertEqual(raw['card']['number'],dict(rows)[cid])
        self.assertIsNone(self.db.execute((CORE/'queries/card_detail.sql').read_text(),(cid,self.second)).fetchone())

    def test_receipt_requires_matching_actor_amount_and_balanced_batch(self):
        self.db.executescript(self.migrate.read_text())
        batch=uid()
        self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'transfer',?,?)",(batch,self.first,json.dumps([pair('velora',self.src,self.dst,123)])))
        sql='INSERT INTO card_transfer_receipts VALUES(?,?,?,?,?,?,?)'
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(sql,(batch,self.second,uid(),uid(),self.src,self.dst,123))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute(sql,(batch,self.first,uid(),uid(),self.src,self.dst,122))
        self.db.execute(sql,(batch,self.first,uid(),uid(),self.src,self.dst,123))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('DELETE FROM card_transfer_receipts WHERE id=?',(batch,))
