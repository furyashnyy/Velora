import importlib.util,os,sqlite3,tempfile,time,unittest
from pathlib import Path
from unittest.mock import patch
import sqlite_fixture as f
from sqlite_core_test import connect,register,uid
ROOT=Path(__file__).resolve().parents[1]
class FixtureTests(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory(prefix='velora-sqlite-qa-');self.dir=Path(self.tmp.name);self.path=self.dir/'test.sqlite3';self.nonce='a'*64
    self.db=connect(self.path);self.path.chmod(0o600);(self.dir/'.disposable').write_text(self.nonce);(self.dir/'.disposable').chmod(0o600)
    self.db.execute('PRAGMA journal_mode=WAL')
    for p in sorted((ROOT/'experiments/sqlite-core/migrations').glob('*.sql')):self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32)
    self.env=patch.dict(os.environ,dict(VELORA_DISPOSABLE_SQLITE=str(self.path),VELORA_DISPOSABLE_NONCE=self.nonce,SQLITE_PATH=str(self.path),APP_ENV='development'));self.env.start()
 def tearDown(self):self.env.stop();self.db.close();self.tmp.cleanup()
 def test_valid(self):self.assertEqual(f.target(),self.path);self.assertEqual(f.balance(self.a),100000);f.ledger()
 def test_missing_marker(self):
    (self.dir/'.disposable').unlink()
    with self.assertRaises(RuntimeError):f.target()
 def test_wrong_nonce(self):
    with patch.dict(os.environ,{'VELORA_DISPOSABLE_NONCE':'b'*64}):
      with self.assertRaises(RuntimeError):f.target()
 def test_prod_rejected(self):
    with patch.dict(os.environ,{'APP_ENV':'production'}):
      with self.assertRaises(RuntimeError):f.target()
 def test_db_mismatch(self):
    with patch.dict(os.environ,{'SQLITE_PATH':'/tmp/not-this-db'}):
      with self.assertRaises(RuntimeError):f.target()
 def test_nonprivate(self):
    self.path.chmod(0o644)
    with self.assertRaises(RuntimeError):f.target()
 def test_role_allowlist(self):
    with self.assertRaises(ValueError):f.role('users','alice')
    f.role('regulator_members','alice');f.role('support_agents','bob');f.cb_role('cb-vlr','reviewer','bob');self.assertEqual(self.db.execute('SELECT user_id FROM regulator_members').fetchone()[0],self.u)
 def test_missing_role_rolls_back(self):
    with self.assertRaises(RuntimeError):f.role('regulator_members','alice','missing')
    self.assertEqual(self.db.execute('SELECT count(*) FROM regulator_members').fetchone()[0],0)
 def test_tariff(self):
    version=self.db.execute("SELECT value FROM settings WHERE key='bank_tariff_version'").fetchone()[0];f.reduced_tariff();self.assertEqual(self.db.execute("SELECT value FROM settings WHERE key='bank_tariff_version'").fetchone()[0],version+1);self.assertEqual(self.db.execute("SELECT value FROM settings WHERE key='bank_fee_minor'").fetchone()[0],1000)
 def test_expire_request_guard(self):
    id=uid();self.db.execute('INSERT INTO money_requests(id,requester,payer,source,destination,amount,note) VALUES(?,?,?,?,?,100,?)',(id,self.u,self.v,self.b,self.a,'test'))
    q="SELECT sql FROM sqlite_schema WHERE name='money_request_change_guard'";before=self.db.execute(q).fetchone()[0];f.expire_request(id)
    self.assertEqual(self.db.execute(q).fetchone()[0],before);self.assertEqual(self.db.execute('SELECT visible_status FROM money_request_read WHERE id=?',(id,)).fetchone()[0],'expired')
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE money_requests SET amount=10 WHERE id=?',(id,))
    f.ledger()
 def test_expire_protection_guard(self):
    p=uid();label,price,version=self.db.execute("SELECT label,price,version FROM shop_products WHERE id='coffee'").fetchone()
    self.db.execute('INSERT INTO shop_purchases(id,actor,idem,product,product_label,version,quantity,unit_price,source) VALUES(?,?,?,?,?,?,?,?,?)',(p,self.u,uid(),'coffee',label,version,1,price,self.a))
    premium,coverage,days,v=self.db.execute('SELECT premium,coverage,days,term_version FROM protection_quotes WHERE purchase=?',(p,)).fetchone();i,h=uid(),uid();now=int(time.time())
    self.db.execute("INSERT INTO accounts(id,book,currency,kind) VALUES(?,'velora','SIM:VLR','fund')",(h,))
    self.db.execute("INSERT INTO protection_policies(id,owner_id,purchase,hold,source,term_version,premium,coverage,opened_at,expires_at,claim_seconds) VALUES(?,?,?,?,?,?,?,?,?,?,(SELECT value FROM settings WHERE key='protection_claim_seconds'))",(i,self.u,p,h,self.a,v,premium,coverage,now,now+days*86400))
    q="SELECT sql FROM sqlite_schema WHERE name='protection_policies_no_update'";before=self.db.execute(q).fetchone()[0];f.expire_policy(i);self.assertEqual(self.db.execute(q).fetchone()[0],before)
    self.assertEqual(self.db.execute('SELECT expires_at-opened_at,expires_at+claim_seconds<unixepoch() FROM protection_policies WHERE id=?',(i,)).fetchone(),(days*86400,1))
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE protection_policies SET premium=1 WHERE id=?',(i,))
    f.ledger()
 def test_clock_rollback(self):
    with self.assertRaises(RuntimeError):f.expire_request(uid())
    self.assertIsNotNone(self.db.execute("SELECT sql FROM sqlite_schema WHERE name='money_request_change_guard'").fetchone())
 def test_mini_seed_and_unlink(self):
    f.link('alice',123456);f.seed_mini('alice','local-test-token');self.assertEqual(f.mini_count('alice'),1);self.db.execute('DELETE FROM telegram_links WHERE user_id=?',(self.u,));self.assertEqual(f.mini_count('alice'),0)
 def test_schedule(self):
    before=f.schedule_payments();self.assertEqual(before,0);self.assertFalse(f.payment_cooldown());self.assertEqual(self.db.execute('SELECT count(*) FROM maintenance_schedules WHERE next_run_at<=unixepoch()').fetchone()[0],1)
 def test_readonly_ledger(self):
    spec=importlib.util.spec_from_file_location('ledger',ROOT/'scripts/check-ledger.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);self.assertTrue(m.check(self.path))
    missing=self.dir/'missing.db'
    with self.assertRaises(OSError):m.check(missing)
    self.assertFalse(missing.exists())
 def test_no_pg_fixture_skips(self):
    runner=(ROOT/'scripts/live-check.py').read_text();self.assertNotIn('PG_FIXTURES',runner)
    for p in (ROOT/'tests').glob('*_smoke.py'):
      self.assertNotIn('from regulation_smoke import sql',p.read_text(),p.name);self.assertNotIn('DO $$',p.read_text(),p.name)
if __name__=='__main__':unittest.main()
