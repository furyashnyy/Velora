"""SQL/route/config checks, not a compiled HTTP test."""
import importlib.util,json,pathlib,re,sqlite3,subprocess,sys,tempfile,time,tomllib,unittest
from sqlite_core_test import connect,register,uid,transfer
ROOT=pathlib.Path(__file__).resolve().parents[1];CORE=ROOT/'experiments/sqlite-core';APP=ROOT/'apps/sqlite-server'
class Adapter(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'test';self.db=connect(self.path)
    for p in sorted((CORE/'migrations').glob('*.sql')):self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32)
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def report(self,actor,currency=None,account=None,direction=None,event=None,anchor=(None,None,None),n=25):return self.db.execute((APP/'queries/report_rows.sql').read_text(),(actor,0,currency,account,direction,event,*anchor,n)).fetchall()
 def test_report_owner(self):
    transfer(self.db,b'a'*32,uid(),self.a,self.b,123);self.assertEqual({r[1] for r in self.report(self.u)},{self.a});self.assertEqual(self.report(self.u,account=self.b),[])
 def test_report_filter(self):
    transfer(self.db,b'a'*32,uid(),self.a,self.b,123);self.assertEqual([r[5] for r in self.report(self.u,'SIM:VLR',direction='out',event='transfer')],[-123]);self.assertEqual(self.report(self.u,'SIM:NVA'),[])
 def test_report_cursor(self):
    for _ in range(4):transfer(self.db,b'a'*32,uid(),self.a,self.b,123)
    all_=self.report(self.u);first=self.report(self.u,n=2);r=first[-1];self.assertEqual(first+self.report(self.u,anchor=(r[6],r[0],r[1])),all_)
 def test_governance_private(self):
    q=(APP/'queries/governance.sql').read_text();v=json.loads(self.db.execute(q,(self.u,'cb-vlr')).fetchone()[0]);self.assertFalse(v['proposer']);self.assertFalse(v['reviewer']);self.assertEqual(v['items'],[])
    self.db.execute("INSERT INTO cb_members VALUES('cb-vlr',?,'proposer')",(self.u,));v=json.loads(self.db.execute(q,(self.u,'cb-vlr')).fetchone()[0]);self.assertTrue(v['proposer'])
 def test_scheduler_configurable(self):
    self.assertEqual(self.db.execute('SELECT count(*) FROM maintenance_schedules').fetchone()[0],5);self.db.execute("UPDATE maintenance_schedules SET period_seconds=120 WHERE name='payments'");self.assertEqual(self.db.execute("SELECT period_seconds FROM maintenance_schedules WHERE name='payments'").fetchone()[0],120)
 def test_scheduler_outcomes(self):
    self.db.execute("INSERT INTO maintenance_runs VALUES(?,'payments',1,2,'ok',0,NULL)",(uid(),));self.db.execute("INSERT INTO maintenance_runs VALUES(?,'payments',1,2,'retry',NULL,'database_error')",(uid(),))
    with self.assertRaises(sqlite3.IntegrityError):self.db.execute("INSERT INTO maintenance_runs VALUES(?,'payments',1,2,'ok',NULL,'database_error')",(uid(),))
 def test_scheduler_savepoint(self):
    self.db.execute('BEGIN IMMEDIATE');self.db.execute('SAVEPOINT maintenance_work');self.db.execute("UPDATE maintenance_schedules SET failures=3 WHERE name='payments'");self.db.execute('ROLLBACK TO maintenance_work');self.db.execute('RELEASE maintenance_work');self.db.execute("INSERT INTO maintenance_runs VALUES(?,'payments',1,2,'retry',NULL,'domain_error')",(uid(),));self.db.execute('COMMIT');self.assertEqual(self.db.execute("SELECT failures FROM maintenance_schedules WHERE name='payments'").fetchone()[0],0)
 def test_scheduler_upgrade(self):
    old=pathlib.Path(self.tmp.name)/'upgrade';db=connect(old)
    try:
      migrations=[p for p in sorted((CORE/'migrations').glob('*.sql')) if p.name[:4]<='0015']
      for p in migrations[:-1]:db.executescript(p.read_text())
      u,a=register(db,'prior',b'x'*32);prior=db.execute('SELECT * FROM ledger_pairs ORDER BY id').fetchall();db.executescript(migrations[-1].read_text());self.assertEqual(db.execute('SELECT * FROM ledger_pairs ORDER BY id').fetchall(),prior)
    finally:db.close()
class Config(unittest.TestCase):
 def test_routes_preserved(self):
    extract=lambda p: re.findall(r'\.route\("([^\"]+)",\s*((?:get|post)\([^)]*\)(?:\.post\([^)]*\))?)\)',p.read_text())
    old=extract(ROOT/'apps/backend/src/main.rs');new=extract(APP/'src/main.rs');self.assertGreater(len(old),130)
    def methods(routes):
      return {(path,method,handler) for path,spec in routes
              for method,handler in re.findall(r'(get|post)\(([^)]+)\)',spec)}
    retired={('/api/v1/shop/products','get','economy::shop'),
             ('/api/v1/shop/purchases','post','economy::buy')}
    old_methods,new_methods=methods(old),methods(new)
    # The public route is unchanged; the readiness implementation moved out of main.
    self.assertIn(('/healthz','get','health::route'),new_methods)
    old_methods.discard(('/healthz','get','health'))
    self.assertTrue(retired.issubset(old_methods))
    self.assertFalse(retired.intersection(new_methods))
    self.assertEqual(old_methods.difference(new_methods),retired)
    self.assertEqual(len(new),len({path for path,_ in new}))
    for path in ('/merchant','/terminal','/pay/{id}','/api/v1/transfers/quote','/api/v1/network/merchant-payments'):
      self.assertIn(path,dict(new))
 def test_default_workspace(self):
    ws=tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace'];self.assertIn('apps/sqlite-server',ws['members']);self.assertNotIn('apps/backend',ws['members']);self.assertIn('experiments/sqlite-core',ws['members'])
    for p in [APP/'Cargo.toml',CORE/'Cargo.toml']:self.assertNotIn('postgres',tomllib.loads(p.read_text())['dependencies']['sqlx']['features'])
 def test_env_no_postgres(self):
    spec=importlib.util.spec_from_file_location('preflight',ROOT/'scripts/deploy-preflight.py');pf=importlib.util.module_from_spec(spec);spec.loader.exec_module(pf)
    with tempfile.TemporaryDirectory() as d:
      path=pathlib.Path(d)/'.env';r=subprocess.run([sys.executable,str(ROOT/'scripts/init-env.py'),'--domain','example.invalid','--bank-host','bank.example.invalid','--output',str(path)],capture_output=True,text=True);self.assertEqual(r.returncode,0,r.stderr);e=pf.read_env(path);self.assertEqual(pf.check(e)[0],[]);self.assertEqual(e['APP_ENV'],'development');self.assertEqual(e['BANK_HOST'],'bank.example.invalid');self.assertEqual(e['ALLOWED_HOSTS'],'example.invalid,bank.example.invalid');self.assertNotIn('POSTGRES_PASSWORD',e);self.assertEqual(len(e['VELORA_MFA_KEY']),64);self.assertTrue(pf.check(e|{'POSTGRES_PASSWORD':'legacy'})[0]);self.assertTrue(pf.check(e|{'APP_ENV':'production'})[0]);self.assertTrue(pf.check(e|{'SQLITE_PATH':'/tmp/test.db'})[0])
if __name__=='__main__':unittest.main()
