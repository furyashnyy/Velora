#!/usr/bin/env python3
"""Fail-closed inventory of PostgreSQL dependencies in the active runtime, not a parity proof."""
import json,pathlib,re,sys
ROOT=pathlib.Path(__file__).resolve().parents[1]
def inventory(root=ROOT):
    root=pathlib.Path(root)
    files=list((root/'apps/sqlite-server/src').rglob('*.rs'))+list((root/'experiments/sqlite-core/src').rglob('*.rs'))+[root/'Cargo.toml',root/'apps/sqlite-server/Cargo.toml',root/'experiments/sqlite-core/Cargo.toml',root/'compose.yaml',root/'Dockerfile',root/'.env.example']
    patterns={
      'postgres_driver':r'\b(?:PgPool|PgPoolOptions|PgConnection|Postgres)\b|\bpostgres\b',
      'postgres_connection':r'postgres(?:ql)?://|MIGRATION_DATABASE_URL|POSTGRES_[A-Z_]+|RUNTIME_DB_PASSWORD',
      'postgres_sql':r'::(?:uuid|text|jsonb|bigint|numeric|date|timestamptz)\b|\b(?:jsonb_build_object|jsonb_agg|pg_advisory_xact_lock|gen_random_uuid|ILIKE)\b|\binterval\s+\x27',
    }
    hits={}
    for p in files:
        text=p.read_text()
        # The startup guard explicitly rejects legacy connection URLs; not a dependency.
        text='\n'.join(line for line in text.splitlines() if 'Do not supply PostgreSQL URLs to SQLite candidate' not in line)
        text=re.sub(r'\buuid::Uuid\b','Uuid',text)
        found={k:len(re.findall(v,text,re.I)) for k,v in patterns.items()};found={k:v for k,v in found.items() if v}
        if found:hits[p.relative_to(root).as_posix()]=found
    functions=[]
    for p in sorted((root/'migrations').glob('*.sql')):
        functions.extend({'migration':p.name,'function':m.group(1).lower()} for m in re.finditer(r'\bCREATE\s+(?:OR\s+REPLACE\s+)?FUNCTION\s+([A-Za-z_][A-Za-z_0-9]*)\s*\(',p.read_text(),re.I))
    return {'active_runtime_postgres_indicators':hits,'historical_function_declarations':len(functions),'historical_unique_function_names':len({x['function'] for x in functions}),'functions':functions,'note':'No matching indicators is necessary but not sufficient: all product parity, import, Rust and HTTP tests are mandatory.'}
def main():
    report=inventory();print(json.dumps(report,indent=2));return 1 if report['active_runtime_postgres_indicators'] else 0
if __name__=='__main__':sys.exit(main())
