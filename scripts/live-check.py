#!/usr/bin/env python3
"""SQLite-only HTTP QA, one disposable database per test, no production secrets."""
import argparse, importlib.util, os, re, secrets, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
NAMES=['smoke.py']+sorted(p.name for p in (ROOT/'tests').glob('*_smoke.py'))

def wait(base,proc):
    until=time.monotonic()+30
    while time.monotonic()<until:
        if proc.poll() is not None:raise RuntimeError('server exited')
        try:
            with urllib.request.urlopen(base+'/healthz',timeout=1) as r:
                if r.status==200:return
        except OSError:pass
        time.sleep(.2)
    raise RuntimeError('health timeout')

def stop(proc):
    if proc.poll() is None:
        proc.terminate()
        try:proc.wait(15)
        except subprocess.TimeoutExpired:proc.kill();proc.wait()

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--confirm-disposable',action='store_true',required=True);p.add_argument('--binary',type=Path,default=ROOT/'target/debug/velora-server');p.add_argument('--test',action='append',choices=NAMES+['terminal_sale_live.py']);p.add_argument('--require-all',action='store_true',help='require full suite; cannot be combined with --test');a=p.parse_args()
    if a.require_all and a.test:p.error('--require-all cannot be combined with --test')
    if not a.binary.is_file():p.error('build the SQLite server first; no live tests executed')
    bin=a.binary.resolve();env={k:v for k,v in os.environ.items() if k in ('PATH','HOME','LANG','LC_ALL','SYSTEMROOT','SSL_CERT_FILE','SSL_CERT_DIR')};env.update(APP_ENV='development',VELORA_PASSWORD_SLOTS='1',TELEGRAM_BOT_TOKEN='',TELEGRAM_OWNER_IDS='',TELEGRAM_MINI_ORIGIN='')
    version=subprocess.check_output([str(bin),'--version'],env=env,text=True,timeout=10)
    if 'SQLite candidate' not in version:p.error('not the SQLite integration binary')
    spec=importlib.util.spec_from_file_location('backup',ROOT/'scripts/sqlite-backup.py');backup=importlib.util.module_from_spec(spec);spec.loader.exec_module(backup)
    failed=[]
    for name in (a.test or NAMES):
        with tempfile.TemporaryDirectory(prefix='velora-sqlite-qa-') as tmp:
            path=Path(tmp)/'test.sqlite3';log=Path(tmp)/'server.log';nonce=secrets.token_hex(32)
            marker=Path(tmp)/'.disposable';marker.write_text(nonce);marker.chmod(0o600)
            with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
            base=f'http://127.0.0.1:{port}';child=env|dict(SQLITE_PATH=str(path),APP_BIND=f'127.0.0.1:{port}',ALLOWED_HOSTS=f'127.0.0.1:{port}',TEST_BASE_URL=base,VELORA_MFA_KEY=secrets.token_hex(32))
            child.update(VELORA_DISPOSABLE_SQLITE=str(path),VELORA_DISPOSABLE_NONCE=nonce)
            # Two bounded Argon2 slots are necessary for the concurrent MFA replay assertion.
            if name=='terminal_sale_live.py':
                child.update({k:os.environ[k] for k in ('CHROMIUM_PATH','VELORA_SCREENSHOTS') if k in os.environ})
            if name=='mfa_smoke.py':child['VELORA_PASSWORD_SLOTS']='2'
            child.update({k:'1' for k in re.findall(r'ALLOW_DISPOSABLE_[A-Z_]+',(ROOT/'tests'/name).read_text())});child['REQUIRE_FUNDED_APPLICATION']='1'
            proc=None
            try:
                subprocess.run([str(bin),'--init'],env=child,check=True,timeout=60)
                if name=='products_smoke.py':
                    with sqlite3.connect(path) as db:db.executescript((ROOT/'tests/reduced_tariff_DISPOSABLE_ONLY.sql').read_text())
                with log.open('ab') as out:
                    proc=subprocess.Popen([str(bin)],env=child,stdout=out,stderr=subprocess.STDOUT);wait(base,proc);stop(proc)
                    proc=subprocess.Popen([str(bin)],env=child,stdout=out,stderr=subprocess.STDOUT);wait(base,proc)
                    result=subprocess.run([sys.executable,str(ROOT/'tests'/name)],env=child,text=True,capture_output=True,timeout=180)
                    print(result.stdout,end='');print(result.stderr,end='',file=sys.stderr)
                    if result.returncode or re.search(r'\bSKIP(?:PED)?\b',result.stdout,re.I):raise RuntimeError('smoke failed or skipped')
                stop(proc)
                with sqlite3.connect(path.as_uri()+'?mode=ro',uri=True) as db:backup.verify(db)
                print('PASS:',name,flush=True)
            except (OSError,RuntimeError,ValueError,subprocess.SubprocessError) as e:
                failed.append(name);print('FAIL:',name,type(e).__name__,file=sys.stderr)
            finally:
                if proc is not None:stop(proc)
    print('FAILURES:',failed,flush=True)
    return int(bool(failed))
if __name__=='__main__':sys.exit(main())
