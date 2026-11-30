"""Exercise the actual shell entrypoint with a minimal SQLite-backed test executable.
This does not compile or exercise the Rust application.
"""
import os
import pathlib
import shutil
import sqlite3
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[1]

class EntrypointTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = pathlib.Path(self.tmp.name)
        self.volume = self.root / 'volume'
        self.volume.mkdir(mode=0o700)
        (self.volume / '.volume').touch()
        self.db = self.volume / 'velora.sqlite3'
        self.entry = self.root / 'velora-entrypoint'
        shutil.copyfile(ROOT / 'infrastructure/docker/entrypoint.sh', self.entry)
        self.entry.chmod(0o700)
        server = self.root / 'velora-server'
        server.write_text('''#!/usr/bin/env python3
import os, sqlite3, sys
p=os.environ['SQLITE_PATH']
if sys.argv[1:]==['--init']:
    if os.environ.get('FAIL_INIT'): sys.exit(7)
    with sqlite3.connect(p) as c: c.execute('CREATE TABLE saved(n INTEGER)'); c.execute('INSERT INTO saved VALUES(1)')
elif sys.argv[1:]: print('CLI '+ ' '.join(sys.argv[1:]))
else:
    with sqlite3.connect('file:'+p+'?mode=rw',uri=True) as c: print(c.execute('SELECT n FROM saved').fetchone()[0])
''')
        server.chmod(0o700)
    def run_entry(self,*args,**extra):
        return subprocess.run([str(self.entry),*args],env={**os.environ,'SQLITE_PATH':str(self.db),**extra},capture_output=True,text=True)
    def test_first_boot(self):
        r=self.run_entry(); self.assertEqual(r.returncode,0,r.stderr); self.assertIn('initializing',r.stdout); self.assertTrue((self.volume/'.velora-initialized').exists())
    def test_restart_preserves_data(self):
        self.assertEqual(self.run_entry().returncode,0)
        with sqlite3.connect(self.db) as c: c.execute('UPDATE saved SET n=42')
        r=self.run_entry(); self.assertEqual(r.returncode,0,r.stderr);self.assertEqual(r.stdout.strip(),'42')
    def test_missing_used_database(self):
        self.assertEqual(self.run_entry().returncode,0); self.db.unlink()
        self.assertNotEqual(self.run_entry().returncode,0);self.assertFalse(self.db.exists())
    def test_wrong_path(self):
        self.assertEqual(self.run_entry().returncode,0)
        alternate=self.volume/'wrong.sqlite3'; self.assertNotEqual(self.run_entry(SQLITE_PATH=str(alternate)).returncode,0); self.assertFalse(alternate.exists())
    def test_nonempty_volume(self):
        (self.volume/'old.sqlite3-wal').touch();self.assertNotEqual(self.run_entry().returncode,0);self.assertFalse(self.db.exists())
    def test_empty_file_not_overwritten(self):
        self.db.touch();self.assertNotEqual(self.run_entry().returncode,0);self.assertEqual(self.db.stat().st_size,0)
    def test_symlink_not_followed(self):
        self.db.symlink_to(self.root/'missing');self.assertNotEqual(self.run_entry().returncode,0);self.assertFalse((self.root/'missing').exists())
    def test_failure_does_not_start_server(self):
        r=self.run_entry(FAIL_INIT='1');self.assertEqual(r.returncode,7);self.assertFalse((self.volume/'.velora-initialized').exists())
    def test_cli_passthrough(self):
        r=self.run_entry('--version');self.assertEqual(r.returncode,0);self.assertIn('CLI --version',r.stdout);self.assertFalse(self.db.exists())
    def test_manual_init_then_start(self):
        self.assertEqual(self.run_entry('--init').returncode,0);r=self.run_entry();self.assertEqual(r.returncode,0,r.stderr);self.assertNotIn('initializing',r.stdout)

if __name__=='__main__': unittest.main()
