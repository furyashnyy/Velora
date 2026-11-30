"""Actual SQLite migrations and domain triggers; Rust wrappers are tested separately."""
import concurrent.futures, importlib.util, json, pathlib, sqlite3, tempfile, time, unittest
from sqlite_core_test import connect, register, transfer, uid, FUND
ROOT=pathlib.Path(__file__).resolve().parents[1]
CORE=ROOT/'experiments/sqlite-core'
MIG=sorted((CORE/'migrations').glob('*.sql'))
spec=importlib.util.spec_from_file_location('backup',ROOT/'scripts/sqlite-backup.py');backup=importlib.util.module_from_spec(spec);spec.loader.exec_module(backup)
class Economy(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'db';self.db=connect(self.path);self.db.execute('PRAGMA journal_mode=WAL')
    self.now=int(time.time());self.db.create_function('unixepoch',0,lambda:self.now)
    for p in MIG:self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32);self.w,self.c=register(self.db,'charlie',b'c'*32)
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def scalar(self,q,*a):return self.db.execute(q,a).fetchone()[0]
 def bal(self,a):return self.scalar('SELECT balance FROM account_balances WHERE id=?',a)
 def fund(self,r):return self.scalar('SELECT account_id FROM economy_funds WHERE role=?',r)
 def setting(self,k,v):self.db.execute('UPDATE settings SET value=? WHERE key=?',(v,k))
 def account(self,kind='fund'):
    a=uid();self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR',?)",(a,'equity' if kind=='loan_asset' else kind))
    if kind=='loan_asset':self.db.execute('INSERT INTO loan_assets VALUES(?)',(a,))
    return a
 def query(self,name,*args):return json.loads(self.scalar((CORE/'queries'/f'{name}.sql').read_text(),*args))
 def open(self,term='save-30',amount=10000,actor=None,source=None,version=None):
    a=actor or self.u;src=source or self.a;c=uid()
    v,k,days,rate=self.db.execute('SELECT version,kind,days,rate_bps FROM retail_terms WHERE id=?',(term,)).fetchone()
    self.db.execute('BEGIN IMMEDIATE')
    try:
     p=self.account('loan_asset' if k=='loan' else 'fund');h=self.account() if k=='saving' else None
     self.db.execute('INSERT INTO retail_contracts(id,actor,idem,term_id,term_version,kind,principal,interest,rate_bps,days,source,position,interest_hold,opened_at,due_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)',(c,a,uid(),term,v if version is None else version,k,amount,amount*rate*days//3650000,rate,days,src,p,h,self.now,self.now+days*86400))
     self.db.execute('COMMIT');return c,p,h
    except BaseException:self.db.execute('ROLLBACK');raise
 def close(self,c,actor=None,mature=0):self.db.execute('INSERT INTO saving_closes(id,contract_id,actor,mature) VALUES(?,?,?,?)',(uid(),c,actor or self.u,mature))
 def repay(self,c,n,actor=None,idem=None):
    i=min(n,self.scalar('SELECT interest_left FROM retail_state WHERE id=?',c));self.db.execute('INSERT INTO loan_payments(id,actor,idem,contract_id,amount,principal,interest) VALUES(?,?,?,?,?,?,?)',(uid(),actor or self.u,idem or uid(),c,n,n-i,i))
 def buy(self,p='coffee',q=1,u=None,a=None,v=None,idem=None):
    label,price,version=self.db.execute('SELECT label,price,version FROM shop_products WHERE id=?',(p,)).fetchone();b=uid();self.db.execute('INSERT INTO shop_purchases(id,actor,idem,product,product_label,version,quantity,unit_price,source) VALUES(?,?,?,?,?,?,?,?,?)',(b,u or self.u,idem or uid(),p,label,v or version,q,price,a or self.a));return b
 def claim(self,p,u=None,a=None,amount=None):
    v,n=self.db.execute('SELECT policy_version,amount FROM cashback_quotes WHERE purchase=?',(p,)).fetchone();self.db.execute('INSERT INTO cashback_claims(id,purchase,recipient,policy_version,amount,destination) VALUES(?,?,?,?,?,?)',(uid(),p,u or self.u,v,n if amount is None else amount,a or self.a));return n
 def grant(self,u=None,a=None):
    i=uid();self.db.execute("INSERT INTO daily_grants(id,user_id,amount,destination) SELECT ?,?,value,? FROM settings WHERE key='daily_grant_minor'",(i,u or self.u,a or self.a));return i
 def company(self):
    transfer(self.db,b'b'*32,uid(),self.b,self.a,100000);transfer(self.db,b'c'*32,uid(),self.c,self.a,100000)
    c=uid();a=self.account();self.db.execute('INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,1,50000,200000)',(c,self.u,'Company','company',a,uid()));self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_formation',?,?)",(c,self.u,json.dumps([dict(id=uid(),book='velora',currency='SIM:VLR',debit=self.a,credit=d,amount=n) for d,n in [('00000000-0000-4000-8000-000000000005',50000),(a,200000)]])));return c,a
 def job(self,n=10000):
    c,a=self.company();j,h=uid(),self.account();self.db.execute("INSERT INTO job_contracts(id,company,employer,idem,title,description,reward,hold,source,created_at,expires_at,review_seconds) SELECT ?,?,?,?,'Test job','A real test job',?,?,?,?,?+ (SELECT value FROM settings WHERE key='job_expiry_seconds'),(SELECT value FROM settings WHERE key='job_review_seconds')",(j,c,self.u,uid(),n,h,a,self.now,self.now));return j,h,a
 def act(self,j,action,u,d=None):self.db.execute('INSERT INTO job_actions(id,job_id,actor,action,destination) VALUES(?,?,?,?,?)',(uid(),j,u,action,d))
 def protect(self,p,actor=None,source=None):
    premium,coverage,days,v=self.db.execute('SELECT premium,coverage,days,term_version FROM protection_quotes WHERE purchase=?',(p,)).fetchone();i,h=uid(),self.account();self.db.execute("INSERT INTO protection_policies(id,owner_id,purchase,hold,source,term_version,premium,coverage,opened_at,expires_at,claim_seconds) VALUES(?,?,?,?,?,?,?,?,?,?,(SELECT value FROM settings WHERE key='protection_claim_seconds'))",(i,actor or self.u,p,h,source or self.a,v,premium,coverage,self.now,self.now+days*86400));return i,h,premium,coverage
 def recall(self,p='coffee',actor=None):
    r=uid();self.db.execute("INSERT INTO product_recalls(id,product,product_version,proposer,reason) SELECT ?,id,version,?,'Simulated defect' FROM shop_products WHERE id=?",(r,actor or self.v,p));return r
 def decide(self,r,actor=None,status='approved'):self.db.execute('INSERT INTO recall_decisions(recall_id,reviewer,status) VALUES(?,?,?)',(r,actor or self.w,status))
 def regulators(self):self.db.executemany('INSERT INTO regulator_members(user_id) VALUES(?)',[(self.v,),(self.w,)])
 def test_finite_allocation(self):
    self.assertEqual(self.bal(FUND)+sum(self.bal(self.fund(x)) for x in ('progression','interest','insurance'))+self.scalar("SELECT COALESCE(sum(amount),0) FROM fx_seed_legs WHERE event_type='fx_funding'")+300000,10000000000);self.assertEqual(self.scalar('SELECT count(*) FROM economy_funding'),3)
 def test_daily_grant_dynamic(self):
    self.setting('daily_grant_minor',12345);before=self.bal(self.fund('progression'));self.grant();self.assertEqual(self.bal(self.a),112345);self.assertEqual(self.bal(self.fund('progression')),before-12345)
    with self.assertRaises(sqlite3.IntegrityError):self.grant()
 def test_daily_grant_wrong_owner(self):
    with self.assertRaises(sqlite3.IntegrityError):self.grant(self.u,self.b)
 def test_saving_reserve_and_early_close(self):
    c,p,h=self.open();i=10000*400*30//3650000;self.assertEqual((self.bal(p),self.bal(h),self.bal(self.a)),(10000,i,90000));self.close(c);self.assertEqual((self.bal(p),self.bal(h),self.bal(self.a)),(0,0,100000));self.assertEqual(self.scalar('SELECT status FROM retail_state WHERE id=?',c),'early_closed')
 def test_maturity_and_repeat(self):
    c,p,h=self.open();i=self.bal(h);self.now+=30*86400;self.close(c,mature=1);self.assertEqual((self.bal(self.a),self.bal(p),self.bal(h)),(100000+i,0,0))
    with self.assertRaises(sqlite3.IntegrityError):self.close(c,mature=1)
 def test_no_premature_interest(self):
    c,_,_=self.open();with_error=self.assertRaises(sqlite3.IntegrityError)
    with with_error:self.close(c,mature=1)
 def test_saving_other_user(self):
    c,_,_=self.open()
    with self.assertRaises(sqlite3.IntegrityError):self.close(c,self.v)
 def test_saving_version_and_dynamic_rate(self):
    self.db.execute("UPDATE retail_terms SET version=2,rate_bps=999 WHERE id='save-30'")
    with self.assertRaises(sqlite3.IntegrityError):self.open(version=1)
    c,p,h=self.open(version=2);self.assertEqual(self.bal(h),10000*999*30//3650000)
 def test_saving_limit(self):
    self.setting('saving_active_limit',1);self.open()
    with self.assertRaises(sqlite3.IntegrityError):self.open()
 def test_loan_issue_and_partial_repay(self):
    c,p,_=self.open('loan-30',50000);i=self.scalar('SELECT interest FROM retail_state WHERE id=?',c);self.assertEqual((self.bal(p),self.bal(self.a)),(-50000,150000));self.assertEqual(self.scalar('SELECT kind FROM account_balances WHERE id=?',p),'loan_asset');self.repay(c,i+10000);self.assertEqual(self.bal(p),-40000);self.repay(c,40000);self.assertEqual(self.bal(p),0);self.assertEqual(self.scalar('SELECT status FROM retail_state WHERE id=?',c),'repaid')
 def test_loan_cap(self):
    self.setting('loan_total_cap_minor',20000)
    with self.assertRaises(sqlite3.IntegrityError):self.open('loan-30',30000)
 def test_loan_license(self):
    self.db.execute("UPDATE institution_licenses SET status='suspended' WHERE kind='lending'")
    with self.assertRaises(sqlite3.IntegrityError):self.open('loan-30')
 def test_loan_overpay_and_wrong_actor(self):
    c,p,_=self.open('loan-30')
    for n,u in ((50000,self.u),(1,self.v)):
     with self.assertRaises(sqlite3.IntegrityError):self.repay(c,n,u)
    self.assertEqual(self.bal(p),-10000)
 def test_shop_dynamic_and_idempotent(self):
    self.db.execute("UPDATE shop_products SET price=750,version=2 WHERE id='coffee'");key=uid();p=self.buy(q=2,v=2,idem=key);self.assertEqual((self.bal(self.a),self.bal(self.fund('shop'))),(98500,1500));self.assertEqual(self.scalar("SELECT stock FROM shop_products WHERE id='coffee'"),9998)
    with self.assertRaises(sqlite3.IntegrityError):self.buy(v=2,idem=key)
 def test_shop_stock_and_wrong_version(self):
    self.db.execute("UPDATE shop_products SET stock=1 WHERE id='coffee'")
    for q,v in [(2,1),(1,3)]:
     with self.assertRaises(sqlite3.IntegrityError):self.buy(q=q,v=v)
 def test_shop_insufficient_rollback(self):
    with self.assertRaises(sqlite3.IntegrityError):self.buy('electronics',4)
    self.assertEqual(self.scalar("SELECT stock FROM shop_products WHERE id='electronics'"),10000);self.assertEqual(self.bal(self.fund('shop')),0)
 def test_cashback_rate_and_cap(self):
    self.now+=1;self.db.execute('INSERT INTO loyalty_policy VALUES(2,?,500,300)',(self.now,));p=self.buy(q=20);self.assertEqual(self.claim(p),300);self.assertEqual(self.bal(self.a),91300);p=self.buy()
    with self.assertRaises(sqlite3.IntegrityError):self.claim(p)
 def test_cashback_old_policy(self):
    p=self.buy(q=10);self.now+=1;self.db.execute('INSERT INTO loyalty_policy VALUES(2,?,500,1000)',(self.now,));self.assertEqual(self.claim(p),90)
 def test_cashback_other_user_and_replay(self):
    p=self.buy(q=10)
    with self.assertRaises(sqlite3.IntegrityError):self.claim(p,self.v,self.b)
    self.claim(p)
    with self.assertRaises(sqlite3.IntegrityError):self.claim(p)
 def test_cashback_expired(self):
    self.setting('cashback_claim_seconds',1);p=self.buy(q=10);self.now+=2
    with self.assertRaises(sqlite3.IntegrityError):self.claim(p)
 def test_job_lifecycle(self):
    j,h,a=self.job();self.assertEqual((self.bal(h),self.bal(a)),(10000,190000));self.act(j,'accept',self.v);self.act(j,'submit',self.v);self.act(j,'approve',self.u,self.b);self.assertEqual((self.bal(h),self.bal(self.b)),(0,10000));self.assertEqual(self.scalar('SELECT status FROM job_state WHERE id=?',j),'paid')
    with self.assertRaises(sqlite3.IntegrityError):self.act(j,'approve',self.u,self.b)
 def test_job_self_accept_and_wrong_actor(self):
    j,h,a=self.job()
    with self.assertRaises(sqlite3.IntegrityError):self.act(j,'accept',self.u)
    self.act(j,'accept',self.v)
    with self.assertRaises(sqlite3.IntegrityError):self.act(j,'submit',self.w)
    self.act(j,'submit',self.v)
    with self.assertRaises(sqlite3.IntegrityError):self.act(j,'approve',self.u,self.c)
 def test_job_cancel_and_release(self):
    j,h,a=self.job();self.act(j,'cancel',self.u,a);self.assertEqual((self.bal(h),self.bal(a)),(0,200000))
 def test_job_withdraw(self):
    j,h,a=self.job();self.act(j,'accept',self.v);self.act(j,'withdraw',self.v,a);self.assertEqual(self.bal(a),200000)
 def test_job_expiry_dynamic(self):
    self.setting('job_expiry_seconds',30);j,h,a=self.job();self.now+=30;self.act(j,'expire',self.u,a);self.assertEqual(self.bal(a),200000)
 def test_job_auto_pay_dynamic(self):
    self.setting('job_expiry_seconds',30);self.setting('job_review_seconds',15);j,h,a=self.job();self.act(j,'accept',self.v);self.act(j,'submit',self.v);self.now+=44
    with self.assertRaises(sqlite3.IntegrityError):self.act(j,'auto_pay',self.u,self.b)
    self.now+=1;self.act(j,'auto_pay',self.u,self.b);self.assertEqual(self.bal(self.b),10000)
 def test_recall_two_regulators(self):
    with self.assertRaises(sqlite3.IntegrityError):self.recall(actor=self.u)
    self.regulators();r=self.recall()
    with self.assertRaises(sqlite3.IntegrityError):self.decide(r,self.v)
    self.decide(r)
    with self.assertRaises(sqlite3.IntegrityError):self.buy()
    self.assertEqual(self.scalar("SELECT stock FROM available_shop_products WHERE id='coffee'"),0)
 def test_protection_claim(self):
    p=self.buy(q=10);i,h,pr,co=self.protect(p);self.assertEqual(self.bal(h),co);self.regulators();self.now+=1;r=self.recall();self.decide(r);before=self.bal(self.a);self.db.execute("INSERT INTO protection_actions(id,policy,actor,status,recall) VALUES(?,?,?,'paid',?)",(uid(),i,self.u,r));self.assertEqual((self.bal(self.a),self.bal(h)),(before+co,0))
 def test_protection_wrong_actor_and_no_recall(self):
    p=self.buy(q=10);i,h,pr,co=self.protect(p)
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO protection_actions(id,policy,actor,status) VALUES(?,?,?,'expired')",(uid(),i,self.v))
    self.assertEqual(self.bal(h),co)
 def test_protection_expiry(self):
    self.setting('protection_claim_seconds',20);p=self.buy(q=10);i,h,pr,co=self.protect(p);self.now+=30*86400+20;self.db.execute("INSERT INTO protection_actions(id,policy,actor,status) VALUES(?,?,?,'expired')",(uid(),i,self.u));self.assertEqual(self.bal(h),0)
 def test_recall_conflict(self):
    self.db.execute('INSERT INTO regulator_members(user_id) VALUES(?)',(self.u,));p=self.buy(q=10);self.protect(p)
    with self.assertRaises(sqlite3.IntegrityError):self.recall(actor=self.u)
 def test_read_models_privacy(self):
    self.open();self.buy(q=10);self.assertEqual(len(self.query('retail_contracts',self.u)['items']),1);self.assertEqual(self.query('retail_contracts',self.v)['items'],[]);self.assertEqual(self.query('shop_purchases',self.v)['items'],[]);self.assertEqual(self.query('loyalty',self.v)['items'],[]);self.assertEqual(self.query('protection',self.v)['eligible'],[]);self.assertEqual(len(self.query('retail_terms')['items']),3);self.assertEqual(len(self.query('shop')['items']),4)
 def test_no_orphan_economy_batch(self):
    n=uid()
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'daily_grant',?,?)",(n,self.u,json.dumps([dict(id=n,book='velora',currency='SIM:VLR',debit=FUND,credit=self.a,amount=1)])))
 def test_concurrent_daily_grant(self):
    def run(_):
     db=connect(self.path)
     try:db.execute("INSERT INTO daily_grants(id,user_id,amount,destination) SELECT ?,?,value,? FROM settings WHERE key='daily_grant_minor'",(uid(),self.u,self.a));return True
     except sqlite3.IntegrityError:return False
     finally:db.close()
    with concurrent.futures.ThreadPoolExecutor(2) as ex:out=list(ex.map(run,range(2)))
    self.assertEqual(sorted(out),[False,True]);self.assertEqual(self.bal(self.a),150000)
 def test_terms_must_bump_version(self):
    for q in ("UPDATE retail_terms SET rate_bps=100 WHERE id='save-30'","UPDATE shop_products SET price=100 WHERE id='coffee'","UPDATE protection_terms SET cap=200 WHERE id=1"):
     with self.assertRaises(sqlite3.IntegrityError):self.db.execute(q)
 def test_dynamic_protection_terms(self):
    self.db.execute('UPDATE protection_terms SET version=2,premium_bps=500,coverage_bps=6000,cap=2000,days=2');p=self.buy(q=10);i,h,pr,co=self.protect(p);self.assertEqual((pr,co),(225,2000));self.assertEqual(self.scalar('SELECT expires_at FROM protection_state WHERE id=?',i),self.now+172800)
 def test_backup_detects_missing_leg(self):
    self.grant();self.db.execute('DROP TRIGGER economy_legs_no_delete');self.db.execute("DELETE FROM economy_legs WHERE event_type='daily_grant'")
    with self.assertRaisesRegex(ValueError,'economy expected leg mismatch'):backup.verify(self.db)
 def test_purchase_concurrency_stock(self):
    self.db.execute("UPDATE shop_products SET stock=1 WHERE id='coffee'")
    def run(x):
     db=connect(self.path);u,a=x
     try:db.execute("INSERT INTO shop_purchases(id,actor,idem,product,product_label,version,quantity,unit_price,source) SELECT ?,?,?,'coffee',label,version,1,price,? FROM shop_products WHERE id='coffee'",(uid(),u,uid(),a));return True
     except sqlite3.IntegrityError:return False
     finally:db.close()
    with concurrent.futures.ThreadPoolExecutor(2) as ex:out=list(ex.map(run,[(self.u,self.a),(self.v,self.b)]))
    self.assertEqual(sorted(out),[False,True]);self.assertEqual(self.scalar("SELECT stock FROM shop_products WHERE id='coffee'"),0)
 def test_upgrade_v5(self):
    db=connect(pathlib.Path(self.tmp.name)/'old');
    try:
     for m in MIG[:10]:db.executescript(m.read_text())
     u,a=register(db,'legacy',b'l'*32);before=db.execute('SELECT * FROM journal ORDER BY id').fetchall();db.executescript(MIG[10].read_text());self.assertEqual(db.execute("SELECT * FROM journal WHERE event_type NOT IN ('progression_funding','savings_funding','insurance_funding') ORDER BY id").fetchall(),before);self.assertEqual(db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0],100000);self.assertEqual(db.execute('SELECT count(*) FROM economy_funding').fetchone()[0],3);backup.verify(db)
    finally:db.close()
 def test_backup_economy(self):
    self.grant();self.open();p=self.buy(q=10);self.claim(p);self.protect(p);backup.verify(self.db);dst=pathlib.Path(self.tmp.name)/'copy';backup.backup(self.path,dst);db=connect(dst)
    try:backup.verify(db);self.assertEqual(db.execute('SELECT count(*) FROM economy_legs').fetchone()[0],self.scalar('SELECT count(*) FROM economy_legs'))
    finally:db.close()
if __name__=='__main__':unittest.main()
