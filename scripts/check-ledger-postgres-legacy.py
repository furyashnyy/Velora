#!/usr/bin/env python3
"""Read-only ledger assertions against a running disposable Compose environment."""
from pathlib import Path
import subprocess, sys
root=Path(__file__).resolve().parents[1]
result=subprocess.run(['docker','compose','exec','-T','postgres','sh','-c','psql -X -qAt -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"'],cwd=root,input='BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;\n'+(root/'tests/ledger_checks.sql').read_text()+'\nCOMMIT;\n',text=True,capture_output=True)
if result.returncode:
    print(result.stderr,file=sys.stderr);sys.exit(result.returncode)
if result.stdout.strip():
    print('FAIL: unexpected reconciliation rows:\n'+result.stdout,file=sys.stderr);sys.exit(1)
print('PASS: ledger checks returned zero discrepancy rows')
