#!/usr/bin/env python3
"""Run SQLite-specific tests and Rust build, without a PostgreSQL service."""
import argparse, os, pathlib, shutil, subprocess, sys
ROOT=pathlib.Path(__file__).resolve().parents[1]
MANIFEST=ROOT/'Cargo.toml'
def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--sql-only',action='store_true',help='only execute SQL/Python tests; no Rust claim');p.add_argument('--jobs',type=int,choices=(1,2),default=1);a=p.parse_args()
 env={k:v for k,v in os.environ.items() if not k.startswith(('TELEGRAM_','DATABASE_','MIGRATION_','POSTGRES_','RUNTIME_DB_','VELORA_','ALLOW_DISPOSABLE_')) and k not in ('GH_TOKEN','GITHUB_TOKEN')};env.update(CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0',CARGO_PROFILE_TEST_DEBUG='0',CARGO_BUILD_JOBS=str(a.jobs))
 result=subprocess.run([sys.executable,'-m','unittest','discover','-s','tests','-p','sqlite_*_test.py'],cwd=ROOT,env=env,check=False).returncode
 if result:return result
 if a.sql_only:print('PASS: SQLite SQL only; Rust NOT RUN');return 0
 if not shutil.which('cargo') or not shutil.which('rustc'):print('NOT RUN: cargo/rustc missing',file=sys.stderr);return 1
 lock=MANIFEST.with_name('Cargo.lock');args=['--manifest-path',str(MANIFEST)]
 if not lock.exists():
    r=subprocess.run(['cargo','generate-lockfile',*args],cwd=ROOT,env=env,check=False).returncode
    if r:return r
 return subprocess.run(['cargo','test',*args,'--workspace','--locked','--jobs',str(a.jobs)],cwd=ROOT,env=env,check=False).returncode
if __name__=='__main__':sys.exit(main())
