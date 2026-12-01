"""SQLite migration regression; does not replace HTTP or Telegram device QA."""
import pathlib, sqlite3, tempfile, unittest
from sqlite_core_test import connect, register
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core/migrations'

class PersistentAuth(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.db=connect(pathlib.Path(self.tmp.name)/'db')
        migrations=sorted(ROOT.glob('*.sql'))
        for migration in migrations:
            if migration.name.startswith('0020_'):break
            self.db.executescript(migration.read_text())
        self.user,self.account=register(self.db,'persistent',b'a'*32)
        self.balance=self.db.execute('SELECT balance FROM account_balances WHERE id=?',(self.account,)).fetchone()
        self.db.executescript((ROOT/'0020_persistent_sessions_telegram_only.sql').read_text())
    def tearDown(self):
        self.db.close();self.tmp.cleanup()
    def test_existing_rows(self):
        self.assertEqual(self.db.execute('SELECT balance FROM account_balances WHERE id=?',(self.account,)).fetchone(),self.balance)
        self.assertEqual(self.db.execute('SELECT telegram_only FROM users WHERE id=?',(self.user,)).fetchone(),(0,))
        self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE token_hash=?',(b'a'*32,)).fetchone(),(1,))
        self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[])
    def test_web_ttl_and_cap(self):
        for i in range(12):
            self.db.execute('INSERT INTO sessions VALUES(?,?,unixepoch()+604800)',(bytes([i])*32,self.user))
        self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE user_id=?',(self.user,)).fetchone(),(10,))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('INSERT INTO sessions VALUES(?,?,unixepoch()+2592001)',(b'z'*32,self.user))
    def test_mini_ttl_and_cap(self):
        self.db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)',(self.user,))
        self.db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(self.user,))
        for i in range(5):
            self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+604800)',(bytes([i])*32,self.user))
        self.assertEqual(self.db.execute('SELECT count(*) FROM mini_sessions WHERE user_id=?',(self.user,)).fetchone(),(3,))
        with self.assertRaises(sqlite3.IntegrityError):
            self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+2592001)',(b'z'*32,self.user))
if __name__=='__main__':unittest.main()
