import importlib.util,pathlib,sqlite3,tempfile,unittest
from sqlite_core_test import connect,register,transfer,uid,SCHEMA
ROOT=pathlib.Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('backup',ROOT/'scripts/sqlite-backup.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
class Backup(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.src=pathlib.Path(self.tmp.name)/'db';self.dst=pathlib.Path(self.tmp.name)/'backup';self.db=connect(self.src);self.db.execute('PRAGMA journal_mode=WAL');self.db.executescript(SCHEMA);_,self.a=register(self.db,'alice',b'a'*32);_,self.b=register(self.db,'bob',b'b'*32);transfer(self.db,b'a'*32,uid(),self.a,self.b,12345)
    def tearDown(self):self.db.close();self.tmp.cleanup()
    def test_wal_backup(self):
        m.backup(self.src,self.dst);d=sqlite3.connect(self.dst)
        try:self.assertEqual(d.execute('SELECT balance FROM account_balances WHERE id=?',(self.a,)).fetchone()[0],87655);m.verify(d)
        finally:d.close()
    def test_no_overwrite(self):
        self.dst.write_text('keep')
        with self.assertRaises(FileExistsError):m.backup(self.src,self.dst)
        self.assertEqual(self.dst.read_text(),'keep')
    def test_source_never_overwritten(self):
        with self.assertRaises(ValueError):m.backup(self.src,self.src)
    def test_foreign_db_rejected(self):
        p=self.src.with_name('other');c=sqlite3.connect(p);c.execute('CREATE TABLE other(x)');c.close()
        with self.assertRaises(ValueError):m.backup(p,self.dst)
        self.assertFalse(self.dst.exists())
if __name__=='__main__':unittest.main()
