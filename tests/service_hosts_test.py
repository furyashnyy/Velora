import importlib.util
import pathlib
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('velora_preflight', ROOT/'scripts/deploy-preflight.py')
preflight = importlib.util.module_from_spec(spec)
spec.loader.exec_module(preflight)

class ServiceHostsTest(unittest.TestCase):
    def config(self):
        return dict(APP_ENV='development', SQLITE_PATH='/var/lib/velora/velora.sqlite3',
                    ALLOWED_HOSTS='example.test,bank.example.test,pay.example.test',
                    BANK_HOST='bank.example.test', LANDING_HOST='example.test')

    def test_allowed_optional_host(self):
        env = self.config() | {'PAY_HOST': 'pay.example.test'}
        self.assertEqual(preflight.check(env)[0], [])

    def test_unknown_duplicate_and_unpaired_hosts(self):
        for changed, expected in [
            ({'PAY_HOST': 'unknown.example.test'}, 'in ALLOWED_HOSTS'),
            ({'PAY_HOST': 'BANK.example.test'}, 'distinct hostname'),
            ({'PAY_HOST': 'pay.example.test', 'BANK_HOST': '', 'LANDING_HOST': ''}, 'requires BANK_HOST'),
            ({'PAY_HOST': 'pay.example.test', 'MERCHANT_HOST': 'pay.example.test'}, 'distinct hostname'),
        ]:
            with self.subTest(changed=changed):
                self.assertIn(expected, '\n'.join(preflight.check(self.config() | changed)[0]))

    def test_generator_and_preflight_agree(self):
        with tempfile.TemporaryDirectory() as d:
            output = pathlib.Path(d)/'.env'
            result = subprocess.run([sys.executable, str(ROOT/'scripts/init-env.py'),
                '--output', str(output), '--domain', 'example.test', '--bank-host', 'bank.example.test',
                '--pay-host', 'pay.example.test', '--merchant-host', 'merchant.example.test',
                '--terminal-host', 'terminal.example.test', '--developers-host', 'dev.example.test'],
                capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            env = preflight.read_env(output)
            self.assertEqual(preflight.check(env)[0], [])
            self.assertEqual(env['ALLOWED_HOSTS'], 'example.test,bank.example.test,pay.example.test,merchant.example.test,terminal.example.test,dev.example.test')
            self.assertEqual(env['TERMINAL_HOST'], 'terminal.example.test')

if __name__ == '__main__':
    unittest.main()
