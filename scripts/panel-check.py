#!/usr/bin/env python3
"""Bounded Linux build / disposable PostgreSQL QA, intended for a dedicated panel server.
No Docker, installs, panel administration, or production credentials. Python 3.11+.
"""
import argparse, hashlib, importlib.util, json, os, re, secrets, shlex, shutil, signal, socket, subprocess, sys, tempfile, time, tomllib, urllib.request
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
WORK = ROOT / '.panel-work'
ART = ROOT / 'artifacts'
_spec = importlib.util.spec_from_file_location('velora_ci', ROOT/'scripts/ci-check.py')
ci = importlib.util.module_from_spec(_spec); _spec.loader.exec_module(ci)

def version():return tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version']

GIB = 1024**3
MIB = 1024**2
# This is a conservative soft stop; the panel's hard quota/cgroup is authoritative.
SOFT = 4 * GIB
RESERVE = 512 * MIB

def clean_env():
    # Allowlist prevents unrelated service credentials from reaching build scripts.
    allowed = {'PATH','HOME','USER','LOGNAME','SHELL','LANG','LANGUAGE','LC_ALL','LC_CTYPE','TZ','TERM','SYSTEMROOT','SSL_CERT_FILE','SSL_CERT_DIR','HTTP_PROXY','HTTPS_PROXY','NO_PROXY','http_proxy','https_proxy','no_proxy'}
    return {k:v for k,v in os.environ.items() if k in allowed}


def allocated(path):
    total=0; seen=set()
    for folder, dirs, files in os.walk(path, followlinks=False):
        for name in dirs+files:
            try: s=(Path(folder)/name).lstat()
            except FileNotFoundError: continue
            key=(s.st_dev,s.st_ino)
            if key not in seen:
                seen.add(key); total+=s.st_blocks*512
    return total

def guard():
    # Scan entire dedicated project, including registry, target, DB, and artifacts.
    panel=Path("/home/container")
    scope=panel if ROOT.is_relative_to(panel) else ROOT
    used=allocated(scope); free=shutil.disk_usage(scope).free
    if used>=SOFT or free<RESERVE:
        raise RuntimeError(f'disk soft limit: project={used//MIB} MiB, filesystem free={free//MIB} MiB')


def stop(proc):
    if proc.poll() is not None: return
    try: os.killpg(proc.pid,signal.SIGTERM)
    except ProcessLookupError: return
    try: proc.wait(timeout=8)
    except subprocess.TimeoutExpired:
        try: os.killpg(proc.pid,signal.SIGKILL)
        except ProcessLookupError: pass
        proc.wait()


def run(cmd, env, timeout=3600, stdin=None, capture=False, label=None):
    guard(); print('RUN:',label or ' '.join(cmd[:3]),flush=True)
    # Keep logs on console; capture only short trusted diagnostic outputs.
    # Do not log full argv/environment (can contain sensitive config).
    with tempfile.NamedTemporaryFile(dir=WORK) as tmp:
        if stdin is not None:
            tmp.write(stdin.encode());tmp.seek(0)
        with tempfile.NamedTemporaryFile(dir=WORK) as out:
            proc=subprocess.Popen(cmd,cwd=ROOT,env=env,stdin=tmp if stdin is not None else subprocess.DEVNULL,stdout=out if capture else None,start_new_session=True)
            deadline=time.monotonic()+timeout
            try:
                while proc.poll() is None:
                    if time.monotonic()>deadline: raise RuntimeError('stage timed out')
                    guard();time.sleep(2)
                guard()
                if proc.returncode:raise RuntimeError(f'{label or cmd[0]} failed: exit {proc.returncode}')
                if capture:
                    out.seek(0);data=out.read(1024*1024+1)
                    if len(data)>1024*1024:raise RuntimeError('diagnostic output too large')
                    return data.decode().strip()
            finally:stop(proc)


def require(*names):
    for name in names:
        if not shutil.which(name):raise RuntimeError(f'{name} missing; configure the Linux image first')


def build_env():
    env=clean_env()
    # Respect rustup already provisioned in the image; no downloads of toolchains here.
    if 'RUSTUP_HOME' in os.environ:env['RUSTUP_HOME']=os.environ['RUSTUP_HOME']
    env.update(TMPDIR=str(WORK),RUSTUP_AUTO_INSTALL='0',CARGO_HOME=str(WORK/'cargo'),CARGO_TARGET_DIR=str(WORK/'target'),CARGO_BUILD_JOBS='1',RAYON_NUM_THREADS='1',RUST_TEST_THREADS='1',CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0',CARGO_PROFILE_TEST_DEBUG='0',CARGO_PROFILE_DEV_CODEGEN_UNITS='1',CARGO_PROFILE_TEST_CODEGEN_UNITS='1',CARGO_PROFILE_RELEASE_LTO='false',CARGO_PROFILE_RELEASE_CODEGEN_UNITS='1',CARGO_PROFILE_RELEASE_OPT_LEVEL='1',CARGO_NET_RETRY='1',CARGO_HTTP_TIMEOUT='60')
    return env


def build(args):
    # Never leave a stale success manifest after a failed rebuild.
    for name in ('build-manifest.json','velora-server','velora-terminal','Cargo.lock'):(ART/name).unlink(missing_ok=True)
    require('cargo','rustc');env=build_env()
    rust=run(['rustc','--version'],env,capture=True)
    cargo=run(['cargo','--version'],env,capture=True)
    print(rust,cargo,sep='\n',flush=True)
    run([sys.executable,'scripts/source-guard.py','scan'],env,timeout=60)
    if not (ROOT/'Cargo.lock').exists():run(['cargo','generate-lockfile'],env,timeout=900)
    before=ci.source_digest(ROOT)
    run(['cargo','test','--workspace','--locked','-j','1'],env,timeout=7200)
    # Reuse the same target/profile; avoid holding debug and release trees at once.
    run(['cargo','build','--workspace','--locked','-j','1'],env,timeout=7200)
    if before!=ci.source_digest(ROOT):raise RuntimeError('source changed during build; rebuild')
    ART.mkdir(exist_ok=True)
    bins=[]
    for name in ('velora-server','velora-terminal'):
        source=WORK/'target/debug'/name
        if not source.is_file():raise RuntimeError(f'expected binary absent: {name}')
        guard();dest=ART/name;shutil.copy2(source,dest);guard()
        with dest.open('rb') as f:digest=hashlib.file_digest(f,'sha256').hexdigest()
        bins.append({'name':name,'bytes':dest.stat().st_size,'sha256':digest})
    run([str(ART/'velora-server'),'--version'],env,timeout=20)
    run([str(ART/'velora-terminal'),'help'],env,timeout=20)
    shutil.copy2(ROOT/'Cargo.lock',ART/'Cargo.lock')
    bins.append({'name':'Cargo.lock','bytes':(ART/'Cargo.lock').stat().st_size,'sha256':ci.digest(ART/'Cargo.lock')})
    (ART/'build-manifest.json').write_text(json.dumps({'version':version(),'source_sha256':ci.source_digest(ROOT),'profile':'dev (debug info disabled)','rust':rust,'cargo':cargo,'platform':os.uname().machine,'workspace_tests':'PASS','live_sql':'NOT RUN','files':bins},indent=2)+'\n')
    print('PASS: workspace tests and build; artifacts/ contains Linux binaries and manifest. SQL not checked.',flush=True)


def verified_binary():
    binary=ART/'velora-server';manifest=ART/'build-manifest.json'
    if not binary.is_file() or not manifest.is_file():raise RuntimeError('run successful build first')
    try:
        m=json.loads(manifest.read_text())
        if m['version']!=version() or m['workspace_tests']!='PASS' or m['source_sha256']!=ci.source_digest(ROOT):raise ValueError()
        entries=m['files'];names=[x['name'] for x in entries]
        if len(names)!=3 or set(names)!={'velora-server','velora-terminal','Cargo.lock'}:raise ValueError()
        for entry in entries:
            path=ART/entry['name']
            if path.is_symlink() or entry['bytes']!=path.stat().st_size or entry['sha256']!=ci.digest(path):raise ValueError()
        if ci.digest(ROOT/'Cargo.lock')!=ci.digest(ART/'Cargo.lock'):raise ValueError()
    except (OSError,ValueError,KeyError,StopIteration,TypeError):raise RuntimeError('build manifest mismatch; rebuild') from None
    return binary


def free_port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1',0));return sock.getsockname()[1]


def health(port,proc,timeout=60):
    deadline=time.monotonic()+timeout
    while time.monotonic()<deadline:
        guard()
        if proc.poll() is not None:raise RuntimeError(f'backend exited: {proc.returncode}')
        try:
            with urllib.request.urlopen(f'http://127.0.0.1:{port}/healthz',timeout=2) as r:
                if r.status==200:return
        except OSError:pass
        time.sleep(1)
    raise RuntimeError('health timeout')


def live(args):
    require('initdb','pg_ctl','psql','postgres')
    if os.geteuid()==0:raise RuntimeError('PostgreSQL requires an unprivileged user')
    binary=verified_binary()
    env={k:v for k,v in clean_env().items() if not k.lower().endswith('_proxy')};pgver=run(['postgres','--version'],env,capture=True)
    if not re.search(r'\b17\.',pgver):raise RuntimeError('PostgreSQL 17 required')
    names=(['smoke.py']+sorted(x.name for x in (ROOT/'tests').glob('*_smoke.py'))) if args.all else (args.test or ['smoke.py'])
    if args.mode=='bot':names=['bot']
    for name in names:
        base=Path(tempfile.mkdtemp(prefix='pg-',dir=WORK));data=base/'db';sock=base/'sock';sock.mkdir();password=secrets.token_hex(32);runtime=secrets.token_hex(32)
        passfile=base/'password';passfile.write_text(password+'\n');passfile.chmod(0o600)
        pgport=free_port();port=free_port()
        while port==pgport:port=free_port()
        try:
            run(['initdb','-D',str(data),'-U','velora_test','--auth=scram-sha-256','--pwfile='+str(passfile),'--no-locale','--encoding=UTF8'],env,timeout=90)
        except BaseException:
            shutil.rmtree(base)
            raise
        finally:passfile.unlink(missing_ok=True)
        pgopts=f'-h 127.0.0.1 -p {pgport} -k {shlex.quote(str(sock))} -c shared_buffers=32MB -c max_connections=20 -c work_mem=2MB -c maintenance_work_mem=32MB -c max_wal_size=128MB -c logging_collector=off'
        started=False;app=None;botlog=None
        try:
            started=True
            run(['pg_ctl','-D',str(data),'-l',str(base/'postgres.log'),'-o',pgopts,'-w','start'],env,timeout=60)
            pg=env|dict(PGHOST='127.0.0.1',PGPORT=str(pgport),PGUSER='velora_test',PGPASSWORD=password,PGDATABASE='postgres',PGCONNECT_TIMEOUT='5')
            run(['psql','-X','-v','ON_ERROR_STOP=1'],pg,stdin=f"CREATE ROLE velora_runtime LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD '{runtime}';\nREVOKE CREATE ON SCHEMA public FROM PUBLIC;",label='provision disposable roles',timeout=30)
            mig=env|{'MIGRATION_DATABASE_URL':f'postgresql://velora_test:{password}@127.0.0.1:{pgport}/postgres'}
            run([str(binary),'--migrate-only'],mig,timeout=180,label='apply all migrations')
            run([str(binary),'--migrate-only'],mig,timeout=180,label='verify migration replay')
            appenv=env|dict(DATABASE_URL=f'postgresql://velora_runtime:{runtime}@127.0.0.1:{pgport}/postgres',APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',ALLOWED_HOSTS=f'127.0.0.1:{port}',VELORA_MFA_KEY=secrets.token_hex(32),VELORA_DB_CONNECTIONS='4',VELORA_PASSWORD_SLOTS='1')
            if name=='bot':
                token=os.environ.get('TELEGRAM_BOT_TOKEN','')
                if not token:raise RuntimeError('TELEGRAM_BOT_TOKEN missing in secret environment')
                run([sys.executable,'scripts/telegram-check.py'],env|{'TELEGRAM_BOT_TOKEN':token},timeout=45,label='Telegram getMe / webhook preflight')
                appenv['TELEGRAM_BOT_TOKEN']=token
            if name=='bot':botlog=(base/'bot.log').open('w+b')
            def launch():return subprocess.Popen([str(binary)],cwd=ROOT,env=appenv,stdin=subprocess.DEVNULL,stdout=botlog,stderr=subprocess.STDOUT if botlog else None,start_new_session=True)
            app=launch();health(port,app)
            if name=='bot':
                print('Bot trial: send /start, /help, /balance, /notifications in your private chat now.',flush=True)
                until=time.monotonic()+args.seconds
                while time.monotonic()<until:
                    guard()
                    if app.poll() is not None:raise RuntimeError('backend stopped during bot trial')
                    time.sleep(2)
                health(port,app)
                # Only expose counts from known server markers, never raw logs/URLs.
                with (base/'bot.log').open('rb') as log:
                    log.seek(max(0,(base/'bot.log').stat().st_size-1024*1024));lines=log.read()
                polling=lines.count(b'Telegram polling started');replies=lines.count(b'Telegram reply delivered')
                failures=sum(lines.count(x) for x in (b'Telegram identity check failed',b'Telegram polling unavailable',b'Telegram command failed',b'Telegram reply not confirmed',b'worker stopped',b'Telegram webhook configured',b'Telegram webhook preflight unavailable'))
                print(f'Bot trial: polling={polling}, confirmed replies={replies}, observed errors={failures}',flush=True)
                if not polling or not replies or failures:raise RuntimeError('Telegram trial incomplete or errors observed; send a private command during the test')
                print('PASS: backend healthy and Telegram API confirmed at least one reply. Command content remains manual.')
            else:
                stop(app);app=launch();health(port,app)
                testenv=pg|{'TEST_BASE_URL':f'http://127.0.0.1:{port}','VELORA_NATIVE_DISPOSABLE':'1','REQUIRE_FUNDED_APPLICATION':'1'}
                for p in (ROOT/'tests').glob('*_smoke.py'):
                    for k in re.findall(r'ALLOW_DISPOSABLE_[A-Z_]+',p.read_text()):testenv[k]='1'
                if name=='products_smoke.py':run(['psql','-X','-v','ON_ERROR_STOP=1'],pg,stdin=(ROOT/'tests/reduced_tariff_DISPOSABLE_ONLY.sql').read_text(),timeout=30,label='disposable tariff fixture')
                result=run([sys.executable,'tests/'+name],testenv,timeout=600,capture=True)
                print(result)
                if re.search(r'\bSKIP(?:PED)?\b',result,re.I):raise RuntimeError('unexplained skip')
                if name=='mfa_smoke.py':run(['psql','-X','-v','ON_ERROR_STOP=1'],pg,stdin=(ROOT/'tests/mfa_permissions.sql').read_text(),timeout=30,label='MFA privilege checks')
            result=run(['psql','-X','-qAt','-v','ON_ERROR_STOP=1'],pg,stdin='BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;\n'+(ROOT/'tests/ledger_checks.sql').read_text()+'\nCOMMIT;',capture=True,timeout=60,label='ledger reconciliation')
            if result:raise RuntimeError('Ledger discrepancies returned')
            print('PASS: '+name+' / ledger',flush=True)
        finally:
            if app is not None:stop(app)
            if botlog is not None:botlog.close()
            if started:
                # No guard here: shutdown must still run after a disk-limit stop.
                result=subprocess.run(['pg_ctl','-D',str(data),'-m','immediate','-w','stop'],env=env,timeout=30,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
                if result.returncode and (data/'postmaster.pid').exists():raise RuntimeError('disposable PostgreSQL stop failed; cluster retained in .panel-work')
            shutil.rmtree(base)


def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('mode',choices=['build','live','bot']);p.add_argument('--confirm-disposable',action='store_true');p.add_argument('--test',action='append',choices=['smoke.py']+sorted(x.name for x in (ROOT/'tests').glob('*_smoke.py')));p.add_argument('--seconds',type=int,default=120);p.add_argument('--all',action='store_true',help='all smoke scenarios, one fresh cluster each')
    args=p.parse_args()
    if args.all and (args.test or args.mode!='live'):p.error('--all requires live and cannot be combined with --test')
    if args.test and args.mode!='live':p.error('--test requires live')
    if args.mode!='build' and not args.confirm_disposable:p.error('--confirm-disposable required')
    if args.mode=='bot' and not 30<=args.seconds<=600:p.error('--seconds must be 30–600')
    if not sys.platform.startswith('linux'):p.error('Linux required')
    def interrupted(*_):raise KeyboardInterrupt
    signal.signal(signal.SIGTERM,interrupted)
    # Prevent writes through pre-existing symlinks in managed paths.
    for path in (WORK,ART,WORK/'cargo',WORK/'target',ART/'velora-server',ART/'velora-terminal',ART/'Cargo.lock',ART/'build-manifest.json',WORK/'runner.lock'):
        if path.is_symlink():p.error('managed path cannot be a symlink')
    WORK.mkdir(mode=0o700,exist_ok=True)
    import fcntl
    with (WORK/'runner.lock').open('a') as lock:
        try:fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        except BlockingIOError:p.error('another panel-check is running')
        try:
            guard()
            if args.mode=='build':build(args)
            else:live(args)
        except KeyboardInterrupt:
            print('Interrupted; active child cleanup attempted',file=sys.stderr);return 130
        except (RuntimeError,OSError,subprocess.TimeoutExpired) as e:
            # Errors from child commands are represented by exit code, not secret-bearing URLs.
            print('FAIL:',type(e).__name__,str(e) if isinstance(e,RuntimeError) else 'OS/timeout error',file=sys.stderr);return 1
    return 0

if __name__=='__main__':sys.exit(main())
