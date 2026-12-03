#!/usr/bin/env python3
"""Reproducible source checks; not Rust compilation or SQL execution."""
import ast, hashlib, json, shutil, subprocess, sys, tomllib
from pathlib import Path
root=Path(__file__).resolve().parents[1]
exclude={'target','.git','__pycache__','node_modules','.panel-work','artifacts'}
files=[p for p in root.rglob('*') if p.is_file() and not exclude.intersection(p.relative_to(root).parts)]
for line in (root/'tests/baseline_020.sha256').read_text().splitlines():
    h,name=line.split('  ',1)
    assert hashlib.sha256((root/name).read_bytes()).hexdigest()==h,name
print('PASS: 26 previous migrations and original specification SHA-256',flush=True)
assert [int(p.name[:4]) for p in sorted((root/'migrations').glob('*.sql'))]==list(range(1,27))
for suffix,parse in [('.py',lambda p:ast.parse(p.read_text(),filename=str(p))),('.json',lambda p:json.loads(p.read_text())),('.toml',lambda p:tomllib.loads(p.read_text()))]:
    candidates=[p for p in files if p.suffix==suffix]
    for p in candidates:parse(p)
    print(f'PASS: {len(candidates)} {suffix} syntax checks',flush=True)
if not shutil.which('node'):sys.exit('NOT RUN: JS checks require Node; static suite incomplete')
for p in files:
    if p.suffix in {'.js','.mjs'}:subprocess.run(['node','--check',str(p)],check=True)
print('PASS: JavaScript syntax',flush=True)
try:import yaml
except ImportError:sys.exit('NOT RUN: YAML checks require PyYAML; static suite incomplete')
for p in files:
    if p.suffix in {'.yaml','.yml'}:yaml.safe_load(p.read_text())
compose=yaml.safe_load((root/'compose.postgres-legacy.yaml').read_text())
services=compose['services'];assert 'MIGRATION_DATABASE_URL' not in services['app']['environment'];assert 'DATABASE_URL' not in services['migrate']['environment'];assert not services['postgres'].get('ports');assert services['migrate']['restart']=='no'
assert services['app']['depends_on']['migrate']['condition']=='service_completed_successfully'
assert services['migrate']['networks']==['database']
print('PASS: YAML syntax and static Compose credential/network separation',flush=True)
api=json.loads((root/'apps/web/api-specification.json').read_text());main=(root/'apps/sqlite-server/src/main.rs').read_text();assert api['info']['version']=='0.22.0'
for route in ['/reports/history','/reports/summary','/reports/export','/planning','/planning/notes','/planning/categories','/planning/export','/planning/{action}','/planning/recipient/{id}','/workspace','/workspace/{action}','/receipts/{journal}/{account}','/requests/{id}','/mini/exchange','/mini/view/{view}','/mini/logout','/telegram/mini']:
    assert route in api['paths'] and '"/api/v1'+route+'"' in main,route
print('PASS: report route declarations and OpenAPI version',flush=True)

assert services['app']['image']==services['migrate']['image'] and '0.22.0' in services['app']['image']
assert 'TELEGRAM_MINI_ORIGIN' in services['app']['environment'] and 'TELEGRAM_BOT_TOKEN' not in services['migrate']['environment']
assert api['paths']['/mini/view/{view}']['get']['security']==[{'mini':[]}]
assert api['paths']['/telegram/mini']['post']['security']==[{'session':[]}]
assert 'initDataUnsafe' not in (root/'apps/web/mini.js').read_text()
print('PASS: Mini App credential namespaces, opt-in config, image version (static)')

assert 'VELORA_MFA_KEY' in services['app']['environment'] and 'VELORA_MFA_KEY' not in services['migrate']['environment']
for route in ['/security/mfa','/security/mfa/begin','/security/mfa/confirm','/security/mfa/cancel','/security/mfa/change']:
    assert route in api['paths'] and '"/api/v1'+route+'"' in main,route
print('PASS: MFA routes and encryption key scope (static)')
for key in ('VELORA_DB_CONNECTIONS','VELORA_PASSWORD_SLOTS'):
    assert key in services['app']['environment'] and key not in services['migrate']['environment']
assert (root/'QUICKSTART.md').is_file()
print('PASS: panel resource settings are runtime-only (static)')

active=yaml.safe_load((root/'compose.yaml').read_text())
assert set(active['services'])=={'app'} and set(active['volumes'])=={'sqlite_data'}
assert 'SQLITE_PATH' in active['services']['app']['environment'] and 'DATABASE_URL' not in active['services']['app']['environment']
assert not active['services']['app'].get('ports')
assert 'VELORA_PAY_TARGETS' in active['services']['app']['environment']
ws=tomllib.loads((root/'Cargo.toml').read_text())['workspace']
assert 'apps/backend' not in ws['members'] and 'apps/sqlite-server' in ws['members'] and 'experiments/sqlite-core' in ws['members']
print('PASS: default Cargo and Compose use SQLite only (static)')
