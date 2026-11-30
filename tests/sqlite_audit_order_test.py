import json,sqlite3,tempfile,unittest
from pathlib import Path
from sqlite_core_test import connect,register,uid
ROOT=Path(__file__).resolve().parents[1];CORE=ROOT/'experiments/sqlite-core'
class AuditOrder(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.db=connect(Path(self.tmp.name)/'db');self.migrations=sorted((CORE/'migrations').glob('*.sql'))
    for p in self.migrations:
      if p.name[:4]<'0016':self.db.executescript(p.read_text())
    self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32)
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def upgrade(self):self.db.executescript((CORE/'migrations/0016_security_audit.sql').read_text())
 def test_upgrade_preserves_events(self):
    before=self.db.execute('SELECT * FROM session_events ORDER BY seq').fetchall();self.upgrade();self.assertEqual(before,self.db.execute('SELECT * FROM session_events ORDER BY seq').fetchall());self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[])
 def test_password_change_audit(self):
    self.upgrade();self.db.execute('BEGIN IMMEDIATE');sid=self.db.execute('SELECT id FROM session_metadata WHERE token_hash=?',(b'a'*32,)).fetchone()[0];self.db.execute('UPDATE users SET password_hash=? WHERE id=?',('$argon2id$replacement',self.u));self.db.execute("INSERT INTO session_events(user_id,session_id,kind) VALUES(?,?,'password_changed')",(self.u,sid));self.db.commit();self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE user_id=?',(self.u,)).fetchone()[0],0);self.assertEqual(self.db.execute('SELECT kind FROM session_events WHERE session_id=? ORDER BY seq',(sid,)).fetchall(),[('login',),('ended',),('password_changed',)])
 def test_audit_rollback(self):
    self.upgrade();self.db.execute('BEGIN IMMEDIATE');self.db.execute('UPDATE users SET password_hash=? WHERE id=?',('$argon2id$replacement',self.u));self.db.rollback();self.assertEqual(self.db.execute('SELECT count(*) FROM sessions WHERE user_id=?',(self.u,)).fetchone()[0],1)
 def test_support_stable_order(self):
    t=uid();self.db.execute('INSERT INTO support_agents VALUES(?)',(self.v,));self.db.execute("INSERT INTO support_tickets(id,owner_id,agent_id,subject,status) VALUES(?,?,?,'Test subject','open')",(t,self.u,self.v));
    def message(id,u,kind,body):self.db.execute('INSERT INTO support_messages(id,ticket,sender,sender_kind,body,created_at) VALUES(?,?,?,?,?,1000)',(id,t,u,kind,body))
    message('z',self.u,'customer','first');message('y',self.v,'agent','second');self.upgrade();message('a',self.u,'customer','third');q=(CORE/'queries/support_detail.sql').read_text();self.assertEqual([x['body'] for x in json.loads(self.db.execute(q,(self.u,t)).fetchone()[0])['messages']],['first','second','third'])
 def test_mini_cap_uses_insertion_order(self):
    self.db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)',(self.u,));self.db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(self.u,));
    def token(c):return bytes([c])*32
    def insert(c):self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,created_at,expires_at) VALUES(?,?,1000,unixepoch()+900)',(token(c),self.u))
    insert(255);insert(200);self.upgrade();insert(100);insert(1);self.assertEqual({x[0] for x in self.db.execute('SELECT token_hash FROM mini_sessions')},{token(200),token(100),token(1)});self.assertEqual(self.db.execute('SELECT count(*) FROM mini_session_sequence').fetchone()[0],3)
 def test_mini_sequence_cascades(self):
    self.upgrade();self.db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)',(self.u,));self.db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(self.u,));self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+900)',(b'x'*32,self.u));self.db.execute('DELETE FROM telegram_links WHERE user_id=?',(self.u,));self.assertEqual(self.db.execute('SELECT count(*) FROM mini_session_sequence').fetchone()[0],0)
if __name__=='__main__':unittest.main()
