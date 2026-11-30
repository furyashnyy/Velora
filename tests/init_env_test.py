import importlib.util, os, pathlib, subprocess, sys, tempfile, unittest
ROOT=pathlib.Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('preflight',ROOT/'scripts/deploy-preflight-postgres-legacy.py');p=importlib.util.module_from_spec(spec);spec.loader.exec_module(p)
class InitEnvTests(unittest.TestCase):
    def run_init(self,path,*args):return subprocess.run([sys.executable,str(ROOT/'scripts/init-env-postgres-legacy.py'),'--output',str(path),*args],capture_output=True,text=True)
    def test_domain(self):
        with tempfile.TemporaryDirectory() as d:
            path=pathlib.Path(d)/'.env';r=self.run_init(path,'--domain','arnos.dev');self.assertEqual(r.returncode,0,r.stderr);e=p.read_env(path);self.assertEqual(p.check(e)[0],[]);self.assertEqual(e['ALLOWED_HOSTS'],'arnos.dev');self.assertEqual(e['APP_ENV'],'production');self.assertEqual(e['BANK_HOST'],'');self.assertEqual(e['LANDING_HOST'],'');self.assertEqual(e['VELORA_DB_CONNECTIONS'],'4');self.assertEqual(e['VELORA_PASSWORD_SLOTS'],'1');self.assertEqual(e['TELEGRAM_BOT_TOKEN'],'');self.assertEqual(e['TELEGRAM_MINI_ORIGIN'],'');self.assertEqual(len({e[k] for k in ('POSTGRES_PASSWORD','RUNTIME_DB_PASSWORD','VELORA_MFA_KEY')}),3)
            if os.name=='posix':self.assertEqual(path.stat().st_mode&0o777,0o600)
            for k in ('POSTGRES_PASSWORD','RUNTIME_DB_PASSWORD','VELORA_MFA_KEY'):self.assertNotIn(e[k],r.stdout+r.stderr)
    def test_two_domains(self):
        with tempfile.TemporaryDirectory() as d:
            path=pathlib.Path(d)/'.env';r=self.run_init(path,'--domain','arnos.dev','--bank-host','bank.arnos.dev');self.assertEqual(r.returncode,0,r.stderr);e=p.read_env(path);self.assertEqual(p.check(e)[0],[]);self.assertEqual(e['ALLOWED_HOSTS'],'arnos.dev,bank.arnos.dev');self.assertEqual(e['BANK_HOST'],'bank.arnos.dev');self.assertEqual(e['LANDING_HOST'],'arnos.dev')
    def test_invalid_bank_host(self):
        with tempfile.TemporaryDirectory() as d:
            path=pathlib.Path(d)/'.env';self.assertNotEqual(self.run_init(path,'--domain','arnos.dev','--bank-host','arnos.dev').returncode,0);self.assertFalse(path.exists())
    def test_no_overwrite(self):
        with tempfile.TemporaryDirectory() as d:
            f=pathlib.Path(d)/'.env';f.write_text('keep');self.assertNotEqual(self.run_init(f,'--domain','arnos.dev').returncode,0);self.assertEqual(f.read_text(),'keep')
    def test_bad_domain(self):
        with tempfile.TemporaryDirectory() as d:
            f=pathlib.Path(d)/'.env';self.assertNotEqual(self.run_init(f,'--domain','https://arnos.dev').returncode,0);self.assertFalse(f.exists())
    def test_owner_without_bot(self):
        with tempfile.TemporaryDirectory() as d:
            f=pathlib.Path(d)/'.env';self.assertNotEqual(self.run_init(f,'--owner-ids','123').returncode,0);self.assertFalse(f.exists())
if __name__=='__main__':unittest.main()
