#!/usr/bin/env python3
"""Run independent build gates on the actual local toolchain. Never deploys or starts containers.
By default requires backend, lockfiles, static checks and Docker config. Add --mobile to require native check.
Only --generate-lockfiles allows creating Cargo.lock. Non-zero unless all requested gates pass.
"""
import argparse, shutil, subprocess, sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--generate-lockfiles',action='store_true')
    p.add_argument('--mobile',action='store_true',help='also require Tauri cargo check (desktop prerequisites)')
    p.add_argument('--skip-docker-config',action='store_true',help='explicitly omit Compose validation; does not validate deployment')
    args=p.parse_args();results=[]
    def run(label,cmd,cwd=ROOT):
        if shutil.which(cmd[0]) is None:
            results.append((label,'NOT RUN',f'{cmd[0]} not found'));return False
        print(f'\n=== {label} ===',flush=True)
        try: rc=subprocess.run(cmd,cwd=cwd,check=False).returncode
        except OSError as e: results.append((label,'FAIL',str(e)));return False
        results.append((label,'PASS' if rc==0 else 'FAIL',f'exit {rc}'));return rc==0
    def skip(label,reason):results.append((label,'NOT RUN',reason))
    run('Static source checks',[sys.executable,'scripts/static-check.py'])
    cargo=run('Cargo version',['cargo','--version']);rust=run('Rust compiler version',['rustc','--version'])
    def workspace(path,label,targets):
        if not (cargo and rust):
            skip(label+' lockfile','Rust/Cargo unavailable')
            for name,_ in targets:skip(label+' '+name,'Rust/Cargo unavailable')
            return
        if not (path/'Cargo.lock').exists():
            if not args.generate_lockfiles:
                skip(label+' lockfile','missing; use --generate-lockfiles explicitly')
                for name,_ in targets:skip(label+' '+name,'missing lockfile')
                return
            if not run(label+' generate lockfile',['cargo','generate-lockfile'],path):
                for name,_ in targets:skip(label+' '+name,'lockfile generation failed')
                return
        else:results.append((label+' lockfile','PASS','present; --locked enforced below'))
        for name,cmd in targets:run(label+' '+name,cmd,path)
    workspace(ROOT,'Root',[
        ('compile',['cargo','check','--workspace','--all-targets','--locked']),
        ('unit tests',['cargo','test','--workspace','--locked']),
        ('format',['cargo','fmt','--all','--check']),
        ('lint',['cargo','clippy','--workspace','--all-targets','--locked','--','-D','warnings']),
    ])
    if args.mobile:
        workspace(ROOT/'apps/mobile/src-tauri','Mobile',[
            ('compile',['cargo','check','--locked']),('format',['cargo','fmt','--all','--check']),
        ])
    if not args.skip_docker_config:
        run('Compose version',['docker','compose','version'])
        # config --quiet avoids printing resolved secrets. No container or volume is touched.
        run('Compose configuration',['docker','compose','-f','compose.yaml','-f','compose.local.yaml','config','--quiet'])
    print('\n=== BUILD GATE RESULTS ===')
    for label,status,detail in results:print(f'{status:8} {label}: {detail}')
    if args.skip_docker_config:print('EXCLUDED Compose config by explicit flag')
    if not args.mobile:print('EXCLUDED Mobile native check (use --mobile)')
    if any(status!='PASS' for _,status,_ in results):return 1
    print('PASS: requested build gates only; not a live PostgreSQL or Docker deployment test');return 0
if __name__=='__main__':sys.exit(main())
