#!/usr/bin/env python3
"""One disposable DB per smoke test; never uses the original project's .env or volumes."""
import argparse, os, re, secrets, shutil, socket, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--confirm-disposable',action='store_true',required=True)
    p.add_argument('--test',action='append',choices=['smoke.py']+sorted(x.name for x in (ROOT/'tests/legacy_postgres').glob('*_smoke.py')))
    args=p.parse_args()
    if not shutil.which('docker'): p.error('Docker Engine + Compose v2 required; no tests run')
    subprocess.run(['docker','compose','version'],check=True)
    names=args.test or ['smoke.py']+sorted(x.name for x in (ROOT/'tests/legacy_postgres').glob('*_smoke.py'))
    with tempfile.TemporaryDirectory(prefix='velora-qa-') as tmp:
        work=Path(tmp)/'velora-finance'
        shutil.copytree(ROOT,work,ignore=shutil.ignore_patterns('.git','.env','.env.*','target','__pycache__','.panel-work','artifacts','*.dump','*.zip','*.log','*.bundle'))
        # Do not inherit external production DB/Compose environment or real Telegram credentials.
        env={k:v for k,v in os.environ.items() if not (k.startswith(('COMPOSE_','PG','POSTGRES_','ALLOW_DISPOSABLE_','TELEGRAM_','VELORA_','TEST_BASE_')) or k in {'DATABASE_URL','MIGRATION_DATABASE_URL','RUNTIME_DB_PASSWORD','ALLOWED_HOSTS','APP_ENV','APP_BIND','BANK_HOST','LANDING_HOST','REQUIRE_FUNDED_APPLICATION','GH_TOKEN','GITHUB_TOKEN','DOCKER_AUTH_CONFIG'})}
        runid='veloraqa'+secrets.token_hex(6)
        env.update(VELORA_IMAGE=runid+':test',COMPOSE_FILE='compose.postgres-legacy.yaml:compose.local.yaml')
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
        (work/'compose.local.yaml').write_text(f'services:\n  app:\n    ports: ["127.0.0.1:{port}:8080"]\n')
        (work/'.env').write_text(f'POSTGRES_DB=velora\nPOSTGRES_USER=velora\nPOSTGRES_PASSWORD={secrets.token_hex(32)}\nRUNTIME_DB_PASSWORD={secrets.token_hex(32)}\nAPP_ENV=development\nALLOWED_HOSTS=127.0.0.1:{port}\nBANK_HOST=\nLANDING_HOST=\nTELEGRAM_BOT_TOKEN=\nTELEGRAM_OWNER_IDS=\nVELORA_MFA_KEY={secrets.token_hex(32)}\n')
        (work/'.env').chmod(0o600)
        env['TEST_BASE_URL']=f'http://127.0.0.1:{port}'
        for path in (work/'tests/legacy_postgres').glob('*_smoke.py'):
            for k in re.findall(r'ALLOW_DISPOSABLE_[A-Z_]+',path.read_text()):env[k]='1'
        env['REQUIRE_FUNDED_APPLICATION']='1'
        def run(*cmd,**kw): return subprocess.run(cmd,cwd=work,env=env,check=True,**kw)
        def compose(*cmd,**kw): return run('docker','compose',*cmd,**kw)
        env['COMPOSE_PROJECT_NAME']=runid+'build';compose('config','--quiet');compose('build','app','migrate')
        failures=[]
        for i,name in enumerate(names):
            env['COMPOSE_PROJECT_NAME']=runid+str(i)
            print(f'=== {name} | isolated project {env["COMPOSE_PROJECT_NAME"]} ===',flush=True)
            try:
                compose('up','-d','--no-build')
                deadline=time.monotonic()+120
                while True:
                    try:
                        with urllib.request.urlopen(env['TEST_BASE_URL']+'/healthz',timeout=2) as r:
                            if r.status==200:break
                    except OSError:pass
                    if time.monotonic()>deadline:raise RuntimeError('health timeout')
                    time.sleep(2)
                # Restart verifies the runtime-only startup path and schema checks.
                compose('restart','app')
                deadline=time.monotonic()+60
                while True:
                    try:
                        with urllib.request.urlopen(env['TEST_BASE_URL']+'/healthz',timeout=2) as r:
                            if r.status==200:break
                    except OSError:pass
                    if time.monotonic()>deadline:raise RuntimeError('restart health timeout')
                    time.sleep(2)
                if name=='products_smoke.py':
                    compose('exec','-T','postgres','sh','-c','psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"',input=(work/'tests/reduced_tariff_DISPOSABLE_ONLY.sql').read_text(),text=True)
                result=run(sys.executable,'tests/legacy_postgres/'+name,capture_output=True,text=True)
                print(result.stdout,end='');print(result.stderr,end='',file=sys.stderr)
                if re.search(r'\bSKIP(?:PED)?\b',result.stdout,re.I):raise RuntimeError('unexplained skip')
                if name=='mfa_smoke.py':
                    compose('exec','-T','postgres','sh','-c','psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"',input=(work/'tests/mfa_permissions.sql').read_text(),text=True)
                run(sys.executable,'scripts/check-ledger-postgres-legacy.py')
                print(f'PASS {name}',flush=True)
            except (subprocess.CalledProcessError,RuntimeError) as e:
                failures.append(name);print(f'FAIL {name}: {e}',file=sys.stderr)
                if isinstance(e,subprocess.CalledProcessError):print(e.stdout or '',e.stderr or '',file=sys.stderr)
                try:compose('logs','--tail','100','app','migrate')
                except subprocess.CalledProcessError:pass
            finally:
                # Only this random project; never the caller's project.
                compose('down','--volumes','--remove-orphans')
        if failures:raise SystemExit('Failed: '+', '.join(failures))
        print('PASS: all selected disposable smoke tests and ledger checks')
if __name__=='__main__':main()
