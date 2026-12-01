"""SQLite integration tests of the new migration guards (no live Telegram)."""
import pathlib, sqlite3, tempfile, unittest
from sqlite_core_test import connect, register
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core/migrations'

class MiniBank(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.db=connect(pathlib.Path(self.tmp.name)/'db')
        for migration in sorted(ROOT.glob('*.sql')):
            self.db.executescript(migration.read_text())
        self.a,_=register(self.db,'mini_alice',b'a'*32)
        self.b,_=register(self.db,'mini_bob',b'b'*32)
        self.db.execute("UPDATE users SET email='alice@example.test',email_verified=1 WHERE id=?",(self.a,))
        for u,tid in [(self.a,12345),(self.b,12346)]:
            self.db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,?)',(u,tid))
            self.db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(u,))
        self.m=b'm'*32
        self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+900)',(self.m,self.a))
    def tearDown(self):
        self.db.close();self.tmp.cleanup()
    def bank(self,t,u,ttl=600):
        self.db.execute('INSERT INTO sessions VALUES(?,?,unixepoch()+?)',(t,u,ttl))
    def attach(self,t):
        self.db.execute('INSERT INTO mini_bank_sessions VALUES(?,?)',(t,self.m))
    def test_cross_identity_and_expiry(self):
        self.bank(b'x'*32,self.b)
        self.bank(b'y'*32,self.a,1000)
        for t in (b'x'*32,b'y'*32):
            with self.assertRaises(sqlite3.IntegrityError): self.attach(t)
    def test_revoke_parent(self):
        self.bank(b'x'*32,self.a);self.attach(b'x'*32)
        self.db.execute('DELETE FROM mini_sessions WHERE token_hash=?',(self.m,))
        self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE token_hash=?',(b'x'*32,)).fetchone(),(0,))
        self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE token_hash=?',(b'a'*32,)).fetchone(),(1,))
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[])
    def test_unlink_revokes(self):
        self.bank(b'x'*32,self.a);self.attach(b'x'*32)
        self.db.execute('DELETE FROM telegram_links WHERE user_id=?',(self.a,))
        self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE token_hash=?',(b'x'*32,)).fetchone(),(0,))
    def test_unverified_cannot_activate(self):
        self.db.execute('UPDATE users SET email_verified=0 WHERE id=?',(self.a,))
        self.bank(b'x'*32,self.a)
        with self.assertRaises(sqlite3.IntegrityError): self.attach(b'x'*32)
    def test_pending_email_does_not_reserve_and_cleanup(self):
        self.db.execute("INSERT INTO mini_email_challenges(user_id,email,code_hash,expires_at) VALUES(?,?,?,unixepoch()+900)",(self.b,'pending@example.test',b'c'*32))
        self.assertEqual(self.db.execute('SELECT email FROM users WHERE id=?',(self.b,)).fetchone(),(None,))
        self.db.execute("UPDATE users SET email='pending@example.test',email_verified=1 WHERE id=?",(self.b,))
        self.assertEqual(self.db.execute('SELECT count(*) FROM mini_email_challenges WHERE user_id=?',(self.b,)).fetchone(),(0,))
    def test_delivery_required_for_restore_and_confirm(self):
        params=(self.b,'pending@example.test',b'c'*32)
        self.db.execute("INSERT INTO mini_email_challenges(user_id,email,code_hash,expires_at) VALUES(?,?,?,unixepoch()+900)",params)
        def pending():
            return self.db.execute("SELECT code_hash FROM mini_email_challenges WHERE user_id=? AND email=? AND delivered_at IS NOT NULL AND expires_at>unixepoch()",params[:2]).fetchone()
        self.assertIsNone(pending())
        self.assertEqual(self.db.execute("UPDATE mini_email_challenges SET delivered_at=unixepoch() WHERE user_id=? AND email=? AND code_hash=? AND delivered_at IS NULL",(self.b,params[1],b'z'*32)).rowcount,0)
        self.assertIsNone(pending())
        self.assertEqual(self.db.execute("UPDATE mini_email_challenges SET delivered_at=unixepoch() WHERE user_id=? AND email=? AND code_hash=? AND delivered_at IS NULL",params).rowcount,1)
        self.assertEqual(pending(),(params[2],))
        self.assertEqual(self.db.execute("DELETE FROM mini_email_challenges WHERE user_id=? AND email=? AND code_hash=? AND delivered_at IS NULL",params).rowcount,0)
    def test_admin_suspension_guards_and_restore(self):
        self.db.execute('INSERT INTO admin_suspensions(user_id,telegram_admin_id) VALUES(?,?)',(self.a,999))
        self.db.execute('DELETE FROM sessions WHERE user_id=?',(self.a,))
        self.db.execute('DELETE FROM mini_sessions WHERE user_id=?',(self.a,))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'admin_suspended'):
            self.bank(b'x'*32,self.a)
        with self.assertRaisesRegex(sqlite3.IntegrityError,'admin_suspended'):
            self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+900)',(b'y'*32,self.a))
        with self.assertRaisesRegex(sqlite3.IntegrityError,'admin_suspended'):
            self.db.execute('INSERT INTO telegram_oidc_grants VALUES(?,?,unixepoch()+300)',(b'z'*32,12345))
        self.bank(b'w'*32,self.b)
        self.db.execute('INSERT INTO admin_user_events(telegram_admin_id,user_id,action) VALUES(?,?,?)',(999,self.a,'suspend'))
        self.assertEqual(self.db.execute('SELECT action FROM admin_user_events WHERE user_id=?',(self.a,)).fetchone(),('suspend',))
        self.db.execute('DELETE FROM admin_suspensions WHERE user_id=?',(self.a,))
        self.bank(b'x'*32,self.a)
        self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+900)',(b'y'*32,self.a))
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[])
if __name__=='__main__':unittest.main()
