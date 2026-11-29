#!/usr/bin/env python3
"""Local stdlib tests for QA scripts. No network, toolchain, server or production credentials."""
import importlib.util, io, json, os, sys, tempfile, unittest, urllib.error
from pathlib import Path
from unittest.mock import patch
ROOT=Path(__file__).resolve().parents[1]
def load(name):
    spec=importlib.util.spec_from_file_location(name,ROOT/'scripts'/f'{name}.py')
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module);return module
panel=load('panel-check');telegram=load('telegram-check')
TOKEN='123456:abcdefghijklmnopqrstuvwx' # deliberately synthetic
class Opener:
    def __init__(self,*responses):self.responses=list(responses);self.methods=[]
    def open(self,request,timeout):
        self.methods.append(request.full_url.rsplit('/',1)[1]);r=self.responses.pop(0)
        if isinstance(r,Exception):raise r
        return io.BytesIO(r if isinstance(r,bytes) else json.dumps(r).encode())
def ok(result):return {'ok':True,'result':result}
ME=ok({'id':123456,'is_bot':True,'username':'VeloraTestBot'})
class TelegramTests(unittest.TestCase):
    def test_format(self):
        self.assertTrue(telegram.valid_token(TOKEN));self.assertFalse(telegram.valid_token(''));self.assertFalse(telegram.valid_token('a:'+TOKEN));self.assertFalse(telegram.valid_token(TOKEN+'\n'))
    def test_pass_no_polling(self):
        o=Opener(ME,ok({'url':''}));self.assertTrue(telegram.check(TOKEN,o)[0]);self.assertEqual(o.methods,['getMe','getWebhookInfo'])
    def test_webhook_conflict(self):
        self.assertFalse(telegram.check(TOKEN,Opener(ME,ok({'url':'https://example.invalid/secret'})))[0])
    def test_bad_identity(self):
        self.assertFalse(telegram.check(TOKEN,Opener(ok({'id':1,'is_bot':False,'username':'test'})))[0])
    def test_invalid_webhook(self):self.assertFalse(telegram.check(TOKEN,Opener(ME,ok({})))[0])
    def test_unauthorized(self):
        error=urllib.error.HTTPError('https://api.telegram.org/bot'+TOKEN,401,'invalid',None,None)
        result=telegram.check(TOKEN,Opener(error));self.assertFalse(result[0]);self.assertIn('401',result[1]);self.assertNotIn(TOKEN,result[1])
    def test_network_redaction(self):
        result=telegram.check(TOKEN,Opener(OSError(TOKEN)));self.assertFalse(result[0]);self.assertNotIn(TOKEN,result[1])
    def test_invalid_json(self):self.assertFalse(telegram.check(TOKEN,Opener(b'not json'))[0])
    def test_large_response(self):self.assertFalse(telegram.check(TOKEN,Opener(b'a'*65537))[0])
    def test_malformed_envelope(self):self.assertFalse(telegram.check(TOKEN,Opener({'ok':False,'description':TOKEN}))[0])
    def test_method_allowlist(self):
        with self.assertRaises(ValueError):telegram.call(TOKEN,'deleteWebhook',Opener())
    def test_no_redirect(self):self.assertIsNone(telegram.NoRedirect().redirect_request(None,None,302,None,None,'https://example.invalid'))
class PanelTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.root=Path(self.tmp.name);self.work=self.root/'work';self.work.mkdir();self.art=self.root/'art';self.art.mkdir()
        self.patches=[patch.object(panel,'ROOT',self.root),patch.object(panel,'WORK',self.work),patch.object(panel,'ART',self.art)]
        for p in self.patches:p.start()
    def tearDown(self):
        for p in self.patches:p.stop()
        self.tmp.cleanup()
    def test_clean_env(self):
        with patch.dict(os.environ,{'DATABASE_URL':'secret','MIGRATION_DATABASE_URL':'secret','PGPASSWORD':'secret','TELEGRAM_BOT_TOKEN':TOKEN,'VELORA_MFA_KEY':'secret','ALLOW_DISPOSABLE_X':'1','CARGO_BUILD_JOBS':'99','PATH':'/usr/bin'}):
            env=panel.clean_env();self.assertEqual(env['PATH'],'/usr/bin')
            for k in ('DATABASE_URL','MIGRATION_DATABASE_URL','PGPASSWORD','TELEGRAM_BOT_TOKEN','VELORA_MFA_KEY','ALLOW_DISPOSABLE_X','CARGO_BUILD_JOBS'):self.assertNotIn(k,env)
    def test_build_constraints(self):
        env=panel.build_env();self.assertEqual(env['CARGO_BUILD_JOBS'],'1');self.assertEqual(env['CARGO_INCREMENTAL'],'0');self.assertEqual(env['CARGO_PROFILE_DEV_DEBUG'],'0');self.assertEqual(env['CARGO_PROFILE_DEV_CODEGEN_UNITS'],'1');self.assertTrue(Path(env['CARGO_HOME']).is_relative_to(self.work));self.assertTrue(Path(env['CARGO_TARGET_DIR']).is_relative_to(self.work))
    def test_allocated_hardlink(self):
        p=self.root/'a';p.write_bytes(b'a'*4096);before=panel.allocated(self.root);os.link(p,self.root/'b');self.assertEqual(before,panel.allocated(self.root))
    def test_disk_cap(self):
        with patch.object(panel,'SOFT',0):
            with self.assertRaisesRegex(RuntimeError,'disk soft limit'):panel.guard()
    def test_free_reserve(self):
        with patch.object(panel,'RESERVE',10**30):
            with self.assertRaisesRegex(RuntimeError,'disk soft limit'):panel.guard()
    def test_manifest_missing(self):
        with self.assertRaisesRegex(RuntimeError,'successful build'):panel.verified_binary()
    def test_manifest_tamper(self):
        import hashlib
        (self.root/'Cargo.toml').write_text('[workspace.package]\nversion = "0.22.0"\n')
        (self.root/'Cargo.lock').write_text('fixture')
        b=self.art/'velora-server';b.write_bytes(b'test fixture')
        (self.art/'velora-terminal').write_bytes(b'terminal fixture')
        (self.art/'Cargo.lock').write_bytes((self.root/'Cargo.lock').read_bytes())
        entries=[{'name':p.name,'bytes':p.stat().st_size,'sha256':hashlib.sha256(p.read_bytes()).hexdigest()} for p in self.art.iterdir()]
        (self.art/'build-manifest.json').write_text(json.dumps({'version':'0.22.0','workspace_tests':'PASS','source_sha256':panel.ci.source_digest(self.root),'files':entries}))
        self.assertEqual(panel.verified_binary(),b);b.write_bytes(b'tampered')
        with self.assertRaisesRegex(RuntimeError,'manifest mismatch'):panel.verified_binary()

    def test_process_failure(self):
        with self.assertRaisesRegex(RuntimeError,'exit 7'):panel.run([sys.executable,'-c','raise SystemExit(7)'],panel.clean_env(),timeout=10,label='fixture fail')
    def test_capture(self):self.assertEqual(panel.run([sys.executable,'-c','print("hello")'],panel.clean_env(),capture=True,timeout=10,label='fixture output'),'hello')
    def test_timeout(self):
        with self.assertRaisesRegex(RuntimeError,'timed out'):panel.run([sys.executable,'-c','import time; time.sleep(20)'],panel.clean_env(),timeout=0.1,label='fixture timeout')
if __name__=='__main__':unittest.main(verbosity=2)
