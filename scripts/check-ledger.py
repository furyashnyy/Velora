#!/usr/bin/env python3
"""Read-only, consistent SQLite ledger checks; never opens or creates a writable database."""
import argparse, contextlib, importlib.util, os, sqlite3, sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]

def check(path):
    spec=importlib.util.spec_from_file_location('backup',ROOT/'scripts/sqlite-backup.py');m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m)
    path=Path(path).resolve(strict=True)
    with contextlib.closing(sqlite3.connect(path.as_uri()+'?mode=ro',uri=True,timeout=10)) as db:
        db.execute('PRAGMA query_only=ON');db.execute('BEGIN')
        m.verify(db)
    return True

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('database',nargs='?',default=os.environ.get('SQLITE_PATH'));a=p.parse_args()
    if not a.database:p.error('explicit database path or SQLITE_PATH required')
    try:check(a.database)
    except (OSError,ValueError,sqlite3.Error) as e:print('FAIL: SQLite ledger check ('+type(e).__name__+')',file=sys.stderr);return 1
    print('PASS: SQLite ledger, foreign keys and domain reconciliation');return 0
if __name__=='__main__':sys.exit(main())
