#!/usr/bin/env python3
"""Independent, fail-closed CI gates with machine-readable report and build artifact checks."""
import argparse, hashlib, json, os, platform, shutil, subprocess, sys, time, tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]

def digest(path):
    with path.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()

def source_digest(root):
    files=[]
    for folder in ('apps/sqlite-server','experiments/sqlite-core','apps/web','crates','sdk'):
        for p in (root/folder).rglob('*'):
            if p.is_file() and not {'target','__pycache__'}.intersection(p.relative_to(root).parts):files.append(p)
    files.extend([root/'Cargo.toml',root/'Cargo.lock'])
    h=hashlib.sha256()
    for p in sorted(files):
        h.update(p.relative_to(root).as_posix().encode());h.update(b'\0');h.update(bytes.fromhex(digest(p)))
    return h.hexdigest()

def gates(args):
    env=os.environ.copy();env.update(CARGO_INCREMENTAL='0',CARGO_PROFILE_DEV_DEBUG='0',CARGO_PROFILE_TEST_DEBUG='0',CARGO_BUILD_JOBS=str(args.jobs))
    # Never supply application secrets to build or test subprocesses.
    for k in list(env):
        if k.startswith(('TELEGRAM_','DATABASE_','MIGRATION_','POSTGRES_','RUNTIME_DB_','VELORA_','ALLOW_DISPOSABLE_')) or k in ('APP_ENV','APP_BIND','ALLOWED_HOSTS','BANK_HOST','LANDING_HOST','PAY_HOST','MERCHANT_HOST','TERMINAL_HOST','DEVELOPERS_HOST','GH_TOKEN','GITHUB_TOKEN','TEST_BASE_URL'):env.pop(k)
    results=[]
    def run(name,cmd,timeout=1800):
        start=time.monotonic();print('=== '+name+' ===',flush=True)
        if shutil.which(cmd[0]) is None:state,detail='NOT RUN','tool missing: '+cmd[0]
        else:
            try:
                code=subprocess.run(cmd,cwd=ROOT,env=env,timeout=timeout,check=False).returncode
                state,detail=('PASS' if code==0 else 'FAIL'),f'exit {code}'
            except subprocess.TimeoutExpired:state,detail='FAIL','timeout'
            except OSError:state,detail='FAIL','process error'
        results.append({'name':name,'status':state,'detail':detail,'seconds':round(time.monotonic()-start,2)});return state=='PASS'
    def skip(name,reason):results.append({'name':name,'status':'NOT RUN','detail':reason,'seconds':0})
    out=ROOT/'artifacts'/'ci';out.mkdir(parents=True,exist_ok=True)
    for name in ('velora-server','velora-terminal','Cargo.lock','build-manifest.json'):(out/name).unlink(missing_ok=True)
    clean=run('source safety',[sys.executable,'scripts/source-guard.py','scan'])
    static=run('static',[sys.executable,'scripts/static-check.py'])
    unit=run('QA tools',[sys.executable,'-m','unittest','discover','-s','tests','-p','*_test.py'])
    reference_ui=run('Reference UI logic',['node','tests/reference_ui_test.js'],60)
    cargo=run('cargo version',['cargo','--version']);rust=run('rustc version',['rustc','--version'])
    lock=False
    if cargo and rust and clean:
        lock=run('dependency resolution',['cargo','metadata','--locked','--format-version','1','--no-deps']) if (ROOT/'Cargo.lock').exists() else run('generate real lockfile',['cargo','generate-lockfile'])
    else:skip('dependency resolution','toolchain or source guard unavailable')
    if lock:
        before=source_digest(ROOT)
        tested=run('workspace tests',['cargo','test','--workspace','--locked','--jobs',str(args.jobs)])
        built=run('workspace build',['cargo','build','--workspace','--locked','--jobs',str(args.jobs)])
        # Do not publish a binary if any pre-build gate failed.
        unchanged=before==source_digest(ROOT)
        results.append({'name':'source unchanged during build','status':'PASS' if unchanged else 'FAIL','detail':'workspace identity check','seconds':0})
        if tested and built and static and unit and reference_ui and clean and unchanged:
            binaries=['velora-server','velora-terminal'];target=Path(env.get('CARGO_TARGET_DIR',str(ROOT/'target')))
            if not target.is_absolute():target=ROOT/target
            ok=run('server version',[str(target/'debug'/binaries[0]),'--version'],30)
            ok=run('terminal help',[str(target/'debug'/binaries[1]),'help'],30) and ok
            if ok:
                for name in binaries:shutil.copy2(target/'debug'/name,out/name)
                shutil.copy2(ROOT/'Cargo.lock',out/'Cargo.lock')
                manifest={'version':tomllib.loads((ROOT/'Cargo.toml').read_text())['workspace']['package']['version'],'source_sha256':source_digest(ROOT),'platform':platform.machine(),'rust':subprocess.check_output(['rustc','--version'],cwd=ROOT,env=env,text=True,timeout=20).strip(),'cargo':subprocess.check_output(['cargo','--version'],cwd=ROOT,env=env,text=True,timeout=20).strip(),'profile':'dev (debug info disabled)','workspace_tests':'PASS','live_sql':'NOT RUN','files':[{'name':name,'bytes':(out/name).stat().st_size,'sha256':digest(out/name)} for name in binaries+['Cargo.lock']]}
                (out/'build-manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
        else:skip('binary publication','one or more required gates failed')
        if args.strict:
            run('format',['cargo','fmt','--all','--check']);run('clippy',['cargo','clippy','--workspace','--all-targets','--locked','--','-D','warnings'])
    else:
        skip('workspace tests','lockfile unavailable');skip('workspace build','lockfile unavailable')
    (out/'report.json').write_text(json.dumps({'gates':results},indent=2)+'\n')
    for r in results:print(r['status'],r['name'],r['detail'])
    return 0 if all(r['status']=='PASS' for r in results) and (out/'build-manifest.json').exists() else 1

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--jobs',type=int,choices=[1,2],default=1);p.add_argument('--strict',action='store_true');return gates(p.parse_args())
if __name__=='__main__':sys.exit(main())
