"""Execute real migration triggers and SQL read models; not a Rust or HTTP test."""
import json, sqlite3, tempfile, pathlib, unittest, threading, time
from sqlite_core_test import connect, register, transfer, uid
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
TREASURY='00000000-0000-4000-8000-000000000005'
def scalar(db,sql,*params):return db.execute(sql,params).fetchone()[0]
class Network(unittest.TestCase):
 legacy=False
 schema_through=None  # Use an earlier real schema when testing upgrades with data.
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'db';self.db=connect(self.path);self.db.execute('PRAGMA journal_mode=WAL')
    through=getattr(self,'schema_through',None)  # Some standalone suites reuse Network.setUp.
    for p in sorted((ROOT/'migrations').glob('*.sql')):
     if self.legacy and p.name[:4]>='0037':break
     if through is not None and int(p.name[:4])>through:break
     self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32);self.w,self.c=register(self.db,'charlie',b'c'*32)
    transfer(self.db,b'b'*32,uid(),self.b,self.a,100000);transfer(self.db,b'c'*32,uid(),self.c,self.a,100000)
    self.cid,self.ca=uid(),uid();self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')",(self.ca,));self.db.execute('INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,1,50000,200000)',(self.cid,self.u,'Company','company',self.ca,uid()));self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_formation',?,?)",(self.cid,self.u,json.dumps([self.pair(self.a,TREASURY,50000),self.pair(self.a,self.ca,200000)])))
    # Return some spendable balance to Bob, for the buyer fixture.
    mov=uid();self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_payment',?,?)",(mov,self.u,json.dumps([self.pair(self.ca,self.b,50000)])));self.db.execute("INSERT INTO company_movements(id,company_id,actor,idem,direction,counterparty,amount) VALUES(?,?,?,?,'payment',?,50000)",(mov,self.cid,self.u,uid(),self.b))
    self.m,self.t=uid(),uid();self.db.execute('INSERT INTO merchants(id,company_id,idem,fee,tariff_version) VALUES(?,?,?,10000,1)',(self.m,self.cid,uid()));self.db.execute("INSERT INTO payment_terminals(id,merchant_id,idem,name,fee,tariff_version) VALUES(?,?,?,'Till',5000,1)",(self.t,self.m,uid()));self.card=uid();self.db.execute("INSERT INTO virtual_cards(id,owner_id,account_id,issue_key,design) VALUES(?,?,?,?,'azure')",(self.card,self.v,self.b,uid()));self.db.execute("INSERT INTO card_events(id,card_id,actor,action,version) VALUES(?,?,?,'issued',1)",(uid(),self.card,self.v))
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def pair(self,a,b,n):return dict(id=uid(),book='velora',currency='SIM:VLR',debit=a,credit=b,amount=n)
 def bal(self,a):return scalar(self.db,'SELECT balance FROM account_balances WHERE id=?',a)
 def query(self,name,*args):
    row=self.db.execute((ROOT/'queries'/f'{name}.sql').read_text(),args).fetchone();return None if row is None else json.loads(row[0])
 def terminal(self):
    t=uid();self.db.execute("INSERT INTO payment_terminals(id,merchant_id,idem,name,fee,tariff_version) VALUES(?,?,?,'Other',5000,1)",(t,self.m,uid()));return t
 def intent(self,amount=12300,created=None,terminal=None):
    p=uid();self.db.execute("INSERT INTO payment_intents(id,terminal_id,idem,amount,description,created_at,expires_at,changed_at) VALUES(?,?,?,?, 'Purchase',COALESCE(?,unixepoch()),COALESCE(?,unixepoch())+900,COALESCE(?,unixepoch()))",(p,terminal or self.t,uid(),amount,created,created,created));return p
 def act(self,p,action,u=None,card=None,amount=None,db=None,method='card'):
    eid=uid(); db=db or self.db
    bps=scalar(db,'SELECT '+('card_bps' if method=='card' else 'fast_bps')+' FROM payment_tariff_rates WHERE id=?',p) if action=='authorized' else None
    fee=(scalar(db,'SELECT amount FROM payment_intents WHERE id=?',p)*bps+5000)//10000 if bps is not None else 0
    db.execute('INSERT INTO payment_actions(id,payment_id,action,actor,card_id,expected_amount,payment_method,fee_bps,fee_minor) VALUES(?,?,?,?,?,?,?,?,?)',(eid,p,action,u,card,amount,method if bps is not None else None,bps,fee));return eid
 def authorize(self,p,n=12300):return self.act(p,'authorized',self.v,self.card,n)
 def status(self,p):return scalar(self.db,'SELECT status FROM payment_intents WHERE id=?',p)
 def test_dynamic_fee_settlement(self):
    self.assertEqual(self.bal(self.ca),135000);self.assertEqual(self.bal(TREASURY),65000);self.db.execute("UPDATE settings SET value=6000 WHERE key='terminal_fee_minor'");self.db.execute("UPDATE settings SET value=2 WHERE key='network_tariff_version'");self.db.execute("INSERT INTO payment_terminals(id,merchant_id,idem,name,fee,tariff_version) VALUES(?,?,?,'New',6000,2)",(uid(),self.m,uid()));self.assertEqual(self.bal(self.ca),129000)
 def test_old_fee_version_rejected(self):
    self.db.execute("UPDATE settings SET value=2 WHERE key='network_tariff_version'")
    with self.assertRaises(sqlite3.IntegrityError):self.terminal()
 def test_terminal_license(self):
    self.db.execute("UPDATE institution_licenses SET status='suspended' WHERE kind='acquiring'")
    with self.assertRaises(sqlite3.IntegrityError):self.terminal()
 def test_creation_no_charge(self):
    p=self.intent();self.assertEqual((self.bal(self.ca),self.bal(self.b),self.status(p)),(135000,50000,'pending'));self.assertEqual(scalar(self.db,'SELECT count(*) FROM payment_actions WHERE payment_id=?',p),1)
 def test_private_listing_and_checkout(self):
    p=self.intent();self.assertEqual(self.query('payment_list',self.v)['items'],[]);self.assertEqual(self.query('payment_detail',self.w,p)['id'],p);self.authorize(p);self.assertIsNone(self.query('payment_detail',self.w,p));self.assertEqual(self.query('payment_list',self.v)['items'][0]['id'],p)
 def test_merchant_list_scope(self):
    self.assertEqual(self.query('merchants',self.v)['items'],[]);self.assertEqual(self.query('merchants',self.u)['items'][0]['terminals'][0]['id'],self.t)
 def test_authorize_exact_balance(self):
    p=self.intent();h=self.authorize(p);self.assertEqual((self.bal(self.b),self.bal(h),self.status(p)),(37700,12300,'authorized'));self.assertEqual(self.query('accounts_network',self.v)['accounts'][0]['reserved_minor'],'12300')
 def test_authorize_wrong_amount(self):
    p=self.intent()
    with self.assertRaises(sqlite3.IntegrityError):self.authorize(p,1)
    self.assertEqual(self.status(p),'pending')
 def test_authorize_foreign_card(self):
    p=self.intent()
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'authorized',self.w,self.card,12300)
 def test_authorize_frozen(self):
    p=self.intent();self.db.execute("UPDATE virtual_cards SET status='frozen',version=2 WHERE id=?",(self.card,))
    with self.assertRaises(sqlite3.IntegrityError):self.authorize(p)
 def test_authorize_suspended_license(self):
    p=self.intent();self.db.execute("UPDATE institution_licenses SET status='suspended' WHERE kind='card_issuance'")
    with self.assertRaises(sqlite3.IntegrityError):self.authorize(p)
 def test_insufficient_atomic(self):
    p=self.intent(50001);before=scalar(self.db,'SELECT count(*) FROM accounts')
    with self.assertRaises(sqlite3.IntegrityError):self.authorize(p,50001)
    self.assertEqual(scalar(self.db,'SELECT count(*) FROM accounts'),before);self.assertEqual(self.bal(self.b),50000);self.assertEqual(self.status(p),'pending')
 def test_capture_and_refund(self):
    p=self.intent();h=self.authorize(p);self.act(p,'captured',self.u);self.assertEqual((self.bal(h),self.bal(self.ca),self.status(p)),(0,147054,'captured'));self.act(p,'refunded',self.u);self.assertEqual((self.bal(self.b),self.bal(self.ca),self.status(p)),(50000,135000,'refunded'));self.assertEqual(self.query('accounts_network',self.v)['accounts'][0]['reserved_minor'],'0');self.assertEqual(scalar(self.db,'SELECT count(*) FROM journal WHERE correlation=?',p),5)
 def test_tariff_tiers(self):
    for amount,bps in [(10000000,0),(10000001,100),(100000000,100),(100000001,200),(1000000000,200),(1000000001,500),(5000000000,500),(5000000001,500)]:
     p=self.intent(amount);self.assertEqual(scalar(self.db,'SELECT fast_bps FROM payment_tariff_rates WHERE id=?',p),bps)
 def test_immutable_fee_and_net_only_refund(self):
    p=self.intent();self.authorize(p)
    self.db.execute("UPDATE payment_tariffs SET card_bps=400 WHERE currency='SIM:VLR'")
    self.act(p,'captured',self.u)
    self.assertEqual(self.bal(TREASURY),65246)
    d=self.query('device_detail',self.t,p)
    self.assertEqual((d['payment_method'],d['fee_minor'],d['merchant_net_minor']),('card','246','12054'))
    mid=uid();self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_payment',?,?)",(mid,self.u,json.dumps([self.pair(self.ca,self.a,135000)])))
    self.db.execute("INSERT INTO company_movements(id,company_id,actor,idem,direction,counterparty,amount) VALUES(?,?,?,?,'payment',?,?)",(mid,self.cid,self.u,uid(),self.a,135000))
    self.assertEqual(self.bal(self.ca),12054)
    self.act(p,'refunded',self.u);self.assertEqual((self.bal(self.ca),self.bal(self.b),self.bal(TREASURY)),(0,50000,65000))
 def test_zero_fee_fast_pay(self):
    p=self.intent();self.act(p,'authorized',self.v,self.card,12300,method='fast_pay')
    self.act(p,'captured',self.u)
    d=self.query('device_detail',self.t,p)
    self.assertEqual((d['payment_method'],d['fee_minor'],d['merchant_net_minor']),('fast_pay','0','12300'))
    self.assertEqual(self.bal(TREASURY),65000)
 def test_cancel_authorized(self):
    p=self.intent();h=self.authorize(p);self.act(p,'cancelled',self.v);self.assertEqual((self.bal(h),self.bal(self.b),self.status(p)),(0,50000,'cancelled'))
 def test_cancel_pending(self):
    p=self.intent();self.act(p,'cancelled',self.u);self.assertEqual(self.status(p),'cancelled');self.assertEqual(scalar(self.db,'SELECT count(*) FROM journal WHERE correlation=?',p),0)
 def test_capture_foreign_actor(self):
    p=self.intent();self.authorize(p)
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'captured',self.v)
 def test_capture_pending(self):
    p=self.intent()
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'captured',self.u)
 def test_refund_before_capture(self):
    p=self.intent();self.authorize(p)
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'refunded',self.u)
 def test_expired_pending(self):
    p=self.intent(created=int(time.time())-901);self.act(p,'expired');self.assertEqual(self.status(p),'expired')
 def test_expiry_too_early(self):
    p=self.intent()
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'expired')
 def test_expired_authorization(self):
    p=self.intent(created=int(time.time())-901)
    with self.assertRaises(sqlite3.IntegrityError):self.authorize(p)
 def test_expire_authorized_release(self):
    # Short-lived intent expires while a real authorized hold exists.
    p=self.intent(created=int(time.time())-898);h=self.authorize(p);time.sleep(2.1);self.act(p,'expired');self.assertEqual((self.bal(h),self.bal(self.b),self.status(p)),(0,50000,'expired'))
 def test_duplicate_action_and_final(self):
    p=self.intent();self.authorize(p);self.act(p,'cancelled',self.u)
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'cancelled',self.u)
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'captured',self.u)
 def test_direct_payment_mutation_rejected(self):
    p=self.intent()
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("UPDATE payment_intents SET amount=1 WHERE id=?",(p,))
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("UPDATE payment_intents SET status='cancelled' WHERE id=?",(p,))
 def test_orphan_settlement_rejected(self):
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'payment_hold',?,?)",(uid(),self.v,json.dumps([self.pair(self.b,self.a,1)])))
 def test_concurrent_authorization(self):
    p,q=self.intent(40000),self.intent(40000);barrier=threading.Barrier(2);out=[]
    def run(x):
     db=connect(self.path);barrier.wait()
     try:self.act(x,'authorized',self.v,self.card,40000,db);out.append(True)
     except sqlite3.IntegrityError:out.append(False)
     finally:db.close()
    ts=[threading.Thread(target=run,args=(x,)) for x in (p,q)];[t.start() for t in ts];[t.join() for t in ts];self.assertEqual(sorted(out),[False,True]);self.assertEqual(self.bal(self.b),10000)
 def credential(self,terminal=None,owner=None):
    k=uid();self.db.execute('INSERT INTO terminal_credentials(id,terminal_id,token_hash,issued_by) VALUES(?,?,?,?)',(k,terminal or self.t,uid().replace('-','').encode(),owner or self.u));return k
 def test_device_single_and_rotation(self):
    k=self.credential()
    with self.assertRaises(sqlite3.IntegrityError):self.credential()
    self.db.execute('UPDATE terminal_credentials SET revoked_at=unixepoch() WHERE id=?',(k,));self.credential()
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE terminal_credentials SET revoked_at=NULL WHERE id=?',(k,))
 def test_device_wrong_owner(self):
    with self.assertRaises(sqlite3.IntegrityError):self.credential(owner=self.v)
 def test_device_scope(self):
    t=self.terminal();p=self.intent(terminal=t);k=self.credential();self.assertIsNone(self.query('device_detail',self.t,p));self.assertEqual(self.query('device_list',self.t)['items'],[])
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO terminal_device_events(id,credential_id,action,payment_id) VALUES(?,?,'created',?)",(uid(),k,p))
 def test_device_event_and_revocation(self):
    k=self.credential();p=self.intent();self.db.execute("INSERT INTO terminal_device_events(id,credential_id,action,payment_id) VALUES(?,?,'created',?)",(uid(),k,p));self.db.execute('UPDATE terminal_credentials SET revoked_at=unixepoch() WHERE id=?',(k,));q=self.intent()
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO terminal_device_events(id,credential_id,action,payment_id) VALUES(?,?,'created',?)",(uid(),k,q))
 def wallet(self,actor=None):
    w=uid();self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')",(w,));self.db.execute('INSERT INTO atm_wallets VALUES(?,?)',(actor or self.v,w));return w
 def atm(self,d,n,actor=None,machine='velora-demo'):
    m=uid();self.db.execute('INSERT INTO atm_moves(id,actor,idem,machine,direction,amount) VALUES(?,?,?,?,?,?)',(m,actor or self.v,uid(),machine,d,n));return m
 def test_atm_withdraw_deposit(self):
    w=self.wallet();self.atm('withdraw',20000);self.atm('deposit',5000);self.assertEqual((self.bal(w),self.bal(self.b)),(15000,35000));s=self.query('atm_snapshot',self.v);self.assertEqual(s['withdrawn_today_minor'],'20000');self.assertEqual(s['machines'][0]['stock_minor'],'4985000');self.assertEqual(self.query('atm_snapshot',self.w)['items'],[])
 def test_atm_insufficient_cash(self):
    self.wallet()
    with self.assertRaises(sqlite3.IntegrityError):self.atm('deposit',100)
 def test_atm_stock_and_daily_limits(self):
    self.wallet();self.db.execute("UPDATE atm_machines SET capacity=1000,daily_limit=500 WHERE id='velora-demo'");self.atm('withdraw',500)
    with self.assertRaises(sqlite3.IntegrityError):self.atm('withdraw',100)
    self.db.execute("UPDATE atm_machines SET daily_limit=100000 WHERE id='velora-demo'")
    with self.assertRaises(sqlite3.IntegrityError):self.atm('withdraw',600)
 def test_atm_invalid_amount(self):
    self.wallet()
    with self.assertRaises(sqlite3.IntegrityError):self.atm('withdraw',101)
 def test_atm_disabled(self):
    self.wallet();self.db.execute("UPDATE atm_machines SET active=0 WHERE id='velora-demo'")
    with self.assertRaises(sqlite3.IntegrityError):self.atm('withdraw',100)
 def test_atm_foreign_fund(self):
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('INSERT INTO atm_wallets VALUES(?,?)',(self.v,self.ca))
 def test_atm_immutable(self):
    self.wallet();m=self.atm('withdraw',100)
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE atm_moves SET amount=200 WHERE id=?',(m,))
 def test_refund_insufficient_no_mutation(self):
    p=self.intent();self.authorize(p);self.act(p,'captured',self.u)
    amount=self.bal(self.ca);mid=uid();self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_payment',?,?)",(mid,self.u,json.dumps([self.pair(self.ca,self.a,amount)])));self.db.execute("INSERT INTO company_movements(id,company_id,actor,idem,direction,counterparty,amount) VALUES(?,?,?,?,'payment',?,?)",(mid,self.cid,self.u,uid(),self.a,amount))
    with self.assertRaises(sqlite3.IntegrityError):self.act(p,'refunded',self.u)
    self.assertEqual(self.status(p),'captured');self.assertEqual(self.bal(self.b),37700)
 def test_capture_cancel_race(self):
    p=self.intent();h=self.authorize(p);barrier=threading.Barrier(2);out=[]
    def run(action):
     db=connect(self.path);barrier.wait()
     try:self.act(p,action,self.u,db=db);out.append(True)
     except sqlite3.IntegrityError:out.append(False)
     finally:db.close()
    ts=[threading.Thread(target=run,args=(action,)) for action in ('captured','cancelled')];[t.start() for t in ts];[t.join() for t in ts];self.assertEqual(sorted(out),[False,True]);self.assertEqual(self.bal(h),0);self.assertIn(self.status(p),('captured','cancelled'))
 def test_atm_capacity(self):
    self.wallet();self.atm('withdraw',100);self.db.execute("INSERT INTO atm_machines VALUES('full','Full',1000,1000,1)")
    with self.assertRaises(sqlite3.IntegrityError):self.atm('deposit',100,machine='full')
 def test_backup_payment_and_atm(self):
    import importlib.util
    spec=importlib.util.spec_from_file_location('backup',ROOT.parents[1]/'scripts/sqlite-backup.py');mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
    p=self.intent();self.authorize(p);self.wallet();self.atm('withdraw',1000)
    dst=pathlib.Path(self.tmp.name)/'backup.db';mod.backup(self.path,dst)
    with sqlite3.connect(dst) as db:mod.verify(db);self.assertEqual(scalar(db,'SELECT status FROM payment_intents WHERE id=?',p),'authorized')
 def test_backup_rejects_missing_payment_event(self):
    import importlib.util
    spec=importlib.util.spec_from_file_location('backup',ROOT.parents[1]/'scripts/sqlite-backup.py');mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
    p=self.intent();self.authorize(p);self.db.execute('DROP TRIGGER payment_action_no_delete');self.db.execute("DELETE FROM payment_actions WHERE payment_id=? AND action='authorized'",(p,))
    with self.assertRaises(ValueError):mod.verify(self.db)
 def test_upgrade_from_preview4(self):
    db=connect(pathlib.Path(self.tmp.name)/'old.db');paths=sorted((ROOT/'migrations').glob('*.sql'))
    for p in paths[:8]:db.executescript(p.read_text())
    u,a=register(db,'legacy',b'l'*32);before=db.execute('SELECT * FROM journal ORDER BY id').fetchall()
    for p in paths[8:10]:db.executescript(p.read_text())
    self.assertEqual(before,db.execute('SELECT * FROM journal ORDER BY id').fetchall());self.assertEqual(scalar(db,'SELECT balance FROM account_balances WHERE id=?',a),100000);self.assertEqual(db.execute('PRAGMA foreign_key_check').fetchall(),[]);db.close()
class LegacyPayments(unittest.TestCase):
 legacy=True
 setUp,tearDown,pair,bal,query,intent,act,authorize=(Network.setUp,Network.tearDown,Network.pair,Network.bal,Network.query,Network.intent,Network.act,Network.authorize)
 def test_capture_and_refund(self):
    pending,held,captured=[self.intent() for _ in range(3)]
    def old_act(payment,action,actor,card=None,amount=None):
     self.db.execute('INSERT INTO payment_actions(id,payment_id,action,actor,card_id,expected_amount) VALUES(?,?,?,?,?,?)',(uid(),payment,action,actor,card,amount))
    old_act(held,'authorized',self.v,self.card,12300)
    old_act(captured,'authorized',self.v,self.card,12300)
    old_act(captured,'captured',self.u)
    for p in sorted((ROOT/'migrations').glob('*.sql')):
     if p.name[:4]>='0037':self.db.executescript(p.read_text())
    for payment in (held,captured):
     d=self.query('payment_detail',self.v,payment);self.assertEqual((d['payment_method'],d['fee_minor']),(None,'0'))
    self.act(held,'captured',self.u)
    for payment in (held,captured):self.act(payment,'refunded',self.u)
    self.assertEqual((self.bal(self.b),self.bal(self.ca),self.bal(TREASURY)),(50000,135000,65000))
    self.authorize(pending)
    self.assertEqual(self.query('payment_detail',self.v,pending)['fee_minor'],'246')
if __name__=='__main__':unittest.main()
