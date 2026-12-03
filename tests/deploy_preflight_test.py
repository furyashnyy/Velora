import importlib.util,tempfile,unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('preflight',Path(__file__).resolve().parents[1]/'scripts/deploy-preflight-postgres-legacy.py');p=importlib.util.module_from_spec(spec);spec.loader.exec_module(p)
class PreflightTests(unittest.TestCase):
    def setUp(self):self.env={'POSTGRES_DB':'velora','POSTGRES_USER':'velora','POSTGRES_PASSWORD':'a'*64,'RUNTIME_DB_PASSWORD':'b'*64,'APP_ENV':'development','ALLOWED_HOSTS':'localhost:8080,127.0.0.1:8080','VELORA_MFA_KEY':'c'*64}
    def check_error(self,key,value):self.env[key]=value;self.assertTrue(any(x.startswith(key) for x in p.check(self.env)[0]))
    def test_valid(self):self.assertEqual(p.check(self.env),([],[]))
    def test_missing_password(self):self.check_error('POSTGRES_PASSWORD','')
    def test_unsafe_password(self):self.check_error('POSTGRES_PASSWORD','x@y:z')
    def test_password_separation(self):self.check_error('RUNTIME_DB_PASSWORD','a'*64)
    def test_role_separation(self):self.check_error('POSTGRES_USER','velora_runtime')
    def test_hosts(self):self.check_error('ALLOWED_HOSTS','https://bad.example')
    def test_host_port(self):self.check_error('ALLOWED_HOSTS','localhost:99999')
    def test_duplicate_hosts(self):self.check_error('ALLOWED_HOSTS','localhost,LOCALHOST')
    def test_mfa_key(self):self.check_error('VELORA_MFA_KEY','0'*64)
    def test_mfa_warning(self):self.env.pop('VELORA_MFA_KEY');self.assertIn('VELORA_MFA_KEY',p.check(self.env)[1][0])
    def test_slots(self):self.check_error('VELORA_PASSWORD_SLOTS','99')
    def test_retired_owner_flags_do_not_configure_admin_access(self):
        self.env.update(TELEGRAM_OWNER_IDS='-1',TELEGRAM_ADMIN_IDS='42',VELORA_OWNER_RECOVERY='1')
        failures,warnings=p.check(self.env)
        self.assertEqual(failures,[])
        for key in ('TELEGRAM_OWNER_IDS','TELEGRAM_ADMIN_IDS','VELORA_OWNER_RECOVERY'):
            self.assertTrue(any(x.startswith(key+': ignored') for x in warnings))
    def test_mini_origin(self):self.check_error('TELEGRAM_MINI_ORIGIN','https://example.invalid/path')
    def test_db_override(self):self.check_error('DATABASE_URL','postgresql://test')
    def test_duplicate_env(self):
        with tempfile.TemporaryDirectory() as d:
            f=Path(d)/'.env';f.write_text('APP_ENV=development\nAPP_ENV=production\n');self.assertRaisesRegex(ValueError,'duplicate',p.read_env,f)
    def test_no_interpolation(self):
        with tempfile.TemporaryDirectory() as d:
            f=Path(d)/'.env';f.write_text('POSTGRES_PASSWORD=${SECRET}\n');self.assertRaisesRegex(ValueError,'literal',p.read_env,f)
if __name__=='__main__':unittest.main()
