import importlib.util
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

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

    def test_compose_http_ports_accept_defaults_and_reject_invalid_values(self):
        for key in ('VELORA_HTTP_PORT', 'VELORA_LOCAL_PORT'):
            for valid in ('', '1', '8080', '65535'):
                self.assertEqual(preflight.check(self.config() | {key: valid})[0], [])
            for invalid in ('0', '65536', '127.0.0.1:8080', '-1', '+80', '１２３'):
                self.assertTrue(any(error.startswith(key+':') for error in
                                    preflight.check(self.config() | {key: invalid})[0]))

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

    def test_sdk_public_checkout_urls(self):
        sys.path.insert(0, str(ROOT/'sdk/pay-python'))
        try:
            from velora_pay import VeloraPay
        finally:
            sys.path.pop(0)
        pid = '771762cb-5f8c-4365-9866-e9865436e2eb'
        api = 'https://api.example.test'
        pay = 'https://pay.example.test'
        key = 'vpos_' + 'a'*64
        cases = []
        for test_mode in (False, True):
            client = VeloraPay(api, key, test_mode=test_mode)
            path = ('/pay/test/' if test_mode else '/pay/') + pid
            clean = path.removeprefix('/pay')
            for url, expected in [(None, api+path), (path, api+path), (pay+clean, pay+clean), (pay+path, pay+path),
                                  (pay+'/unrelated', None), (pay+clean+'?extra=1', None)]:
                reply = dict(id=pid, checkout_path=path, checkout_url=url, test_mode=test_mode)
                cases.append([reply, expected])
                with self.subTest(test_mode=test_mode, url=url), patch.object(client, '_request', return_value=reply):
                    args = dict(amount_minor='500', description='test', idempotency_key=pid)
                    if expected is None:
                        with self.assertRaises(ValueError):
                            client.create_checkout(**args)
                    else:
                        self.assertEqual(client.create_checkout(**args)['checkout_url'], expected)
        script = """
import assert from 'node:assert/strict';
import {VeloraPay} from './sdk/pay-js/index.mjs';
const [api, key, cases] = process.argv.slice(1);
for (const [reply, expected] of JSON.parse(cases)) {
    globalThis.fetch = async () => ({ok:true, json:async () => reply});
    const client = new VeloraPay({baseUrl:api, deviceKey:key, testMode:reply.test_mode});
    const create = () => client.createCheckout({amountMinor:'500', description:'test', idempotencyKey:reply.id});
    if (expected === null) await assert.rejects(create);
    else assert.equal((await create()).checkoutUrl, expected);
}
"""
        subprocess.run(['node', '--input-type=module', '-e', script, api, key, json.dumps(cases)], cwd=ROOT, check=True)

if __name__ == '__main__':
    unittest.main()
