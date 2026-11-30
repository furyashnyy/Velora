"""Live schema/SQL tests; Rust functions are separately covered by Cargo tests."""
import concurrent.futures,json,pathlib,sqlite3,tempfile,unittest
from sqlite_core_test import connect,register,transfer,uid
from sqlite_settlement_test import pair
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
TREASURY='00000000-0000-4000-8000-000000000005'
class Business(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'db';self.db=connect(self.path);self.db.execute('PRAGMA journal_mode=WAL')
    for p in sorted((ROOT/'migrations').glob('*.sql')):self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32);self.w,self.c=register(self.db,'charlie',b'c'*32)
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def bal(self,a):return self.db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0]
 def query(self,name,*args):
    r=self.db.execute((ROOT/'queries'/name).read_text(),args).fetchone();return None if r is None else json.loads(r[0])
 def fund(self):
    transfer(self.db,b'b'*32,uid(),self.b,self.a,100000);transfer(self.db,b'c'*32,uid(),self.c,self.a,100000)
 def form(self,name='Test Company',version=1,fee=50000,capital=200000):
    cid,a,k=uid(),uid(),uid();self.db.execute('BEGIN IMMEDIATE')
    try:
     self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')",(a,));self.db.execute('INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,?,?,?)',(cid,self.u,name,name.lower(),a,k,version,fee,capital));self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_formation',?,?)",(cid,self.u,json.dumps([pair('velora',self.a,TREASURY,fee),pair('velora',self.a,a,capital)])));self.db.execute('COMMIT');return cid,a
    except BaseException:self.db.execute('ROLLBACK');raise
 def move(self,cid,ca,actor,p,n,direction):
    mid=uid();self.db.execute('BEGIN IMMEDIATE')
    try:
     src,dst=(p,ca) if direction=='contribution' else (ca,p);self.db.execute('INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,?,?,?)',(mid,'company_'+direction,actor,json.dumps([pair('velora',src,dst,n)])));self.db.execute('INSERT INTO company_movements(id,company_id,actor,idem,direction,counterparty,amount) VALUES(?,?,?,?,?,?,?)',(mid,cid,actor,uid(),direction,p,n));self.db.execute('COMMIT');return mid
    except BaseException:self.db.execute('ROLLBACK');raise
 def issue(self,owner=None,account=None,key=None,design='azure'):
    cid=uid();self.db.execute('INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design) VALUES(?,?,?,?,?)',(cid,owner or self.u,account or self.a,key or uid(),design));return cid
 def change(self,c,status,version):self.db.execute('UPDATE virtual_cards SET status=?,version=? WHERE id=?',(status,version,c))
 def request(self,n=12345,source=None,created=None):
    r=uid();self.db.execute("INSERT INTO money_requests(id,requester,payer,source,destination,amount,note,created_at,expires_at) VALUES(?,?,?,?,?,?,?,COALESCE(?,unixepoch()),COALESCE(?,unixepoch())+604800)",(r,self.u,self.v,source or self.b,self.a,n,'test',created,created));return r
 def pay(self,r,db=None,actor=None,n=12345):
    db=db or self.db;db.execute('BEGIN IMMEDIATE')
    try:
     db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'money_request',?,?)",(r,actor or self.v,json.dumps([pair('velora',self.b,self.a,n)])));db.execute("UPDATE money_requests SET status='paid',closed_at=unixepoch() WHERE id=?",(r,));db.execute('COMMIT')
    except BaseException:db.execute('ROLLBACK');raise
 def test_formation_real_tariff_and_balances(self):
    self.fund();cid,a=self.form();self.assertEqual((self.bal(self.a),self.bal(a),self.bal(TREASURY)),(50000,200000,50000));self.assertEqual(set(x[0] for x in self.db.execute('SELECT event_type FROM journal WHERE correlation=?',(cid,))),{'company_fee','company_capital'});self.assertEqual(self.query('companies.sql',self.u)['items'][0]['balance_minor'],'200000')
 def test_formation_insufficient_rollback(self):
    before=self.db.execute('SELECT count(*) FROM accounts').fetchone()[0]
    with self.assertRaises(sqlite3.IntegrityError):self.form()
    self.assertEqual(self.db.execute('SELECT count(*) FROM accounts').fetchone()[0],before);self.assertEqual(self.bal(self.a),100000);self.assertEqual(self.bal(TREASURY),0)
 def test_formation_version(self):
    self.fund()
    with self.assertRaises(sqlite3.IntegrityError):self.form(version=2)
 def test_formation_fee_tamper(self):
    self.fund()
    with self.assertRaises(sqlite3.IntegrityError):self.form(fee=1)
 def test_formation_wrong_pair(self):
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_formation',?,?)",(uid(),self.u,json.dumps([pair('velora',self.a,self.b,1)])))
 def test_company_private(self):
    self.fund();cid,a=self.form();self.assertEqual(self.query('companies.sql',self.v)['items'],[]);self.assertEqual(self.query('company_history.sql',self.v,cid)['items'],[])
 def test_company_contribution_and_payment(self):
    self.fund();cid,a=self.form();self.move(cid,a,self.u,self.a,5000,'contribution');self.move(cid,a,self.u,self.b,10000,'payment');self.assertEqual((self.bal(a),self.bal(self.a),self.bal(self.b)),(195000,45000,10000));self.assertEqual(len(self.query('company_history.sql',self.u,cid)['items']),2)
 def test_company_foreign_founder(self):
    self.fund();cid,a=self.form()
    with self.assertRaises(sqlite3.IntegrityError):self.move(cid,a,self.v,self.b,1,'payment')
    self.assertEqual(self.bal(a),200000)
 def test_company_foreign_contribution(self):
    self.fund();cid,a=self.form();self.move(cid,a,self.u,self.b,10000,'payment')
    with self.assertRaises(sqlite3.IntegrityError):self.move(cid,a,self.u,self.b,1,'contribution')
    self.assertEqual(self.bal(self.b),10000)
 def test_company_immutable(self):
    self.fund();cid,a=self.form();m=self.move(cid,a,self.u,self.b,100,'payment')
    for sql,arg in [('DELETE FROM companies WHERE id=?',cid),('UPDATE company_movements SET amount=1 WHERE id=?',m)]:
     with self.assertRaises(sqlite3.IntegrityError):self.db.execute(sql,(arg,))
 def test_card_issue_and_private_read(self):
    c=self.issue();v=self.query('cards.sql',self.u)['items'][0];self.assertEqual(v['identifier'],'SIMCARD-VELORA-'+c);self.assertEqual(v['status'],'active');self.assertEqual(self.query('cards.sql',self.v)['items'],[]);self.assertEqual(self.bal(self.a),100000)
 def test_card_license(self):
    self.db.execute("UPDATE institution_licenses SET status='suspended' WHERE kind='card_issuance'")
    with self.assertRaises(sqlite3.IntegrityError):self.issue()
 def test_card_owner(self):
    with self.assertRaises(sqlite3.IntegrityError):self.issue(account=self.b)
 def test_card_invalid_design(self):
    with self.assertRaises(sqlite3.IntegrityError):self.issue(design='fake')
 def test_card_limit_and_replacement(self):
    ids=[self.issue() for _ in range(5)]
    with self.assertRaises(sqlite3.IntegrityError):self.issue()
    self.change(ids[0],'closed',2);self.issue();self.assertEqual(len(self.query('cards.sql',self.u)['items']),6)
 def test_card_issue_key_unique(self):
    k=uid();self.issue(key=k)
    with self.assertRaises(sqlite3.IntegrityError):self.issue(key=k)
 def test_card_status_version(self):
    c=self.issue();self.change(c,'frozen',2)
    with self.assertRaises(sqlite3.IntegrityError):self.change(c,'active',2)
    self.change(c,'active',3);self.assertEqual(self.query('cards.sql',self.u)['items'][0]['version'],3)
 def test_card_closed_final(self):
    c=self.issue();self.change(c,'closed',2)
    with self.assertRaises(sqlite3.IntegrityError):self.change(c,'active',3)
 def test_card_frozen_license(self):
    c=self.issue();self.change(c,'frozen',2);self.db.execute("UPDATE institution_licenses SET status='suspended' WHERE kind='card_issuance'")
    with self.assertRaises(sqlite3.IntegrityError):self.change(c,'active',3)
 def test_card_immutable_requisites(self):
    c=self.issue()
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("UPDATE virtual_cards SET account_id=?,status='frozen',version=2 WHERE id=?",(self.b,c))
 def test_request_no_charge_private(self):
    r=self.request();self.assertEqual((self.bal(self.a),self.bal(self.b)),(100000,100000));self.assertTrue(self.query('request_detail.sql',self.u,r)['outgoing']);self.assertFalse(self.query('request_detail.sql',self.v,r)['outgoing']);self.assertIsNone(self.query('request_detail.sql',self.w,r));self.assertEqual(self.query('requests.sql',self.w)['requests'],[])
 def test_request_pay(self):
    r=self.request();self.pay(r);self.assertEqual((self.bal(self.a),self.bal(self.b)),(112345,87655));self.assertEqual(self.query('request_detail.sql',self.u,r)['status'],'paid')
 def test_request_wrong_amount(self):
    r=self.request()
    with self.assertRaises(sqlite3.IntegrityError):self.pay(r,n=12344)
    self.assertEqual(self.bal(self.a),100000)
 def test_request_wrong_actor(self):
    r=self.request()
    with self.assertRaises(sqlite3.IntegrityError):self.pay(r,actor=self.u)
 def test_request_insufficient(self):
    r=self.request(100001)
    with self.assertRaises(sqlite3.IntegrityError):self.pay(r,n=100001)
    self.assertEqual(self.query('request_detail.sql',self.u,r)['status'],'pending')
 def test_request_decline(self):
    r=self.request();self.db.execute("UPDATE money_requests SET status='declined',closed_at=unixepoch() WHERE id=?",(r,))
    with self.assertRaises(sqlite3.IntegrityError):self.pay(r)
 def test_request_cancel(self):
    r=self.request();self.db.execute("UPDATE money_requests SET status='cancelled',closed_at=unixepoch() WHERE id=?",(r,));self.assertEqual(self.query('request_detail.sql',self.v,r)['status'],'cancelled');self.assertIn('money_request_cancelled',[x['kind'] for x in self.query('inbox_snapshot.sql',self.v)['items']])
 def test_request_expired(self):
    now=self.db.execute('SELECT unixepoch()').fetchone()[0];r=self.request(created=now-604801);self.assertEqual(self.query('request_detail.sql',self.v,r)['status'],'expired')
    with self.assertRaises(sqlite3.IntegrityError):self.pay(r)
 def test_request_limit(self):
    for _ in range(5):self.request()
    with self.assertRaises(sqlite3.IntegrityError):self.request()
 def test_request_wrong_account(self):
    with self.assertRaises(sqlite3.IntegrityError):self.request(source=self.c)
 def test_request_license(self):
    r=self.request();self.db.execute("UPDATE institution_licenses SET status='suspended' WHERE kind='deposit'")
    with self.assertRaises(sqlite3.IntegrityError):self.pay(r)
    with self.assertRaises(sqlite3.IntegrityError):self.request()
 def test_request_cannot_mark_paid_without_ledger(self):
    r=self.request()
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("UPDATE money_requests SET status='paid',closed_at=unixepoch() WHERE id=?",(r,))
 def test_request_concurrent_once(self):
    r=self.request()
    def go(_):
     db=connect(self.path)
     try:self.pay(r,db);return True
     except sqlite3.IntegrityError:return False
     finally:db.close()
    with concurrent.futures.ThreadPoolExecutor(2) as ex:self.assertEqual(sorted(ex.map(go,range(2))),[False,True]);self.assertEqual(self.bal(self.a),112345)
 def test_request_notifications(self):
    r=self.request();self.assertIn('money_requested',[x['kind'] for x in self.query('inbox_snapshot.sql',self.v)['items']]);self.pay(r);self.assertIn('money_request_paid',[x['kind'] for x in self.query('inbox_snapshot.sql',self.u)['items']]);self.assertNotIn('money_requested',[x['kind'] for x in self.query('inbox_snapshot.sql',self.w)['items']])
 def test_mini_card_projection(self):
    self.issue();v=self.query('mini_cards.sql',self.u)['items'][0];self.assertEqual(set(v),{'design','status','created_at','expires_at'});self.assertEqual(self.query('mini_cards.sql',self.v)['items'],[])
 def test_backup_detects_unlogged_card(self):
    import importlib.util
    sp=importlib.util.spec_from_file_location('backup',ROOT.parents[1]/'scripts/sqlite-backup.py');m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
    cid=self.issue()
    with self.assertRaisesRegex(ValueError,'card audit mismatch'):m.verify(self.db)
    self.db.execute("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,'issued',1)",(uid(),cid,self.u));m.verify(self.db)
 def test_backup_detects_unfunded_company(self):
    import importlib.util
    sp=importlib.util.spec_from_file_location('backup',ROOT.parents[1]/'scripts/sqlite-backup.py');m=importlib.util.module_from_spec(sp);sp.loader.exec_module(m)
    a=uid();self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')",(a,));self.db.execute('INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,?,?,?)',(uid(),self.u,'Unfunded','unfunded',a,uid(),1,50000,200000))
    with self.assertRaisesRegex(ValueError,'unfunded company'):m.verify(self.db)
 def test_upgrade_v3_preserves_ledger(self):
    db=connect(pathlib.Path(self.tmp.name)/'upgrade')
    try:
     for p in sorted((ROOT/'migrations').glob('*.sql'))[:6]:db.executescript(p.read_text())
     u,a=register(db,'upgrade',b'z'*32);before=db.execute('SELECT * FROM journal ORDER BY id').fetchall()
     for p in sorted((ROOT/'migrations').glob('*.sql'))[6:10]:db.executescript(p.read_text())
     self.assertEqual(db.execute('SELECT * FROM journal ORDER BY id').fetchall(),before);self.assertEqual(db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0],100000);self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[])
    finally:db.close()
if __name__=='__main__':unittest.main(verbosity=2)
