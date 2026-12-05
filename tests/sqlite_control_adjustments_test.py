"""Accounting and independence checks for manual virtual operations on disposable SQLite."""
import json
from pathlib import Path
import sqlite3
import tempfile
import threading
import unittest

from sqlite_core_test import connect, register, uid


class Adjustments(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.path=Path(self.tmp.name)/'adjustments.sqlite3'
        self.db=connect(self.path)
        self.db.execute('PRAGMA journal_mode=WAL')
        self.core=Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
        for p in sorted((self.core/'migrations').glob('*.sql')):
            self.db.executescript(p.read_text())
        self.initiator,self.src=register(self.db,'creator',b'a'*32)
        self.reviewer,self.dst=register(self.db,'checker',b'b'*32)
        self.customer,self.deposit=register(self.db,'customer',b'c'*32)

    def tearDown(self):
        self.db.close()
        self.tmp.cleanup()

    def balance(self,account):
        return self.db.execute('SELECT balance FROM account_balances WHERE id=?',(account,)).fetchone()[0]

    def outcome(self,proposal,*,approver=None,decision='approve',db=None):
        oid=uid()
        (db or self.db).execute('INSERT INTO control_adjustment_outcomes(id,proposal_id,approver,decision,reason) VALUES(?,?,?,?,?)',
           (oid,proposal,approver or self.reviewer,decision,'Independent fixture verification'))
        return oid

    def request(self,kind,amount,source=None,target=None,previous=None,actor=None):
        proposal=uid()
        self.db.execute('INSERT INTO control_adjustment_proposals(id,kind,proposer,source_id,target_id,release_of,amount_minor,reason) VALUES(?,?,?,?,?,?,?,?)',
            (proposal,kind,actor or self.initiator,source,target,previous,amount,'Fixture operation'))
        return proposal

    def test_credit_is_backed_debit_and_second_funding_reuse_the_same_fund(self):
        first=self.request('fund',25000,self.src)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_invalid_decision'):
            self.outcome(first,approver=self.initiator)
        self.assertEqual(self.balance(self.src),100000)
        self.outcome(first)
        self.assertEqual((self.balance(first),self.balance(self.src)),(25000,75000))
        extra=self.request('fund',1000,self.src)
        self.outcome(extra)
        fund=self.db.execute("SELECT account_id FROM control_adjustment_funds WHERE book='velora' AND currency='SIM:VLR'").fetchone()[0]
        self.assertEqual((first,self.balance(fund),self.balance(self.src)),(fund,26000,74000))
        credit=self.request('credit',20000,fund,self.deposit)
        settlement=self.outcome(credit)
        self.assertEqual((self.balance(fund),self.balance(self.deposit)),(6000,120000))
        self.assertEqual(self.db.execute("SELECT event_type FROM settlement_batches WHERE id=?",(settlement,)).fetchone()[0],'control_adjustment')
        debit=self.request('debit',10000,self.deposit,fund)
        self.outcome(debit)
        self.assertEqual((self.balance(fund),self.balance(self.deposit)),(16000,110000))
        too_big=self.request('credit',17000,fund,self.deposit)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'insufficient funds'):
            self.outcome(too_big)
        self.assertEqual(self.db.execute("SELECT status FROM control_adjustments_resource WHERE id=?",(too_big,)).fetchone()[0],'pending')
        self.assertEqual((self.balance(fund),self.balance(self.deposit)),(16000,110000))

    def test_operator_cannot_fund_from_another_deposit_or_use_unapproved_fund(self):
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_invalid'):
            self.request('fund',1000,self.deposit)
        fee_treasury='00000000-0000-4000-8000-000000000005'
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_invalid'):
            self.request('credit',1000,fee_treasury,self.deposit)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_invalid'):
            self.request('debit',1000,self.deposit,fee_treasury)

    def test_dual_transfer_reject_and_immutable_audit_rows(self):
        op=self.request('transfer',101,self.src,self.deposit)
        rejected=self.outcome(op,decision='reject')
        self.assertEqual((self.balance(self.src),self.balance(self.deposit)),(100000,100000))
        self.assertFalse(self.db.execute('SELECT 1 FROM settlement_batches WHERE id=?',(rejected,)).fetchone())
        with self.assertRaises(sqlite3.IntegrityError): self.outcome(op)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'immutable adjustment proposal'):
            self.db.execute('UPDATE control_adjustment_proposals SET amount_minor=1 WHERE id=?',(op,))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'immutable adjustment outcome'):
            self.db.execute('DELETE FROM control_adjustment_outcomes WHERE id=?',(rejected,))
        approved=self.request('transfer',101,self.src,self.deposit)
        self.outcome(approved)
        self.assertEqual((self.balance(self.src),self.balance(self.deposit)),(99899,100101))

    def test_concurrent_releases_restore_funds_once(self):
        hold=self.request('reserve',90000,self.deposit)
        self.outcome(hold)
        self.assertEqual((self.balance(self.deposit),self.balance(hold)),(10000,90000))
        snapshot=json.loads(self.db.execute((self.core/'queries/accounts_network.sql').read_text(),(self.customer,)).fetchone()[0])
        account=next(a for a in snapshot['accounts'] if a['id']==self.deposit)
        self.assertEqual((account['balance_minor'],account['reserved_minor'],account['manual_reserved_minor']),('10000','90000','90000'))
        pending=self.request('transfer',10001,self.deposit,self.dst)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'insufficient funds'):
            self.outcome(pending)
        p=self.request('release',90000,previous=hold)
        q=self.request('release',90000,previous=hold)
        barrier=threading.Barrier(2)
        results=[]
        def attempt(release):
            db=connect(self.path)
            try:
                barrier.wait(timeout=5)
                self.outcome(release,db=db)
                results.append('released')
            except sqlite3.IntegrityError as e:
                results.append(str(e))
            finally:
                db.close()
        threads=[threading.Thread(target=attempt,args=(x,)) for x in (p,q)]
        for t in threads:t.start()
        for t in threads:t.join(timeout=10)
        self.assertCountEqual(results,['released','adjustment_invalid_decision'])
        self.assertEqual((self.balance(self.deposit),self.balance(hold)),(100000,0))
        self.assertEqual(self.db.execute('SELECT count(*) FROM control_adjustment_releases WHERE reserve_proposal=?',(hold,)).fetchone()[0],1)
        self.assertFalse(self.db.execute('SELECT 1 FROM control_adjustment_active_reserves WHERE id=?',(hold,)).fetchone())

    def test_reserve_is_isolated_from_other_settlement_and_control_requires_plan(self):
        hold=self.request('reserve',1000,self.deposit)
        self.outcome(hold)
        eid=uid()
        pair=dict(id=eid,book='velora',currency='SIM:VLR',debit=hold,credit=self.deposit,amount=1)
        batch='INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,?,?,?)'
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_isolated_fund'):
            self.db.execute(batch,(eid,'transfer',self.customer,json.dumps([pair])))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_invalid_settlement'):
            self.db.execute(batch,(eid,'control_adjustment',self.customer,json.dumps([pair])))
        self.assertEqual((self.balance(self.deposit),self.balance(hold)),(99000,1000))


    def test_account_closure_after_proposal_blocks_approval_but_preserves_release(self):
        hold=self.request('reserve',1000,self.deposit)
        self.outcome(hold)
        p=self.request('transfer',101,self.src,self.deposit)
        self.db.execute("UPDATE users SET deletion_requested_at=unixepoch(),deletion_due_at=unixepoch()+604800 WHERE id=?",(self.customer,))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_account_closing'):
            self.outcome(p)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'adjustment_account_closing'):
            self.request('reserve',100,self.deposit)
        release=self.request('release',1000,previous=hold)
        self.outcome(release)
        self.assertEqual((self.balance(self.src),self.balance(self.deposit)),(100000,100000))
