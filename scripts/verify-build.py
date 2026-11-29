#!/usr/bin/env python3
"""Verify binary hashes and exact source identity. Does not execute any binary."""
import argparse, importlib.util, json, sys, tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('ci',ROOT/'scripts/ci-check.py');ci=importlib.util.module_from_spec(spec);spec.loader.exec_module(ci)

def verify(root,folder):
    m=json.loads((folder/'build-manifest.json').read_text())
    if m['version']!=tomllib.loads((root/'Cargo.toml').read_text())['workspace']['package']['version'] or m['workspace_tests']!='PASS' or m['source_sha256']!=ci.source_digest(root):raise ValueError('source/version/test mismatch')
    entries=m['files'];names=[x['name'] for x in entries]
    if len(names)!=3 or set(names)!={'velora-server','velora-terminal','Cargo.lock'}:raise ValueError('unexpected artifact list')
    for entry in entries:
        p=folder/entry['name']
        if p.is_symlink() or not p.is_file() or entry['bytes']!=p.stat().st_size or entry['sha256']!=ci.digest(p):raise ValueError('artifact mismatch: '+entry['name'])
    if ci.digest(root/'Cargo.lock')!=ci.digest(folder/'Cargo.lock'):raise ValueError('lockfile mismatch')

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('folder',type=Path);args=p.parse_args()
    try:verify(ROOT,args.folder);print('PASS: artifact integrity and workspace identity; not a signature or SQL test');return 0
    except (OSError,ValueError,KeyError,TypeError) as e:print('FAIL: '+str(e),file=sys.stderr);return 1
if __name__=='__main__':sys.exit(main())
