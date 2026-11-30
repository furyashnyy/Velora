#!/usr/bin/env python3
"""Bounded Linux build / disposable SQLite QA, intended for a dedicated panel server.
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
    binary=verified_binary()
    env={k:v for k,v in clean_env().items() if not k.lower().endswith('_proxy')}
    if args.mode=='live':
        cmd=[sys.executable,'scripts/live-check.py','--confirm-disposable','--binary',str(binary)]
        for name in (args.test or ([] if args.all else ['smoke.py'])):cmd+=['--test',name]
        if args.all:cmd+=['--require-all']
        # Put all disposable SQLite databases under the monitored panel work directory.
        run(cmd,env|{'TMPDIR':str(WORK)},timeout=7200)
        return
    token=os.environ.get('TELEGRAM_BOT_TOKEN','')
    if not token:raise RuntimeError('TELEGRAM_BOT_TOKEN missing in secret environment')
    run([sys.executable,'scripts/telegram-check.py'],env|{'TELEGRAM_BOT_TOKEN':token},timeout=45,label='Telegram getMe / webhook preflight')
    with tempfile.TemporaryDirectory(prefix='sqlite-bot-',dir=WORK) as tmp:
        base=Path(tmp);port=free_port();appenv=env|dict(SQLITE_PATH=str(base/'test.sqlite3'),APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',ALLOWED_HOSTS=f'127.0.0.1:{port}',VELORA_MFA_KEY=secrets.token_hex(32),VELORA_PASSWORD_SLOTS='1',TELEGRAM_BOT_TOKEN=token)
        run([str(binary),'--init'],appenv,timeout=60,label='initialize disposable SQLite')
        with (base/'bot.log').open('w+b') as out:
            app=subprocess.Popen([str(binary)],cwd=ROOT,env=appenv,stdin=subprocess.DEVNULL,stdout=out,stderr=subprocess.STDOUT,start_new_session=True)
            try:
                health(port,app)
                print('Send /start, /help, /balance, /notifications to the test bot privately.',flush=True)
                until=time.monotonic()+args.seconds
                while time.monotonic()<until:
                    guard()
                    if app.poll() is not None:raise RuntimeError('backend stopped during bot trial')
                    time.sleep(2)
                health(port,app);out.seek(max(0,(base/'bot.log').stat().st_size-1024*1024));lines=out.read()
                polling=lines.count(b'Telegram polling started');replies=lines.count(b'Telegram reply delivered')
                failures=sum(lines.count(x) for x in (b'Telegram identity check failed',b'Telegram polling unavailable',b'Telegram command failed',b'Telegram reply not confirmed',b'worker stopped',b'Telegram webhook configured',b'Telegram webhook preflight unavailable'))
                print(f'Bot trial: polling={polling}, confirmed replies={replies}, observed errors={failures}',flush=True)
                if not polling or not replies or failures:raise RuntimeError('Telegram trial incomplete or errors observed')
                print('PASS: backend healthy and Telegram API confirmed a reply')
            finally:stop(app)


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
