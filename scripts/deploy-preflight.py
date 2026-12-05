#!/usr/bin/env python3
"""Validate Velora .env without printing values or making network requests.
Supports the literal KEY=value format produced by init-env.py (not general shell syntax).
"""
import argparse, re, sys
from pathlib import Path
from urllib.parse import urlsplit
ROOT=Path(__file__).resolve().parents[1]

def read_env(path):
    env={}
    for i,line in enumerate(path.read_text(encoding='utf-8-sig').splitlines(),1):
        if not line.strip() or line.lstrip().startswith('#'):continue
        k,sep,v=line.partition('=')
        if not sep or not re.fullmatch(r'[A-Z][A-Z0-9_]*',k) or k in env:raise ValueError(f'line {i}: invalid or duplicate key')
        if v!=v.strip() or any(c in v for c in ('\x00','\n','\r','"',"'",'`','$','#')):raise ValueError(f'{k}: use literal unquoted values without shell interpolation')
        env[k]=v
    return env

def authority(value):
    # Match the backend's current host model: DNS/IPv4, optional port, no IPv6 literal.
    if not re.fullmatch(r'[a-zA-Z0-9.-]+(?::[0-9]{1,5})?',value):return False
    host,sep,port=value.partition(':')
    if len(host)>253 or not all(re.fullmatch(r'[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?',x) for x in host.split('.')):return False
    return not sep or 1<=int(port)<=65535

def check(env):
    errors=[];warnings=[]
    def fail(key,msg):errors.append(f'{key}: {msg}')
    mode=env.get('APP_ENV','')
    if mode!='development':fail('APP_ENV','development required until SQLite live QA passes')
    if not re.fullmatch(r'/var/lib/velora/[A-Za-z0-9_-]+\.(?:sqlite3?|db)',env.get('SQLITE_PATH','')):fail('SQLITE_PATH','use an absolute file in the persistent /var/lib/velora directory')
    for key in ('VELORA_HTTP_PORT','VELORA_LOCAL_PORT'):
        value=env.get(key,'')
        if value and (not re.fullmatch(r'[0-9]{1,5}',value) or not 1<=int(value)<=65535):
            fail(key,'expected an explicit TCP port from 1 to 65535, or leave empty for 8080')
    hosts=[h.strip().lower() for h in env.get('ALLOWED_HOSTS','').split(',')]
    if not all(authority(h) for h in hosts) or len(hosts)!=len(set(hosts)):fail('ALLOWED_HOSTS','use distinct hostnames or IPv4, optionally with a port')
    bank,landing=(env.get(k,'').lower() for k in ('BANK_HOST','LANDING_HOST'))
    if bool(bank)!=bool(landing) or (bank and bank==landing):fail('BANK_HOST/LANDING_HOST','set both distinct hosts or neither')
    if bank and (bank not in hosts or landing not in hosts):fail('BANK_HOST/LANDING_HOST','must be in ALLOWED_HOSTS')
    role_hosts={v for v in (bank,landing) if v}
    for key in ('PAY_HOST','MERCHANT_HOST','TERMINAL_HOST','DEVELOPERS_HOST'):
        host=env.get(key,'').lower()
        if not host:continue
        if not bank or not landing:fail(key,'requires BANK_HOST and LANDING_HOST')
        if not authority(host) or host not in hosts:fail(key,'must be a hostname in ALLOWED_HOSTS')
        if host in role_hosts:fail(key,'must use a distinct hostname')
        role_hosts.add(host)
    for k,lo,hi in [('VELORA_PASSWORD_SLOTS',1,8)]:
        if k in env and (not re.fullmatch(r'[0-9]{1,3}',env[k]) or not lo<=int(env[k])<=hi):fail(k,f'expected {lo}–{hi}')
    key=env.get('VELORA_MFA_KEY','')
    if key and (not re.fullmatch(r'[0-9a-fA-F]{64}',key) or set(key)=={'0'}):fail('VELORA_MFA_KEY','invalid 32-byte hex secret')
    if not key:warnings.append('VELORA_MFA_KEY: unset; MFA enrollment unavailable and existing MFA users may be unable to sign in')
    token=env.get('TELEGRAM_BOT_TOKEN','')
    if token and not re.fullmatch(r'[0-9]+:[A-Za-z0-9_-]{20,100}',token):fail('TELEGRAM_BOT_TOKEN','invalid token format')
    owner=env.get('TELEGRAM_OWNER_ID','')
    if owner and (not re.fullmatch(r'[1-9][0-9]{0,18}',owner) or int(owner)>2**63-1):
        fail('TELEGRAM_OWNER_ID','expected one positive numeric Telegram ID; find it in the web bank under Profile → Telegram')
    if owner and not token:
        fail('TELEGRAM_OWNER_ID','requires TELEGRAM_BOT_TOKEN')
    for retired in ('TELEGRAM_OWNER_IDS','TELEGRAM_ADMIN_IDS','VELORA_CONTROL_BOOTSTRAP_USER_ID','VELORA_OWNER_RECOVERY'):
        if env.get(retired):warnings.append(retired+': ignored; use TELEGRAM_OWNER_ID for initial owner setup, and manage roles in the console')
    mini=env.get('TELEGRAM_MINI_ORIGIN','')
    if mini:
        try:
            u=urlsplit(mini);port=u.port;h=u.hostname or '';a=h+(f':{port}' if port is not None and port!=443 else '')
            good=u.scheme=='https' and not u.username and not u.password and not u.query and not u.fragment and u.path in ('','/') and authority(a) and a in hosts and (not bank or a==bank) and bool(token)
        except ValueError:good=False
        if not good:fail('TELEGRAM_MINI_ORIGIN','must be an allowed HTTPS bank origin and bot must be configured')
    for k in env:
        if k.startswith(('POSTGRES_','RUNTIME_DB_')) or k in ('DATABASE_URL','MIGRATION_DATABASE_URL','VELORA_DB_CONNECTIONS'):
            fail(k,'legacy configuration; remove from SQLite deployment')
    warnings.append('SQLite candidate: Rust/HTTP parity and data import remain unverified; use a private disposable environment')
    return errors,warnings

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--env',type=Path,default=ROOT/'.env');args=p.parse_args()
    try:errors,warnings=check(read_env(args.env))
    except (OSError,ValueError) as e:
        # OS exceptions may include path, not environment values.
        print('FAIL: '+str(e),file=sys.stderr);return 1
    for w in warnings:print('WARN: '+w)
    for e in errors:print('FAIL: '+e,file=sys.stderr)
    if not errors:print('PASS: configuration format and consistency; no connection or deployment tested')
    return int(bool(errors))
if __name__=='__main__':sys.exit(main())
