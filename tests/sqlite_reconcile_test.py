import copy,importlib.util,pathlib,tempfile,unittest
from sqlite_core_test import connect,register
ROOT=pathlib.Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('reconcile',ROOT/'scripts/sqlite-reconcile.py');r=importlib.util.module_from_spec(spec);spec.loader.exec_module(r)
class Reconcile(unittest.TestCase):
 def setUp(self):
    self.tmp=tempfile.TemporaryDirectory();self.db=connect(pathlib.Path(self.tmp.name)/'db')
    for p in sorted((ROOT/'experiments/sqlite-core/migrations').glob('*.sql')):self.db.executescript(p.read_text())
    register(self.db,'alice',b'a'*32);self.data=r.snapshot(self.db)
 def tearDown(self):self.db.close();self.tmp.cleanup()
 def test_match(self):self.assertTrue(all(not v[k] for v in r.compare(self.data,r.snapshot(self.db)).values() for k in ('missing','extra','changed')))
 def test_amount_mismatch(self):
    a=copy.deepcopy(self.data);a['accounts'][0]['balance']='123';self.assertEqual(r.compare(a,self.data)['accounts']['changed'],1)
 def test_missing_posting(self):
    a=copy.deepcopy(self.data);a['postings'].pop();self.assertEqual(r.compare(a,self.data)['postings']['extra'],1)
 def test_duplicate(self):
    a=copy.deepcopy(self.data);a['users'].append(a['users'][0]);self.assertRaises(ValueError,r.compare,a,self.data)
 def test_no_float(self):
    a=copy.deepcopy(self.data);a['postings'][0]['amount']=1.5;self.assertRaises(ValueError,r.compare,a,self.data)
