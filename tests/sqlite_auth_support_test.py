"""Live SQLite schema/query tests. Not execution of the Rust authentication or HTTP server."""
import concurrent.futures, json, pathlib, sqlite3, tempfile, time, unittest
from sqlite_core_test import connect, register, uid
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
def q(name):return (ROOT/'queries'/f'{name}.sql').read_text()
class AuthSupport(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.path=pathlib.Path(self.tmp.name)/'test.sqlite3';self.db=connect(self.path)
        self.db.execute('PRAGMA journal_mode=WAL')
        for p in sorted((ROOT/'migrations').glob('*.sql')):self.db.executescript(p.read_text())
        self.ta=b'a'*32;self.tb=b'b'*32;self.u,self.a=register(self.db,'alice',self.ta);self.v,self.b=register(self.db,'bob',self.tb)
    def tearDown(self):self.db.close();self.tmp.cleanup()
    def scalar(self,s,args=()):return self.db.execute(s,args).fetchone()[0]
    def payload(self,name,args):return json.loads(self.scalar(q(name),args))
    def factor(self):
        f=uid();c=int(time.time())//30-1;self.db.execute('INSERT INTO mfa_factors(user_id,id,sealed,last_counter) VALUES(?,?,?,?)',(self.u,f,b'x'*48,c));return f,c
    def pending(self):
        self.db.execute('INSERT INTO mfa_pending VALUES(?,?,?,?,unixepoch()+600)',(self.u,uid(),self.ta,b'x'*48))
    def key(self,i=1,user=None,scope='accounts:read'):
        k=uid();self.db.execute('INSERT INTO developer_keys(id,user_id,label,scope,token_hash,expires_at) VALUES(?,?,?,?,?,unixepoch()+2592000)',(k,user or self.u,'test',scope,bytes([i])*32));return k
    def ticket(self):
        t=uid();self.db.execute("INSERT INTO support_tickets(id,owner_id,subject,status) VALUES(?,?,?,'open')",(t,self.u,'Hello'));return t
    def message(self,t,user=None,kind='customer'):
        m=uid();self.db.execute('INSERT INTO support_messages(id,ticket,sender,sender_kind,body) VALUES(?,?,?,?,?)',(m,t,user or self.u,kind,'Test message'));return m
    def linked(self):self.db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)',(self.u,));self.db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(self.u,))
    def mini(self,n=1):self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+900)',(bytes([n])*32,self.u))
    def test_mfa_status_unprotected(self):self.assertEqual(self.payload('mfa_status',(self.ta,)),{'enabled':False,'enabled_at':None,'recovery_remaining':0,'pending':False,'events':[]})
    def test_pending_scope_cascade(self):
        self.pending();self.assertTrue(self.payload('mfa_status',(self.ta,))['pending']);self.assertFalse(self.payload('mfa_status',(self.tb,))['pending']);self.db.execute('DELETE FROM sessions WHERE token_hash=?',(self.ta,));self.assertEqual(self.scalar('SELECT count(*) FROM mfa_pending'),0)
    def test_counter_replay_and_scope(self):
        f,c=self.factor();self.assertEqual(self.db.execute(q('mfa_consume_counter'),(c+1,self.v,f)).rowcount,0);self.assertEqual(self.db.execute(q('mfa_consume_counter'),(c+1,self.u,f)).rowcount,1);self.assertEqual(self.db.execute(q('mfa_consume_counter'),(c+1,self.u,f)).rowcount,0);self.assertEqual(self.db.execute(q('mfa_consume_counter'),(c+10,self.u,f)).rowcount,0)
    def test_counter_concurrent(self):
        f,c=self.factor()
        def use(_):
            db=connect(self.path)
            try:return db.execute(q('mfa_consume_counter'),(c+1,self.u,f)).rowcount
            finally:db.close()
        with concurrent.futures.ThreadPoolExecutor(2) as ex:self.assertEqual(sorted(ex.map(use,range(2))),[0,1])
    def test_recovery_single_use_rollback(self):
        f,_=self.factor();d=b'd'*32;self.db.execute('INSERT INTO mfa_recovery VALUES(?,?)',(f,d));self.db.execute('BEGIN IMMEDIATE');self.assertEqual(self.db.execute(q('mfa_consume_recovery'),(f,d,self.u)).rowcount,1);self.db.execute('ROLLBACK');self.assertEqual(self.db.execute(q('mfa_consume_recovery'),(f,d,self.v)).rowcount,0);self.assertEqual(self.db.execute(q('mfa_consume_recovery'),(f,d,self.u)).rowcount,1);self.assertEqual(self.db.execute(q('mfa_consume_recovery'),(f,d,self.u)).rowcount,0)
    def test_recovery_cascade(self):
        f,_=self.factor();self.db.execute('INSERT INTO mfa_recovery VALUES(?,?)',(f,b'r'*32));self.db.execute('DELETE FROM mfa_factors WHERE id=?',(f,));self.assertEqual(self.scalar('SELECT count(*) FROM mfa_recovery'),0)
    def test_mfa_invalid_seed(self):
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute('INSERT INTO mfa_factors(user_id,id,sealed,last_counter) VALUES(?,?,?,0)',(self.u,uid(),b'x'))
    def test_password_revokes_all(self):
        self.key();self.key(2,self.v);self.pending();self.linked();self.mini();self.db.execute("UPDATE users SET password_hash='$argon2id$new' WHERE id=?",(self.u,));self.assertEqual(self.scalar('SELECT count(*) FROM sessions WHERE user_id=?',(self.u,)),0);self.assertEqual(self.scalar('SELECT count(*) FROM sessions WHERE user_id=?',(self.v,)),1);self.assertEqual(self.scalar('SELECT count(*) FROM developer_keys WHERE user_id=? AND revoked_at IS NULL',(self.u,)),0);self.assertEqual(self.scalar('SELECT count(*) FROM developer_keys WHERE user_id=? AND revoked_at IS NULL',(self.v,)),1);self.assertEqual(self.scalar('SELECT count(*) FROM mini_sessions'),0);self.assertEqual(self.scalar('SELECT count(*) FROM mini_consents'),0);self.assertEqual(self.scalar('SELECT count(*) FROM mfa_pending'),0)
    def test_key_cap_and_revoke(self):
        keys=[self.key(i) for i in range(1,6)]
        with self.assertRaises(sqlite3.IntegrityError):self.key(6)
        self.db.execute('UPDATE developer_keys SET revoked_at=unixepoch() WHERE id=?',(keys[0],));self.key(6);self.assertEqual(sum(x['active'] for x in self.payload('developer_snapshot',(self.u,))['items']),5)
    def test_key_private(self):
        self.key();self.assertEqual(self.payload('developer_snapshot',(self.v,))['items'],[]);self.assertNotIn('token_hash',str(self.payload('developer_snapshot',(self.u,))))
    def test_developer_accounts(self):self.assertEqual(self.payload('developer_accounts',(self.u,))['items'][0]['id'],self.a)
    def test_developer_history(self):self.assertEqual(self.payload('developer_history',(self.u,))['items'][0]['amount_minor'],'100000')
    def test_key_invalid_scope(self):
        with self.assertRaises(sqlite3.IntegrityError):self.key(scope='accounts:write')
    def test_support_queue_is_private(self):
        t=self.ticket();self.message(t);self.assertIsNone(self.db.execute(q('support_detail'),(self.v,t)).fetchone());self.assertEqual(self.payload('support_snapshot',(self.v,))['queue'],[]);self.db.execute('INSERT INTO support_agents VALUES(?)',(self.v,));self.assertEqual(self.payload('support_snapshot',(self.v,))['queue'][0]['id'],t);self.assertNotIn('subject',self.payload('support_snapshot',(self.v,))['queue'][0]);self.assertIsNone(self.db.execute(q('support_detail'),(self.v,t)).fetchone())
    def test_support_claim_and_release(self):
        t=self.ticket();self.message(t);self.db.execute('INSERT INTO support_agents VALUES(?)',(self.v,));self.db.execute('UPDATE support_tickets SET agent_id=? WHERE id=?',(self.v,t));self.message(t,self.v,'agent');self.assertEqual(len(self.payload('support_detail',(self.v,t))['messages']),2);self.db.execute('UPDATE support_tickets SET agent_id=NULL WHERE id=?',(t,));self.assertIsNone(self.db.execute(q('support_detail'),(self.v,t)).fetchone())
    def test_support_immutable_messages(self):
        t=self.ticket();m=self.message(t)
        for stmt in ('UPDATE support_messages SET body=\'bad\' WHERE id=?','DELETE FROM support_messages WHERE id=?'):
            with self.assertRaises(sqlite3.IntegrityError):self.db.execute(stmt,(m,))
    def test_support_closed(self):
        t=self.ticket();self.db.execute("UPDATE support_tickets SET status='closed' WHERE id=?",(t,))
        with self.assertRaises(sqlite3.IntegrityError):self.message(t)
    def test_support_agent_cannot_spoof(self):
        t=self.ticket()
        with self.assertRaises(sqlite3.IntegrityError):self.message(t,self.v,'agent')
    def test_support_limit(self):
        for _ in range(10):self.ticket()
        with self.assertRaises(sqlite3.IntegrityError):self.ticket()
    def test_message_limit(self):
        t=self.ticket()
        for _ in range(200):self.message(t)
        with self.assertRaises(sqlite3.IntegrityError):self.message(t)
    def test_inbox_ledger_scope(self):
        a=self.payload('inbox_snapshot',(self.u,));b=self.payload('inbox_snapshot',(self.v,));self.assertEqual(a['unread'],1);self.assertEqual(b['unread'],1);self.assertNotEqual(a['items'][0]['event_id'],b['items'][0]['event_id']);self.assertEqual(self.db.execute(q('inbox_mark'),(self.v,a['items'][0]['event_id'])).rowcount,0)
    def test_inbox_mark_all_idempotent(self):
        self.assertEqual(self.db.execute(q('inbox_mark'),(self.u,None)).rowcount,1);self.assertEqual(self.db.execute(q('inbox_mark'),(self.u,None)).rowcount,0);self.assertEqual(self.payload('inbox_snapshot',(self.u,))['unread'],0);self.assertEqual(self.payload('inbox_snapshot',(self.v,))['unread'],1)
    def test_inbox_agent_reply(self):
        t=self.ticket();self.db.execute('INSERT INTO support_agents VALUES(?)',(self.v,));self.db.execute('UPDATE support_tickets SET agent_id=? WHERE id=?',(self.v,t));self.message(t,self.v,'agent');a=self.payload('inbox_snapshot',(self.u,));self.assertEqual(a['unread'],2);self.assertEqual(next(x for x in a['items'] if x['kind']=='support_reply')['ticket'],t)
    def test_telegram_challenge_scope(self):
        h=b'h'*32;self.db.execute('INSERT INTO telegram_challenges(user_id,token_hash,expires_at) VALUES(?,?,unixepoch()+300)',(self.u,h));self.assertEqual(self.db.execute(q('telegram_claim'),(123,h)).rowcount,1);self.assertEqual(self.db.execute(q('telegram_claim'),(124,h)).rowcount,0);self.assertEqual(self.payload('telegram_status',(self.u,))['pending_id'],'123');self.assertIsNone(self.payload('telegram_status',(self.v,))['pending_id'])
    def test_telegram_expired(self):
        h=b'h'*32;self.db.execute('INSERT INTO telegram_challenges(user_id,token_hash,expires_at) VALUES(?,?,0)',(self.u,h));self.assertEqual(self.db.execute(q('telegram_claim'),(123,h)).rowcount,0)
    def test_telegram_summary(self):
        self.linked();self.assertEqual(self.payload('telegram_summary',(123456,))['accounts'][0]['amount_minor'],'100000');self.assertIsNone(self.db.execute(q('telegram_summary'),(1,)).fetchone())
    def test_mini_consent_requires_link(self):
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute('INSERT INTO mini_consents(user_id) VALUES(?)',(self.u,))
    def test_mini_keeps_all_active_sessions_and_enforces_expiry(self):
        self.linked()
        for n in range(1,7):self.mini(n)
        self.assertEqual(self.payload('mini_settings',(self.u,))['active_sessions'],6);self.assertEqual(self.payload('mini_settings',(self.v,))['active_sessions'],0)
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+2592001)',(b'z'*32,self.u))
    def test_mini_replay(self):
        h=b'h'*32;self.db.execute('INSERT INTO mini_proofs VALUES(?,unixepoch()+600)',(h,));self.assertEqual(self.db.execute('INSERT INTO mini_proofs VALUES(?,unixepoch()+600) ON CONFLICT DO NOTHING',(h,)).rowcount,0)
    def test_mini_unlink_cascade(self):
        self.linked();self.mini();self.db.execute('DELETE FROM telegram_links WHERE user_id=?',(self.u,));self.assertEqual(self.scalar('SELECT count(*) FROM mini_sessions'),0);self.assertFalse(self.payload('mini_settings',(self.u,))['enabled']);self.assertEqual(self.payload('mini_settings',(self.u,))['events'][0]['kind'],'unlinked')
    def test_mini_history(self):self.assertEqual(self.payload('mini_history',(self.u,None,None,None,51))['items'][0]['account_id'],self.a)
    def test_foreign_keys(self):self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[]);self.assertEqual(self.scalar('PRAGMA integrity_check'),'ok')
if __name__=='__main__':unittest.main(verbosity=2)
