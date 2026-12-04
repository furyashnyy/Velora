"""SQLite multi-book settlement invariants, not live Rust/HTTP execution."""
import json,pathlib,sqlite3,tempfile,unittest,concurrent.futures,sys
from sqlite_core_test import connect,register,transfer,uid
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
ASSET='00000000-0000-4000-8000-000000000003';LIAB='00000000-0000-4000-8000-000000000002'
def pair(book,src,dst,n,currency='SIM:VLR'):return dict(id=uid(),book=book,currency=currency,debit=src,credit=dst,amount=n)
class Settlement(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'db';self.db=connect(self.path);self.db.execute('PRAGMA journal_mode=WAL')
    for p in sorted((ROOT/'migrations').glob('*.sql')):self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32)
    self.ba,self.bl,self.d=uid(),uid(),uid();self.db.execute("INSERT INTO institutions VALUES('test-bank','Fixture bank','commercial_bank','SIM:VLR')");self.db.execute("INSERT INTO institution_licenses VALUES('test-bank','deposit','active')")
    self.db.execute("INSERT INTO accounts VALUES(?,'test-bank','SIM:VLR',NULL,'reserve_asset')",(self.ba,));self.db.execute("INSERT INTO accounts VALUES(?,'cb-vlr','SIM:VLR',NULL,'reserve_liability')",(self.bl,));self.db.execute("INSERT INTO accounts VALUES(?,'test-bank','SIM:VLR',?,'deposit')",(self.d,self.v));self.db.execute("INSERT INTO bank_reserve_accounts VALUES('test-bank',?,?,NULL)",(self.ba,self.bl))
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def pairs(self,n):return [pair('velora',self.a,ASSET,n),pair('cb-vlr',LIAB,self.bl,n),pair('test-bank',self.ba,self.d,n)]
 def bal(self,a):return self.db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0]
 def batch(self,pairs,db=None):
    db=db or self.db;i=uid();db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'rtgs',?,?)",(i,self.u,json.dumps(pairs)));return i
 def settle(self,pairs,n):
    self.db.execute('BEGIN IMMEDIATE')
    try:
     i=self.batch(pairs);self.db.execute('INSERT INTO rtgs_transfers(id,actor,idem,from_id,to_id,amount) VALUES(?,?,?,?,?,?)',(i,self.u,uid(),self.a,self.d,n));self.db.execute("INSERT INTO outbox(id,event_type,payload) VALUES(?,'rtgs_settled','{}')",(i,));self.db.execute('COMMIT');return i
    except BaseException:self.db.execute('ROLLBACK');raise
 def test_rtgs_three_books(self):
    i=self.settle(self.pairs(12345),12345);self.assertEqual((self.bal(self.a),self.bal(self.d)),(87655,12345));self.assertEqual((self.bal(self.ba),self.bal(self.bl)),(-12345,12345));self.assertEqual((self.bal(ASSET),self.bal(LIAB)),(-10_000_000_000+12345,10_000_000_000-12345));self.assertEqual(self.db.execute('SELECT count(*) FROM journal WHERE correlation=?',(i,)).fetchone()[0],3);self.assertEqual(self.db.execute('SELECT journal_id FROM postings GROUP BY journal_id,book,currency HAVING sum(amount)<>0 OR count(*)<>2').fetchall(),[])
 def test_partial_batch_fails(self):
    with self.assertRaises(sqlite3.IntegrityError):self.batch(self.pairs(12345)[:2]);self.assertEqual(self.bal(self.a),100000)
 def test_insufficient_balance(self):
    with self.assertRaises(sqlite3.IntegrityError):self.batch(self.pairs(100001));self.assertEqual(self.bal(self.d),0)
 def test_invalid_book(self):
    p=self.pairs(123);p[0]['book']='test-bank'
    with self.assertRaises(sqlite3.IntegrityError):self.batch(p)
 def test_invalid_currency(self):
    p=self.pairs(123);p[1]['currency']='SIM:NVA'
    with self.assertRaises(sqlite3.IntegrityError):self.batch(p)
 def test_non_integer(self):
    for n in (0,-1,1.1,'1',1000000000000001):
     with self.assertRaises(sqlite3.IntegrityError):self.batch(self.pairs(n))
 def test_duplicate_journal(self):
    p=self.pairs(123);p[1]['id']=p[0]['id']
    with self.assertRaises(sqlite3.IntegrityError):self.batch(p)
 def test_legacy_journal_collision(self):
    p=self.pairs(123);p[0]['id']=self.db.execute('SELECT id FROM ledger_pairs LIMIT 1').fetchone()[0]
    with self.assertRaises(sqlite3.IntegrityError):self.batch(p)
 def test_no_mutation(self):
    i=self.settle(self.pairs(123),123)
    for stmt in ('DELETE FROM settlement_batches WHERE id=?',"UPDATE settlement_batches SET pairs='[]' WHERE id=?",'DELETE FROM rtgs_transfers WHERE id=?'):
     with self.assertRaises(sqlite3.IntegrityError):self.db.execute(stmt,(i,))
 def test_legacy_transfer_sees_batch_balance(self):
    self.settle(self.pairs(80000),80000)
    with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,b'a'*32,uid(),self.a,self.b,20001)
    transfer(self.db,b'a'*32,uid(),self.a,self.b,20000);self.assertEqual(self.bal(self.a),0)
 def test_notes_and_history(self):
    p=self.pairs(12345);self.settle(p,12345);self.db.execute('INSERT INTO personal_posting_notes(user_id,journal_id,account_id,category,note) VALUES(?,?,?,?,?)',(self.u,p[0]['id'],self.a,'rtgs','test'));self.assertEqual(self.db.execute('SELECT count(*) FROM personal_posting_notes').fetchone()[0],1)
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('INSERT INTO personal_posting_notes(user_id,journal_id,account_id,category,note) VALUES(?,?,?,?,?)',(self.v,p[0]['id'],self.a,'rtgs','bad'))
    q=(ROOT/'queries/history.sql').read_text();self.assertIn('rtgs',[x['type'] for x in json.loads(self.db.execute(q,(self.u,None,None,None,101)).fetchone()[0])['items']])
 def test_concurrent_spend(self):
    def run(_):
     db=connect(self.path)
     try:self.batch(self.pairs(75000),db);return True
     except sqlite3.IntegrityError:return False
     finally:db.close()
    with concurrent.futures.ThreadPoolExecutor(2) as ex:self.assertEqual(sorted(ex.map(run,range(2))),[False,True]);self.assertEqual(self.bal(self.a),25000)
 def test_migration_with_existing_notes(self):
    db=connect(pathlib.Path(self.tmp.name)/'upgrade');
    try:
     for p in sorted((ROOT/'migrations').glob('*.sql'))[:5]:db.executescript(p.read_text())
     u,a=register(db,'charlie',b'c'*32);j=db.execute('SELECT journal_id FROM grants WHERE user_id=?',(u,)).fetchone()[0];db.execute('INSERT INTO personal_posting_notes(user_id,journal_id,account_id,category,note) VALUES(?,?,?,?,?)',(u,j,a,'grant','before'));db.executescript((ROOT/'migrations/0006_settlement.sql').read_text());self.assertEqual(db.execute('SELECT note FROM personal_posting_notes').fetchone()[0],'before');self.assertEqual(db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0],100000);self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
    finally:db.close()
if __name__=='__main__':unittest.main(verbosity=2)
