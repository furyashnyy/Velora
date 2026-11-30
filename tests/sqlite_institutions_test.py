"""Live SQLite engine tests for institution, securities and FX migrations; not Rust execution."""
import pathlib, sqlite3, tempfile, unittest, json, concurrent.futures, time, importlib.util
from sqlite_core_test import connect, register, uid, transfer, FUND
ROOT=pathlib.Path(__file__).resolve().parents[1];CORE=ROOT/'experiments/sqlite-core';MIG=sorted((CORE/'migrations').glob('*.sql'))
spec=importlib.util.spec_from_file_location('backup',ROOT/'scripts/sqlite-backup.py');backup=importlib.util.module_from_spec(spec);spec.loader.exec_module(backup)
class Institutions(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'db';self.db=connect(self.path);self.db.execute('PRAGMA journal_mode=WAL')
    self.now=int(time.time());self.db.create_function('unixepoch',0,lambda:self.now)
    for p in MIG:self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32);self.w,self.c=register(self.db,'charlie',b'c'*32)
 def tearDown(self): self.db.close();self.tmp.cleanup()
 def scalar(self,q,*a):return self.db.execute(q,a).fetchone()[0]
 def bal(self,a):return self.scalar('SELECT balance FROM account_balances WHERE id=?',a)
 def set(self,k,v):self.db.execute('UPDATE settings SET value=? WHERE key=?',(v,k))
 def query(self,name,*args):return json.loads(self.scalar((CORE/'queries'/f'{name}.sql').read_text(),*args))
 def fund_account(self,c='SIM:VLR'):
    a=uid();self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora',?,'fund')",(a,c));return a
 def submit(self,name='Test Bank',u=None,src=None,v=2):
    i=uid();self.db.execute('BEGIN IMMEDIATE')
    try:
     a,b=self.fund_account(),self.fund_account();self.db.execute("INSERT INTO bank_applications(id,founder,name,name_key,idem,tariff_version,fee,capital,collateral,source,capital_account,collateral_account) SELECT ?,?,?,?,?,?,(SELECT value FROM settings WHERE key='bank_fee_minor'),(SELECT value FROM settings WHERE key='bank_capital_minor'),(SELECT value FROM settings WHERE key='bank_collateral_minor'),?,?,?",(i,u or self.u,name,name.lower(),uid(),v,src or self.a,a,b));self.db.execute('COMMIT');return i,a,b
    except BaseException:self.db.execute('ROLLBACK');raise
 def reduce_tariffs(self):
    for k,v in [('bank_fee_minor',1000),('bank_capital_minor',20000),('bank_collateral_minor',5000),('bank_tariff_version',2)]:self.set(k,v)
 def decide(self,i,d='approve',u=None):self.db.execute("INSERT INTO bank_decisions(application_id,reviewer,decision,reason) VALUES(?,?,?,'Test decision')",(i,u or self.v,d))
 def activated(self):
    self.reduce_tariffs();i,a,b=self.submit();self.db.execute('INSERT INTO regulator_members(user_id) VALUES(?)',(self.v,));self.decide(i);return 'bank-'+i,a,b
 def cb_roles(self,cb='cb-vlr'):
    self.db.executemany('INSERT INTO cb_members VALUES(?,?,?)',[(cb,self.u,'proposer'),(cb,self.v,'reviewer')])
 def proposal(self,kind='policy',amount=None,v=1,cb='cb-vlr',u=None,rates=(600,400,800,1100)):
    i=uid();self.db.execute("INSERT INTO cb_proposals(id,cb,proposer,idem,kind,expected_version,key_bps,deposit_bps,lending_bps,reserve_bps,amount,reason) VALUES(?,?,?,?,?,?,?,?,?,?,?,'Test proposal')",(i,cb,u or self.u,uid(),kind,v,*(rates if kind=='policy' else (None,)*4),amount));return i
 def cb_decide(self,p,u=None,d='approve'):self.db.execute("INSERT INTO cb_decisions(proposal,reviewer,decision,reason) VALUES(?,?,?,'Test decision')",(p,u or self.v,d))
 def company(self):
    self.set('company_fee_minor',1000);self.set('company_capital_minor',20000);a=self.fund_account();c=uid();self.db.execute('INSERT INTO companies(id,founder,name,name_key,account_id,idempotency_key,tariff_version,fee,capital) VALUES(?,?,?,?,?,?,1,1000,20000)',(c,self.u,'Company','company',a,uid()));self.db.execute("INSERT INTO settlement_batches(id,event_type,actor,pairs) VALUES(?,'company_formation',?,?)",(c,self.u,json.dumps([dict(id=uid(),book='velora',currency='SIM:VLR',debit=self.a,credit=d,amount=n) for d,n in [('00000000-0000-4000-8000-000000000005',1000),(a,20000)]])));return c,a
 def issue(self,c,supply=1000,version=2):self.set('share_listing_fee_minor',500);self.set('share_tariff_version',2);self.db.execute('INSERT INTO share_issuers(company,supply,fee,tariff_version,operation) VALUES(?,?,500,?,?)',(c,supply,version,uid()))
 def offer(self,c,kind='primary',q=100,p=100,u=None):
    i=uid();self.db.execute("INSERT INTO share_offers(id,company,seller,kind,price,quantity,remaining,status) VALUES(?,?,?,?,?,?,?,'open')",(i,c,u or self.u,kind,p,q,q));return i
 def buy(self,o,q=50,p=100,u=None):
    i=uid();self.db.execute('INSERT INTO share_trades(id,offer,company,buyer,seller,kind,quantity,price,total) SELECT ?,id,company,?,seller,kind,?,?,? FROM share_offers WHERE id=?',(i,u or self.v,q,p,q*p,o));return i
 def distribute(self,c,n=1,u=None):
    i=uid();self.db.execute('INSERT INTO share_distributions(id,company,actor,per_unit,total) SELECT ?,company,?,?,supply*? FROM share_issuers WHERE company=?',(i,u or self.u,n,n,c));return i
 def fx_wallet(self,u,c='SIM:NVA'):
    i=uid();self.db.execute("INSERT INTO accounts(id,book,currency,owner_id,kind) VALUES(?,'velora',?,?,'deposit')",(i,c,u));return i
 def order(self,u,src,dst,s='buy',p=210,q=10,market='NVA-VLR',tif='GTC'):
    i=uid();h=self.fund_account(self.scalar('SELECT currency FROM accounts WHERE id=?',src));self.db.execute("INSERT INTO fx_orders(id,actor,idem,market,side,tif,price,lots,remaining,source,destination,hold,status) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,'open')",(i,u,uid(),market,s,tif,p,q,q,src,dst,h));return i,h
 def fill(self,taker,maker=None,q=None,p=None):
    m=self.db.execute('SELECT market,side,price,remaining FROM fx_orders WHERE id=?',(taker,)).fetchone();market,side,limit,n=m
    if maker is None:maker=self.scalar("SELECT id FROM fx_orders WHERE market=? AND side<>? AND status='open' AND (CASE WHEN ?='buy' THEN price<=? ELSE price>=? END) ORDER BY CASE WHEN ?='buy' THEN price ELSE -price END,seq LIMIT 1",market,side,side,limit,limit,side)
    price,lots=self.db.execute('SELECT price,remaining FROM fx_orders WHERE id=?',(maker,)).fetchone();i=uid();self.db.execute('INSERT INTO fx_trades(id,market,maker,taker,price,lots) VALUES(?,?,?,?,?,?)',(i,market,maker,taker,p or price,q or min(n,lots)));return i
 def release(self,o,u=None):self.db.execute('INSERT INTO fx_releases(order_id,actor,id) VALUES(?,?,?)',(o,u or self.u,uid()))
 def test_bank_terms_and_escrow(self):
    self.reduce_tariffs();i,a,b=self.submit();self.assertEqual((self.bal(self.a),self.bal(a),self.bal(b)),(74000,20000,5000));self.assertEqual(self.scalar('SELECT count(*) FROM journal WHERE correlation=?',i),3)
 def test_bank_default_unaffordable(self):
    with self.assertRaises(sqlite3.IntegrityError):self.submit(v=1)
    self.assertEqual(self.bal(self.a),100000)
 def test_bank_version(self):
    self.reduce_tariffs()
    with self.assertRaises(sqlite3.IntegrityError):self.submit(v=1)
 def test_bank_ownership(self):
    self.reduce_tariffs()
    with self.assertRaises(sqlite3.IntegrityError):self.submit(src=self.b)
 def test_bank_name_duplicate(self):
    self.reduce_tariffs();self.submit()
    with self.assertRaises(sqlite3.IntegrityError):self.submit('TEST BANK')
 def test_cancel_fee_retained(self):
    self.reduce_tariffs();i,a,b=self.submit();self.decide(i,'cancel',self.u);self.assertEqual((self.bal(self.a),self.bal(a),self.bal(b)),(99000,0,0));self.assertEqual(self.scalar('SELECT status FROM bank_applications WHERE id=?',i),'cancelled')
 def test_reject_fee_retained(self):
    self.reduce_tariffs();i,a,b=self.submit();self.db.execute('INSERT INTO regulator_members(user_id) VALUES(?)',(self.v,));self.decide(i,'reject');self.assertEqual((self.bal(self.a),self.bal(a),self.bal(b)),(99000,0,0))
 def test_no_self_review(self):
    self.reduce_tariffs();i,_,_=self.submit();self.db.execute('INSERT INTO regulator_members(user_id) VALUES(?)',(self.u,))
    with self.assertRaises(sqlite3.IntegrityError):self.decide(i,u=self.u)
 def test_no_unauthorized_review(self):
    self.reduce_tariffs();i,_,_=self.submit()
    with self.assertRaises(sqlite3.IntegrityError):self.decide(i)
 def test_activate_three_books(self):
    bank,a,b=self.activated();self.assertEqual((self.bal(a),self.bal(b)),(0,5000));self.assertEqual(self.scalar('SELECT reserve_minor FROM bank_reserve_report WHERE id=?',bank),20000);self.assertEqual(self.scalar('SELECT status FROM institution_licenses WHERE institution_id=? AND kind=\'deposit\'',bank),'active');self.assertEqual(self.scalar("SELECT sum(amount) FROM postings WHERE book=?",bank),0)
 def test_final_cannot_cancel(self):
    bank,_,_=self.activated()
    with self.assertRaises(sqlite3.IntegrityError):self.decide(bank[5:],'cancel',self.u)
 def test_management_privacy(self):
    bank,_,_=self.activated();self.db.execute("INSERT INTO bank_staff(bank,user_id,role,status,version) VALUES(?,?,'analyst','invited',1)",(bank,self.w));self.assertEqual(len(self.query('managed_banks',self.w)['invitations']),1);self.assertEqual(self.query('managed_banks',self.v)['items'],[]);self.db.execute("UPDATE bank_staff SET status='active',version=2 WHERE bank=? AND user_id=?",(bank,self.w));d=self.query('managed_bank',bank,'analyst');self.assertIsNotNone(d['report']);self.assertIsNone(d['staff']);self.assertIsNone(d['drafts']);self.assertEqual(self.query('managed_bank',bank,'owner')['capital_registry']['initial_capital_minor'],'20000')
 def test_draft_bounds(self):
    bank,_,_=self.activated();d=uid();self.db.execute("INSERT INTO bank_product_drafts VALUES(?,?,1,'saving','Custom deposit',775,90,1000,200000,0)",(bank,d));self.assertEqual(self.query('managed_bank',bank,'product_manager')['drafts'][0]['rate_bps'],775)
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE bank_product_drafts SET min_minor=300000 WHERE id=?',(d,))
 def test_cb_policy(self):
    self.cb_roles();p=self.proposal();self.cb_decide(p);self.assertEqual(self.scalar("SELECT key_bps FROM cb_policy WHERE cb='cb-vlr'"),600);self.assertEqual(self.scalar("SELECT count(*) FROM cb_policy_history WHERE cb='cb-vlr'"),2)
 def test_cb_wrong_role(self):
    with self.assertRaises(sqlite3.IntegrityError):self.proposal()
 def test_cb_stale(self):
    self.cb_roles();p=self.proposal();q=self.proposal();self.cb_decide(p)
    with self.assertRaises(sqlite3.IntegrityError):self.cb_decide(q)
 def test_cb_privacy(self):
    self.cb_roles();self.db.execute("INSERT INTO cb_members VALUES('cb-vlr',?,'proposer')",(self.w,));self.proposal();self.assertEqual(self.query('cb_snapshot',self.w)['proposals'],[]);self.assertEqual(len(self.query('cb_snapshot',self.v)['proposals']),1)
 def test_cb_issue_withdraw_all_currencies(self):
    for cb in ('cb-vlr','cb-nva','cb-eln'):
     self.cb_roles(cb);f=self.scalar('SELECT fund FROM cb_facilities WHERE cb=?',cb);p=self.proposal('issue',12345,cb=cb);self.cb_decide(p);self.assertEqual(self.bal(f),12345);p=self.proposal('withdraw',2345,cb=cb);self.cb_decide(p);self.assertEqual(self.bal(f),10000)
 def test_cb_daily_cap(self):
    self.cb_roles();self.db.execute("UPDATE cb_policy SET daily_issue_cap=1000 WHERE cb='cb-vlr'");self.cb_decide(self.proposal('issue',700));p=self.proposal('issue',301)
    with self.assertRaises(sqlite3.IntegrityError):self.cb_decide(p)
 def test_cb_unfunded_withdraw(self):
    self.cb_roles();p=self.proposal('withdraw',1)
    with self.assertRaises(sqlite3.IntegrityError):self.cb_decide(p)
 def test_share_issue_paid(self):
    c,a=self.company();self.issue(c);self.assertEqual(self.bal(a),19500);self.assertEqual(self.scalar('SELECT sum(units) FROM share_holdings WHERE company=?',c),1000)
 def test_share_stale_tariff(self):
    c,a=self.company()
    with self.assertRaises(sqlite3.IntegrityError):self.issue(c,version=1)
    self.assertEqual(self.bal(a),20000)
 def test_share_reserve(self):
    c,_=self.company();self.issue(c);self.offer(c,q=1000)
    with self.assertRaises(sqlite3.IntegrityError):self.offer(c,q=1)
 def test_share_primary_and_secondary(self):
    c,a=self.company();self.issue(c);o=self.offer(c);self.buy(o);self.assertEqual((self.bal(a),self.bal(self.b)),(24500,95000));o=self.offer(c,'secondary',50,110,self.v);self.buy(o,25,110,self.w);self.assertEqual((self.bal(self.b),self.bal(self.c)),(97750,97250));self.assertEqual(self.scalar('SELECT sum(units) FROM share_holdings WHERE company=?',c),1000)
 def test_share_self_trade(self):
    c,_=self.company();self.issue(c);o=self.offer(c)
    with self.assertRaises(sqlite3.IntegrityError):self.buy(o,u=self.u)
 def test_share_price_confirmation(self):
    c,_=self.company();self.issue(c);o=self.offer(c)
    with self.assertRaises(sqlite3.IntegrityError):self.buy(o,p=99)
 def test_share_capital_distribution(self):
    c,a=self.company();self.issue(c);self.buy(self.offer(c));d=self.distribute(c,4);self.assertEqual(self.bal(a),20500);self.assertEqual(self.scalar('SELECT sum(amount) FROM share_distribution_lines WHERE distribution=?',d),4000);self.assertEqual(self.scalar('SELECT count(*) FROM journal WHERE correlation=?',d),2)
    with self.assertRaises(sqlite3.IntegrityError):self.distribute(c,1)
 def test_distribution_ownership(self):
    c,_=self.company();self.issue(c);self.buy(self.offer(c))
    with self.assertRaises(sqlite3.IntegrityError):self.distribute(c,1,self.v)
 def test_share_private_trades(self):
    c,_=self.company();self.issue(c);self.buy(self.offer(c));self.assertEqual(len(self.query('shares',self.v)['trades']),1);self.assertEqual(self.query('shares',self.w)['trades'],[])
 def test_fx_genesis_and_no_fake_volume(self):
    self.assertEqual(self.scalar('SELECT count(*) FROM fx_trades'),0);self.assertEqual(self.scalar('SELECT count(*) FROM fx_orders'),4);self.assertEqual(self.query('fx_book','NVA-VLR')['bids'][0]['price'],'195')
 def test_fx_buy_price_improvement(self):
    w=self.fx_wallet(self.u);o,h=self.order(self.u,self.a,w);self.fill(o);self.assertEqual((self.bal(self.a),self.bal(w),self.bal(h)),(97950,1000,0));self.assertEqual(self.scalar('SELECT status FROM fx_orders WHERE id=?',o),'filled');self.assertEqual(self.query('fx_candles','NVA-VLR')['items'][0]['volume_lots'],'10')
 def test_fx_sell(self):
    w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w);self.fill(o);s,h=self.order(self.u,w,self.a,'sell',190,5);self.fill(s);self.assertEqual((self.bal(w),self.bal(h),self.bal(self.a)),(500,0,98925))
 def test_fx_unfilled_release(self):
    w=self.fx_wallet(self.u);o,h=self.order(self.u,self.a,w,p=190,q=100);self.assertEqual(self.bal(h),19000);self.release(o);self.assertEqual((self.bal(self.a),self.bal(h)),(100000,0))
 def test_fx_wrong_owner(self):
    w=self.fx_wallet(self.u)
    with self.assertRaises(sqlite3.IntegrityError):self.order(self.u,self.b,w)
 def test_fx_cancel_wrong_owner(self):
    w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w,p=190)
    with self.assertRaises(sqlite3.IntegrityError):self.release(o,self.v)
 def test_fx_self_trade(self):
    w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w);self.fill(o);s,_=self.order(self.u,w,self.a,'sell',200,5);b,_=self.order(self.u,self.a,w,'buy',200,5)
    with self.assertRaises(sqlite3.IntegrityError):self.fill(b,s)
 def test_fx_matching_priority(self):
    w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w);self.fill(o);s,_=self.order(self.u,w,self.a,'sell',203,5);x=self.fx_wallet(self.v);b,_=self.order(self.v,self.b,x,'buy',210,5);seed=self.scalar("SELECT id FROM fx_orders WHERE market='NVA-VLR' AND side='sell' AND actor IS NULL")
    with self.assertRaises(sqlite3.IntegrityError):self.fill(b,seed)
    self.fill(b,s);self.assertEqual(self.bal(x),500)
 def test_fx_private_orders_and_watch(self):
    w=self.fx_wallet(self.u);self.order(self.u,self.a,w,p=190);self.assertEqual(self.query('fx_orders',self.v)['items'],[]);self.set('market_watchlist_limit',1);self.db.execute("INSERT INTO market_watchlist VALUES(?,'NVA-VLR')",(self.u,))
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO market_watchlist VALUES(?,'ELN-VLR')",(self.u,))
 def test_fx_order_limit_dynamic(self):
    w=self.fx_wallet(self.u);self.set('fx_user_order_limit',1);self.order(self.u,self.a,w,p=190)
    with self.assertRaises(sqlite3.IntegrityError):self.order(self.u,self.a,w,p=190)
 def test_upgrade_preserves_prior_journal(self):
    db=connect(pathlib.Path(self.tmp.name)/'upgrade');
    try:
     for m in MIG[:11]:db.executescript(m.read_text())
     u,a=register(db,'legacy',b'l'*32);before=db.execute('SELECT * FROM journal ORDER BY id').fetchall()
     for m in MIG[11:]:db.executescript(m.read_text())
     old_ids={r[0] for r in before};self.assertEqual([r for r in db.execute('SELECT * FROM journal ORDER BY id') if r[0] in old_ids],before);self.assertEqual(db.execute('SELECT balance FROM account_balances WHERE id=?',(a,)).fetchone()[0],100000);backup.verify(db)
    finally:db.close()
 def test_concurrent_share_purchase(self):
    c,_=self.company();self.issue(c);o=self.offer(c,q=50)
    def run(u):
     db=connect(self.path)
     try:
      db.execute('BEGIN IMMEDIATE');db.execute('INSERT INTO share_trades(id,offer,company,buyer,seller,kind,quantity,price,total) SELECT ?,id,company,?,seller,kind,50,100,5000 FROM share_offers WHERE id=?',(uid(),u,o));db.execute('COMMIT');return True
     except sqlite3.IntegrityError:db.execute('ROLLBACK');return False
     finally:db.close()
    with concurrent.futures.ThreadPoolExecutor(2) as ex:results=list(ex.map(run,[self.v,self.w]))
    self.assertEqual(sum(results),1);self.assertEqual(self.scalar('SELECT remaining FROM share_offers WHERE id=?',o),0)
 def test_backup_new_products(self):
    self.activated();self.cb_roles('cb-eln');self.cb_decide(self.proposal('issue',500,cb='cb-eln'));c,a=self.company();self.issue(c);self.buy(self.offer(c));self.distribute(c,1);w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w);self.fill(o);path=pathlib.Path(self.tmp.name)/'backup';backup.backup(self.path,path);db=connect(path)
    try:backup.verify(db);self.assertEqual(db.execute('SELECT count(*) FROM fx_trades').fetchone()[0],1)
    finally:db.close()
 def test_backup_detects_share_supply_damage(self):
    c,_=self.company();self.issue(c);self.db.execute('UPDATE share_holdings SET units=units-1 WHERE company=?',(c,))
    with self.assertRaisesRegex(ValueError,'share issuance'):backup.verify(self.db)
 def test_backup_detects_fx_hold_damage(self):
    w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w,p=190);self.db.execute('UPDATE fx_orders SET remaining=remaining-1 WHERE id=?',(o,))
    with self.assertRaisesRegex(ValueError,'FX hold'):backup.verify(self.db)
 def test_cb_dynamic_operation_limit(self):
    self.cb_roles();self.set('cb_operation_max_minor',500)
    with self.assertRaises(sqlite3.IntegrityError):self.proposal('issue',501)
    self.cb_decide(self.proposal('issue',500))
 def test_fx_partial_fill_preserves_remaining_reserve(self):
    w=self.fx_wallet(self.u);o,_=self.order(self.u,self.a,w,p=210,q=10);self.fill(o);s,_=self.order(self.u,w,self.a,'sell',200,5);w2=self.fx_wallet(self.v);b,h=self.order(self.v,self.b,w2,'buy',200,10);self.fill(b,s);self.assertEqual((self.bal(w2),self.bal(h)),(500,1000));self.assertEqual(self.scalar('SELECT remaining FROM fx_orders WHERE id=?',b),5);backup.verify(self.db)
if __name__=='__main__':unittest.main()
