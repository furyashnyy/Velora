"""Compile SQL with actual SQLite schema using EXPLAIN; never execute mutations. Not Rust compilation."""
import json,re,sqlite3,unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1];CORE=ROOT/'experiments/sqlite-core';APP=ROOT/'apps/sqlite-server'
QUERY=re.compile(r'sqlx::query(?:_scalar|_as)?(?:\s*::\s*<[^>]*>)?\(\s*(?:"((?:[^"\\]|\\[\s\S])*)"|r(#+)"([\s\S]*?)"\2)')

def rust_sql(match):
    if match[3] is not None:return match[3]
    text=re.sub(r'\\\n[ \t\n\r]*', '', match[1])
    return json.loads('"'+text+'"', strict=False)
class QueryContract(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
    cls.db=sqlite3.connect(':memory:');cls.db.execute('PRAGMA foreign_keys=ON');cls.db.execute('PRAGMA recursive_triggers=ON')
    for p in sorted((CORE/'migrations').glob('*.sql')):cls.db.executescript(p.read_text())
    # SQLx's internal table does not exist when running migration SQL without Rust.
    cls.db.execute('CREATE TABLE _sqlx_migrations(version BIGINT PRIMARY KEY,description TEXT NOT NULL,installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,success BOOLEAN NOT NULL,checksum BLOB NOT NULL,execution_time BIGINT NOT NULL)')
 @classmethod
 def tearDownClass(cls):cls.db.close()
 def prepare(self,q):
    try:self.db.execute('EXPLAIN '+q)
    except sqlite3.ProgrammingError as e:
      n=re.search(r'uses (\d+)',str(e))
      if not n:raise
      self.db.execute('EXPLAIN '+q,[None]*int(n[1]))
 def test_inline_rust_sql(self):
    count=0
    for p in sorted([*(CORE/'src').rglob('*.rs'),*(APP/'src').rglob('*.rs')]):
      source=p.read_text()
      test_module=re.search(r"#\[cfg\(test\)\]\s*mod tests\s*\{",source)
      for m in QUERY.finditer(source):
        query=rust_sql(m)
        # Fixture-only schema replacements intentionally recreate existing objects
        # after a preceding DROP; preparing each standalone cannot model that pair.
        if test_module and m.start()>test_module.start() and re.match(r"\s*CREATE\s+(TRIGGER|VIEW|TABLE)\b",query,re.I):continue
        with self.subTest(file=p.name,query=query[:80]):self.prepare(query)
        count+=1
    self.assertGreaterEqual(count,288)
 def test_sql_files(self):
    files=sorted([*CORE.glob('queries/*.sql'),*APP.glob('queries/*.sql')]);self.assertGreaterEqual(len(files),62)
    for p in files:
      with self.subTest(file=p.name):self.prepare(p.read_text())
 def test_include_sql_exists(self):
    count=0
    for p in sorted([*(CORE/'src').rglob('*.rs'),*(APP/'src').rglob('*.rs')]):
      for name in re.findall(r'include_str!\("([^"\n]+\.sql)"\)',p.read_text()):
        with self.subTest(file=p.name,include=name):self.assertTrue((p.parent/name).is_file())
        count+=1
    self.assertGreater(count,50)
if __name__=='__main__':unittest.main()
