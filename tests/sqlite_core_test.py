"""Live SQLite engine tests, not Rust or HTTP integration tests."""
import concurrent.futures
import pathlib
import sqlite3
import tempfile
import unittest
import uuid

SCHEMA = (pathlib.Path(__file__).resolve().parents[1] / 'experiments/sqlite-core/migrations/0001_core.sql').read_text()
FUND = '00000000-0000-4000-8000-000000000004'

def connect(path):
    db = sqlite3.connect(path, timeout=5, isolation_level=None)
    db.execute('PRAGMA foreign_keys=ON')
    db.execute('PRAGMA recursive_triggers=ON')
    return db

def uid(): return str(uuid.uuid4())

def register(db, name, token):
    u,a,j=uid(),uid(),uid()
    db.execute('BEGIN IMMEDIATE')
    try:
        db.execute('INSERT INTO users(id,username,password_hash) VALUES(?,?,?)',(u,name,'$argon2id$fixture'))
        db.execute("INSERT INTO accounts VALUES(?,'velora','SIM:VLR',?,'deposit')",(a,u))
        db.execute("INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,actor,debit,credit,amount) VALUES(?,'velora','SIM:VLR','grant',?,?,?,?,100000)",(j,j,u,FUND,a))
        db.execute('INSERT INTO grants VALUES(?,?)',(u,j))
        db.execute("INSERT INTO outbox(id,event_type,payload) VALUES(?,'grant',json_object('user_id',?,'journal_id',?))",(j,u,j))
        db.execute('INSERT INTO sessions VALUES(?,?,unixepoch()+3600)',(token,u))
        db.execute('COMMIT')
    except BaseException:
        db.execute('ROLLBACK');raise
    return u,a

def transfer(db, token, key, src, dst, amount):
    db.execute('BEGIN IMMEDIATE')
    try:
        actor=db.execute('SELECT user_id FROM sessions WHERE token_hash=? AND expires_at>unixepoch()',(token,)).fetchone()
        if actor is None: raise ValueError('unauthorized')
        actor=actor[0]
        prior=db.execute('SELECT id,from_id,to_id,amount FROM transfers WHERE actor=? AND idempotency_key=?',(actor,key)).fetchone()
        if prior:
            if prior[1:]!=(src,dst,amount): raise ValueError('idempotency conflict')
            db.execute('COMMIT');return prior[0],True
        tid,j=uid(),uid()
        db.execute("INSERT INTO ledger_pairs(id,book,currency,event_type,correlation,actor,debit,credit,amount) VALUES(?,'velora','SIM:VLR','transfer',?,?,?,?,?)",(j,tid,actor,src,dst,amount))
        db.execute('INSERT INTO transfers VALUES(?,?,?,?,?,?,?)',(tid,actor,key,src,dst,amount,j))
        db.execute("INSERT INTO outbox(id,event_type,payload) VALUES(?,'transfer',json_object('transfer_id',?,'journal_id',?))",(j,tid,j))
        db.execute('COMMIT');return tid,False
    except BaseException:
        db.execute('ROLLBACK');raise

class SQLiteCore(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'test.sqlite3';self.db=connect(self.path)
        self.db.execute('PRAGMA journal_mode=WAL');self.db.executescript(SCHEMA)
        self.ta=b'a'*32;self.tb=b'b'*32
        self.u,self.a=register(self.db,'alice',self.ta);self.v,self.b=register(self.db,'bob',self.tb)
    def tearDown(self): self.db.close();self.tmp.cleanup()
    def balance(self,a):return self.db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0]
    def test_seed(self): self.assertEqual(self.balance(FUND),10_000_000_000-200_000)
    def test_grant(self): self.assertEqual(self.balance(self.a),100000);self.assertEqual(self.db.execute('SELECT count(*) FROM grants').fetchone()[0],2)
    def test_duplicate_user(self):
        with self.assertRaises(sqlite3.IntegrityError):register(self.db,'alice',b'c'*32)
        self.assertEqual(self.db.execute('SELECT count(*) FROM users').fetchone()[0],2)
    def test_atomic_registration_rollback(self):
        with self.assertRaises(sqlite3.IntegrityError):register(self.db,'charlie',self.ta)
        self.assertEqual(self.db.execute('SELECT count(*) FROM users').fetchone()[0],2);self.test_seed()
    def test_transfer(self):
        transfer(self.db,self.ta,uid(),self.a,self.b,12345);self.assertEqual((self.balance(self.a),self.balance(self.b)),(87655,112345))
    def test_idempotency(self):
        k=uid();first=transfer(self.db,self.ta,k,self.a,self.b,12345);self.assertEqual(transfer(self.db,self.ta,k,self.a,self.b,12345),(first[0],True));self.assertEqual(self.balance(self.a),87655)
        with self.assertRaises(ValueError):transfer(self.db,self.ta,k,self.a,self.b,12346)
    def test_invalid_amounts(self):
        for n in (0,-1,1000000000001,1.25):
            with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.a,self.b,n)
        self.assertEqual(self.balance(self.a),100000)
    def test_insufficient(self):
        with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.a,self.b,100001)
    def test_other_account(self):
        with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.b,self.a,1)
    def test_same_account(self):
        with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.a,self.a,1)
    def test_unknown_account(self):
        with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.a,uid(),1)
    def test_cross_currency(self):
        other=uid();self.db.execute("INSERT INTO accounts VALUES(?,'velora','SIM:NVA',?,'deposit')",(other,self.v))
        with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.a,other,1)
    def test_revoked_license(self):
        self.db.execute("UPDATE institution_licenses SET status='suspended'")
        with self.assertRaises(sqlite3.IntegrityError):transfer(self.db,self.ta,uid(),self.a,self.b,1)
    def test_expired_session(self):
        self.db.execute('UPDATE sessions SET expires_at=0 WHERE token_hash=?',(self.ta,))
        with self.assertRaises(ValueError):transfer(self.db,self.ta,uid(),self.a,self.b,1)
    def test_revoked_session(self):
        self.db.execute('DELETE FROM sessions WHERE token_hash=?',(self.ta,))
        with self.assertRaises(ValueError):transfer(self.db,self.ta,uid(),self.a,self.b,1)
    def test_immutable(self):
        for stmt in ('UPDATE ledger_pairs SET amount=1','DELETE FROM ledger_pairs','DELETE FROM accounts','UPDATE accounts SET owner_id=NULL'):
            with self.assertRaises(sqlite3.IntegrityError):self.db.execute(stmt)
    def test_balanced(self):
        self.test_transfer();self.assertEqual(self.db.execute('SELECT journal_id FROM postings GROUP BY journal_id HAVING sum(amount)<>0 OR count(*)<>2').fetchall(),[])
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[]);self.assertEqual(self.db.execute('PRAGMA integrity_check').fetchone()[0],'ok')
    def test_concurrent_spend(self):
        def spend(_):
            db=connect(self.path)
            try:return transfer(db,self.ta,uid(),self.a,self.b,75000)
            except sqlite3.IntegrityError:return None
            finally:db.close()
        with concurrent.futures.ThreadPoolExecutor(2) as pool:results=list(pool.map(spend,range(2)))
        self.assertEqual(sum(r is not None for r in results),1);self.assertEqual((self.balance(self.a),self.balance(self.b)),(25000,175000))
    def test_concurrent_replay(self):
        k=uid()
        def spend(_):
            db=connect(self.path)
            try:return transfer(db,self.ta,k,self.a,self.b,75000)
            finally:db.close()
        with concurrent.futures.ThreadPoolExecutor(2) as pool:r=list(pool.map(spend,range(2)))
        self.assertEqual(r[0][0],r[1][0]);self.assertEqual(sum(x[1] for x in r),1);self.assertEqual(self.balance(self.a),25000)
    def test_reopen(self):
        self.test_transfer();self.db.close();self.db=connect(self.path);self.assertEqual(self.balance(self.a),87655)
    def test_outbox(self):
        self.test_transfer();self.assertEqual(self.db.execute('SELECT count(*) FROM outbox').fetchone()[0],3)

if __name__=='__main__':unittest.main(verbosity=2)
