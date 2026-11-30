"""Real SQLite tests of session upgrade, triggers, and read queries."""
import json, pathlib, sqlite3, tempfile, unittest, uuid
from sqlite_core_test import connect, register, SCHEMA
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
class Sessions(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.db=connect(pathlib.Path(self.tmp.name)/'db');self.db.executescript(SCHEMA)
        self.ta=b'a'*32;self.tb=b'b'*32;self.u,self.a=register(self.db,'alice',self.ta);self.v,self.b=register(self.db,'bob',self.tb)
        self.db.executescript((ROOT/'migrations/0002_personal.sql').read_text());self.db.executescript((ROOT/'migrations/0003_session_security.sql').read_text())
    def tearDown(self):self.db.close();self.tmp.cleanup()
    def issue(self,token,user=None):self.db.execute('INSERT INTO sessions VALUES(?,?,unixepoch()+3600)',(token,user or self.u))
    def snapshot(self,user=None,token=None):return json.loads(self.db.execute((ROOT/'queries/session_snapshot.sql').read_text(),(user or self.u,token or self.ta)).fetchone()[0])
    def test_upgrade(self):
        self.assertEqual(len(self.snapshot()['items']),1);self.assertTrue(self.snapshot()['items'][0]['current']);uuid.UUID(self.snapshot()['items'][0]['id']);self.assertEqual(self.snapshot()['events'],[])
    def test_login_log_and_current(self):
        self.issue(b'c'*32);s=self.snapshot();self.assertEqual(len(s['items']),2);self.assertEqual(sum(x['current'] for x in s['items']),1);self.assertEqual(s['events'][0]['kind'],'login');self.assertNotIn('token_hash',str(s))
    def test_scope(self):self.issue(b'c'*32);self.assertEqual(len(self.snapshot(self.v,self.tb)['items']),1)
    def test_cap(self):
        for i in range(12):self.issue(bytes([i])*32)
        self.assertEqual(len(self.snapshot()['items']),10);self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE token_hash=?',(self.ta,)).fetchone()[0],0);self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE user_id=?',(self.v,)).fetchone()[0],1)
    def test_revoke_log(self):
        self.issue(b'c'*32);self.db.execute('DELETE FROM sessions WHERE user_id=? AND token_hash<>?',(self.u,self.ta));self.assertEqual([x['kind'] for x in self.snapshot()['events']],['ended','login']);self.assertEqual(len(self.snapshot()['items']),1);self.assertEqual(self.db.execute('SELECT count(*) FROM session_metadata').fetchone()[0],2)
    def test_expired_cleanup(self):
        self.db.execute('UPDATE sessions SET expires_at=0 WHERE token_hash=?',(self.ta,));self.assertEqual(self.snapshot()['items'],[]);self.db.execute('DELETE FROM sessions WHERE expires_at<=unixepoch()');self.assertEqual(self.snapshot()['events'],[])
    def test_lifetime(self):
        for expiry in ('unixepoch()-1','unixepoch()+3601'):
            with self.assertRaises(sqlite3.IntegrityError):self.db.execute('INSERT INTO sessions VALUES(?,?,'+expiry+')',(b'c'*32,self.u))
    def test_throttle(self):
        q=(ROOT/'queries/throttle.sql').read_text();self.assertEqual([self.db.execute(q,('login:a',)).fetchone()[0] for _ in range(3)],[1,2,3]);self.assertEqual(self.db.execute(q,('login:b',)).fetchone()[0],1);self.db.execute("UPDATE auth_attempts SET window_start=0 WHERE bucket='login:a'");self.assertEqual(self.db.execute(q,('login:a',)).fetchone()[0],1)
    def test_integrity(self):self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[])
if __name__=='__main__':unittest.main(verbosity=2)
