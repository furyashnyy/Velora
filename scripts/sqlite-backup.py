#!/usr/bin/env python3
"""Offline operator command; take a consistent SQLite online backup, never overwrite a file."""
import argparse, os, sqlite3, sys
from pathlib import Path

def verify(db):
    if db.execute('PRAGMA integrity_check').fetchall()!=[('ok',)]:raise ValueError('integrity check failed')
    if db.execute('PRAGMA foreign_key_check').fetchone() is not None:raise ValueError('foreign key check failed')
    if db.execute("SELECT 1 FROM sqlite_schema WHERE type='view' AND name='postings'").fetchone() is None:raise ValueError('not a Velora SQLite database')
    if db.execute('SELECT journal_id FROM postings GROUP BY journal_id,book,currency HAVING sum(amount)<>0 OR count(*)<>2 LIMIT 1').fetchone() is not None:raise ValueError('unbalanced ledger')
    if db.execute("SELECT id FROM account_balances WHERE kind IN ('deposit','fund') AND balance<0 LIMIT 1").fetchone() is not None:raise ValueError('negative spendable balance')

def backup(source,destination):
    source=Path(source).resolve(strict=True);destination=Path(destination)
    if not source.is_file() or source==destination.resolve():raise ValueError('invalid source or destination')
    # Only create a fresh, private file; do not overwrite database or backups.
    fd=os.open(destination,os.O_CREAT|os.O_EXCL|os.O_WRONLY,0o600);os.close(fd)
    try:
        src=sqlite3.connect(source.as_uri()+'?mode=ro',uri=True,timeout=5)
        try:
            dst=sqlite3.connect(destination,timeout=5)
            try:
                src.backup(dst,pages=128,sleep=0.05);verify(dst)
                dst.execute('PRAGMA journal_mode=DELETE')
            finally:dst.close()
        finally:src.close()
        with destination.open('rb') as f:os.fsync(f.fileno())
    except BaseException:
        destination.unlink(missing_ok=True);raise

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('source',type=Path);p.add_argument('destination',type=Path);a=p.parse_args()
    try:backup(a.source,a.destination)
    except (OSError,ValueError,sqlite3.Error):print('FAIL: SQLite backup could not be created or verified',file=sys.stderr);return 1
    print('PASS: consistent SQLite backup; integrity, foreign keys and ledger verified');return 0
if __name__=='__main__':sys.exit(main())
