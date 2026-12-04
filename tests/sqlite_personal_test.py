"""Exercise the exact SQLite migration and read SQL used by the Rust port.
Write tests exercise SQL constraints and predicates, not the uncompiled Rust wrapper.
"""
import json, pathlib, sqlite3, tempfile, unittest
from sqlite_core_test import connect, register, transfer, uid, SCHEMA
ROOT=pathlib.Path(__file__).resolve().parents[1]/'experiments/sqlite-core'
class Personal(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.db=connect(pathlib.Path(self.tmp.name)/'db.sqlite3');self.db.executescript(SCHEMA)
        self.u,self.a=register(self.db,'alice',b'a'*32);self.v,self.b=register(self.db,'bob',b'b'*32)
        self.db.executescript((ROOT/'migrations/0002_personal.sql').read_text())
        transfer(self.db,b'a'*32,uid(),self.a,self.b,12345)
        self.j=self.db.execute("SELECT id FROM journal WHERE event_type='transfer'").fetchone()[0]
    def tearDown(self):self.db.close();self.tmp.cleanup()
    def query(self,name,*args):
        row=self.db.execute((ROOT/'queries'/f'{name}.sql').read_text(),args).fetchone();return None if row is None else json.loads(row[0])
    def upgrade_read_models(self):
        # The test creates a legacy posting first, then exercises the deployed
        # history/receipt SQL after upgrade, including its newer report tables.
        for migration in sorted((ROOT/'migrations').glob('*.sql')):
            if migration.name[:4]>'0002':
                self.db.executescript(migration.read_text())
    def budget(self,owner=None,cur='SIM:VLR',ev='transfer',n=15000):
        i=uid();self.db.execute('INSERT INTO personal_budgets(user_id,id,label,currency,event_type,limit_minor) VALUES(?,?,?,?,?,?)',(owner or self.u,i,'monthly',cur,ev,n));return i
    def contact(self,owner=None,account=None,label='Bob'):
        self.db.execute('INSERT INTO personal_contacts(user_id,account_id,label) VALUES(?,?,?) ON CONFLICT(user_id,account_id) DO UPDATE SET label=excluded.label',(owner or self.u,account or self.b,label))
    def note(self,owner=None,account=None):
        self.db.execute('INSERT INTO personal_posting_notes(user_id,journal_id,account_id,category,note) VALUES(?,?,?,?,?)',(owner or self.u,self.j,account or self.a,'food','lunch'))
    def template(self,owner=None,account=None,label='rent',n=1200):
        i=uid();self.db.execute('INSERT INTO payment_templates(user_id,id,label,recipient,amount) VALUES(?,?,?,?,?)',(owner or self.u,i,label,account or self.b,n));return i
    def test_budget_actual_usage(self):
        self.budget();self.assertEqual(self.query('planning_snapshot',self.u)['budgets'][0]['used_minor'],'12345');self.assertEqual(self.query('planning_snapshot',self.v)['budgets'],[])
    def test_budget_credit_not_expense(self):self.budget(self.v);self.assertEqual(self.query('planning_snapshot',self.v)['budgets'][0]['used_minor'],'0')
    def test_budget_currency_ownership(self):
        with self.assertRaises(sqlite3.IntegrityError):self.budget(cur='SIM:NVA')
    def test_duplicate_budget(self):
        self.budget()
        with self.assertRaises(sqlite3.IntegrityError):self.budget()
    def test_budget_limits(self):
        for n in (0,-1,1.5,1000000000001):
            with self.assertRaises(sqlite3.IntegrityError):self.budget(n=n)
    def test_budget_identity_immutable(self):
        i=self.budget()
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE personal_budgets SET user_id=? WHERE id=?',(self.v,i))
    def test_budget_update_delete_scope(self):
        i=self.budget();self.assertEqual(self.db.execute('UPDATE personal_budgets SET limit_minor=1 WHERE user_id=? AND id=?',(self.v,i)).rowcount,0);self.assertEqual(self.db.execute('DELETE FROM personal_budgets WHERE user_id=? AND id=?',(self.v,i)).rowcount,0);self.assertEqual(self.db.execute('DELETE FROM personal_budgets WHERE user_id=? AND id=?',(self.u,i)).rowcount,1)
    def test_contact_upsert(self):
        self.contact();self.contact(label='New');self.assertEqual(self.query('planning_snapshot',self.u)['contacts'][0]['label'],'New');self.assertEqual(self.query('planning_snapshot',self.v)['contacts'],[])
    def test_self_contact(self):
        with self.assertRaises(sqlite3.IntegrityError):self.contact(account=self.a)
    def test_unknown_contact(self):
        with self.assertRaises(sqlite3.IntegrityError):self.contact(account=uid())
    def test_recipient_private(self):
        self.contact();p=self.query('recipient',self.u,self.b);self.assertEqual(p['label'],'Bob');self.assertNotIn('owner_id',p);self.assertNotIn('balance',p);self.assertIsNone(self.query('recipient',self.u,self.a))
    def test_note_cross_user(self):
        with self.assertRaises(sqlite3.IntegrityError):self.note(owner=self.v)
    def test_note_foreign_posting(self):
        with self.assertRaises(sqlite3.IntegrityError):self.note(account=self.b)
    def test_note_bounds(self):
        self.note()
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE personal_posting_notes SET note=?',('x'*241,))
    def test_notes_batch(self):
        self.note();refs=json.dumps([{'journal_id':self.j,'account_id':self.a}]);self.assertEqual(self.query('notes',self.u,refs)['items'][0]['note'],'lunch');self.assertEqual(self.query('notes',self.v,refs)['items'],[])
    def test_category_real_amount(self):
        self.note();self.assertEqual(self.query('categories',self.u)['items'][0]['debit_minor'],'12345');self.assertEqual(self.query('categories',self.v)['items'],[])
    def test_export_scope(self):
        self.note();self.assertEqual(len(self.query('export',self.u)['notes']),1);self.assertEqual(self.query('export',self.v)['notes'],[])
    def test_template_no_money(self):
        before=self.db.execute('SELECT count(*) FROM ledger_pairs').fetchone();i=self.template();self.assertEqual(self.query('templates',self.u)['templates'][0]['amount_minor'],'1200');self.assertEqual(self.query('templates',self.v)['templates'],[]);self.assertEqual(before,self.db.execute('SELECT count(*) FROM ledger_pairs').fetchone());self.assertEqual(self.db.execute('DELETE FROM payment_templates WHERE user_id=? AND id=?',(self.v,i)).rowcount,0)
    def test_template_duplicate(self):
        self.template()
        with self.assertRaises(sqlite3.IntegrityError):self.template()
    def test_template_cap(self):
        for i in range(30):self.template(label=str(i))
        with self.assertRaises(sqlite3.IntegrityError):self.template(label='31')
    def test_template_self(self):
        with self.assertRaises(sqlite3.IntegrityError):self.template(account=self.a)
    def test_template_update_self(self):
        i=self.template()
        with self.assertRaises(sqlite3.IntegrityError):self.db.execute('UPDATE payment_templates SET recipient=? WHERE id=?',(self.a,i))
    def test_receipt_private(self):
        self.upgrade_read_models()
        self.assertEqual(self.query('receipt',self.u,self.j,self.a)['amount_minor'],'-12345');self.assertIsNone(self.query('receipt',self.v,self.j,self.a));self.assertEqual(self.query('receipt',self.v,self.j,self.b)['amount_minor'],'12345')
    def test_accounts_real_balance(self):
        self.assertEqual(self.query('accounts',self.u)['accounts'][0]['balance_minor'],'87655');self.assertEqual(self.query('accounts',self.v)['accounts'][0]['balance_minor'],'112345')
    def test_history_private(self):
        self.upgrade_read_models()
        self.assertEqual({i['account_id'] for i in self.query('history',self.u,None,None,None,101)['items']},{self.a});self.assertEqual({i['account_id'] for i in self.query('history',self.v,None,None,None,101)['items']},{self.b})
    def test_catalog_dynamic(self):
        self.db.execute("INSERT INTO currencies(code,name) VALUES('SIM:XYZ','Test')");self.assertIn('SIM:XYZ',{x['code'] for x in self.query('catalog')['currencies']})
    def test_integrity(self):
        self.budget();self.contact();self.note();self.template();self.assertEqual(self.db.execute('PRAGMA foreign_key_check').fetchall(),[]);self.assertEqual(self.db.execute('PRAGMA integrity_check').fetchone()[0],'ok')
if __name__=='__main__':unittest.main(verbosity=2)
