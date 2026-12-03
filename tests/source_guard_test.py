import importlib.util, json, os, tempfile, unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
def load(name):
    spec=importlib.util.spec_from_file_location(name,ROOT/'scripts'/f'{name}.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
source=load('source-guard');ci=load('ci-check');verify=load('verify-build')
class SourceTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.root=Path(self.tmp.name)
        (self.root/'Cargo.toml').write_text('[workspace.package]\nversion="0.22.0"\n');(self.root/'Cargo.lock').write_text('fixture')
    def tearDown(self):self.tmp.cleanup()
    def test_order_and_repeatable(self):
        (self.root/'z').write_bytes(b'z');(self.root/'a').write_bytes(b'a')
        entries=source.inventory(self.root);self.assertEqual(entries,source.inventory(self.root));self.assertEqual([x['path'] for x in entries],sorted(x['path'] for x in entries))
    def test_linked_worktree_marker_does_not_change_manifest(self):
        before=source.inventory(self.root)
        (self.root/'.git').write_text('gitdir: /example/repository/.git/worktrees/review\n')
        self.assertEqual(source.inventory(self.root),before)
    def test_change(self):
        a=source.inventory(self.root);(self.root/'Cargo.lock').write_text('changed');self.assertNotEqual(a,source.inventory(self.root))
    def test_private_env(self):
        (self.root/'.env').write_text('secret');self.assertRaisesRegex(ValueError,'private/generated',source.inventory,self.root)
    def test_example_allowed(self):
        (self.root/'.env.example').write_text('TELEGRAM_BOT_TOKEN=');self.assertEqual(len(source.inventory(self.root)),3)
    def test_token_redaction(self):
        token='1234567890'+':'+('x'*35);(self.root/'a').write_text(token)
        with self.assertRaisesRegex(ValueError,'possible Telegram token') as e:source.inventory(self.root)
        self.assertNotIn(token,str(e.exception))
    def test_panel_key(self):
        (self.root/'a').write_text('hydro'+'_'+'x'*30);self.assertRaisesRegex(ValueError,'panel key',source.inventory,self.root)
    def test_github_key(self):
        (self.root/'a').write_text('ghp'+'_'+'x'*40);self.assertRaisesRegex(ValueError,'GitHub token',source.inventory,self.root)
    def test_key_file(self):
        (self.root/'test.pem').write_text('test');self.assertRaisesRegex(ValueError,'private/generated',source.inventory,self.root)
    def test_symlink(self):
        (self.root/'link').symlink_to(self.root/'Cargo.lock');self.assertRaisesRegex(ValueError,'not a regular file',source.inventory,self.root)
    def test_ignored_build(self):
        (self.root/'target').mkdir();(self.root/'target'/'.env').write_text('ignored');self.assertEqual(len(source.inventory(self.root)),2)
    def test_manifest_not_self_referential(self):
        (self.root/source.MANIFEST).write_text('test');self.assertEqual(len(source.inventory(self.root)),2)
    def test_source_digest_changes(self):
        before=ci.source_digest(self.root);p=self.root/'apps/web';p.mkdir(parents=True);(p/'app.js').write_text('1');self.assertNotEqual(before,ci.source_digest(self.root))
    def artifact(self):
        folder=self.root/'artifacts'/'ci';folder.mkdir(parents=True)
        for name in ('velora-server','velora-terminal'):(folder/name).write_text(name)
        (folder/'Cargo.lock').write_bytes((self.root/'Cargo.lock').read_bytes())
        manifest={'version':'0.22.0','workspace_tests':'PASS','source_sha256':ci.source_digest(self.root),'files':[{'name':p.name,'bytes':p.stat().st_size,'sha256':ci.digest(p)} for p in sorted(folder.iterdir())]}
        (folder/'build-manifest.json').write_text(json.dumps(manifest));return folder
    def test_artifact_valid(self):verify.verify(self.root,self.artifact())
    def test_artifact_tamper(self):
        folder=self.artifact();(folder/'velora-terminal').write_text('bad');self.assertRaisesRegex(ValueError,'artifact mismatch',verify.verify,self.root,folder)
    def test_artifact_stale(self):
        folder=self.artifact();(self.root/'Cargo.lock').write_text('updated');self.assertRaisesRegex(ValueError,'source/version/test mismatch',verify.verify,self.root,folder)
    def test_artifact_missing(self):
        folder=self.artifact();(folder/'velora-terminal').unlink();self.assertRaisesRegex(ValueError,'artifact mismatch',verify.verify,self.root,folder)
if __name__=='__main__':unittest.main()
