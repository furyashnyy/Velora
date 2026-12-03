#!/usr/bin/env python3
"""Deterministic source manifest and pre-publication checks. Never prints secret values."""
import argparse, hashlib, json, os, re, stat, sys
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]
MANIFEST = 'source-manifest.json'
SKIP_DIRS = {'.git', 'target', '__pycache__', 'node_modules', '.panel-work', 'artifacts', '.pytest_cache'}
BLOCK_SUFFIX = {'.pem', '.key', '.p12', '.pfx', '.jks', '.keystore', '.dump', '.log', '.apk', '.ipa', '.zip', '.bundle', '.sqlite', '.sqlite3', '.db'}
SECRET_PATTERNS = {
    'Telegram token': re.compile(rb'(?<![A-Za-z0-9_])\d{8,12}:[A-Za-z0-9_-]{30,100}(?![A-Za-z0-9_-])'),
    'panel key': re.compile(rb'(?<![A-Za-z0-9_])(?:hydro|ptlc|ptla)_[A-Za-z0-9_-]{24,}(?![A-Za-z0-9_-])'),
    'GitHub token': re.compile(rb'(?<![A-Za-z0-9_])(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})'),
    'private key': re.compile(rb'-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----'),
}

def paths(root):
    for directory, dirs, names in os.walk(root, followlinks=False):
        base = Path(directory)
        for name in sorted(dirs):
            if (base/name).is_symlink(): raise ValueError(f'symlink: {(base/name).relative_to(root)}')
        dirs[:] = sorted(n for n in dirs if n not in SKIP_DIRS and (base/n).relative_to(root).as_posix() != 'apps/mobile/src-tauri/gen')
        for name in sorted(names):
            path = base/name; rel = path.relative_to(root).as_posix()
            # Linked worktrees have a path-dependent .git file, not a directory.
            if rel == MANIFEST or name == '.git': continue
            if path.is_symlink() or not stat.S_ISREG(path.lstat().st_mode): raise ValueError(f'not a regular file: {rel}')
            if name == '.env' or (name.startswith('.env.') and name != '.env.example') or path.suffix.lower() in BLOCK_SUFFIX or re.search(r'\.(?:sqlite3?|db)-(?:wal|shm|journal)$', name, re.I):
                raise ValueError(f'private/generated file in source: {rel}')
            yield rel,path

def inventory(root):
    result = []
    for rel,path in paths(root):
        data = path.read_bytes()
        for kind, pattern in SECRET_PATTERNS.items():
            if pattern.search(data): raise ValueError(f'possible {kind}: {rel}')
        result.append({'path':rel,'bytes':len(data),'sha256':hashlib.sha256(data).hexdigest()})
    return sorted(result,key=lambda x:x['path'])

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('mode',choices=['scan','write','verify']);p.add_argument('--root',type=Path,default=ROOT);args=p.parse_args()
    root=args.root.resolve()
    try:
        if not (root/'Cargo.toml').is_file():raise ValueError('workspace root missing')
        entries=inventory(root)
        payload={'format':1,'files':entries}
        target=root/MANIFEST
        if target.is_symlink():raise ValueError('manifest symlink')
        if args.mode=='write':target.write_text(json.dumps(payload,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
        elif args.mode=='verify':
            if json.loads(target.read_text(encoding='utf-8'))!=payload:raise ValueError('source manifest mismatch (files added, removed or changed)')
        print(f'PASS: {len(entries)} source files; {args.mode}; secret patterns checked (not a complete secret audit)')
        return 0
    except (OSError,ValueError,TypeError) as e:
        print('FAIL: '+str(e),file=sys.stderr);return 1
if __name__=='__main__':sys.exit(main())
