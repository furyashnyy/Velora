#!/usr/bin/env python3
"""Create a private deployment configuration; never replace existing credentials."""
import argparse
import getpass
import os
import re
import secrets
from pathlib import Path

root=Path(__file__).resolve().parents[1]

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--domain',help='Use one HTTPS domain, e.g. arnos.dev (landing /, bank /bank)')
    parser.add_argument('--bank-host',help='Optional separate HTTPS bank hostname; requires --domain')
    parser.add_argument('--telegram',action='store_true',help='Prompt for a fresh bot token without echoing')
    parser.add_argument('--owner-ids',default='',help='Optional comma-separated numeric Telegram user IDs')
    parser.add_argument('--output',type=Path,default=root/'.env')
    args=parser.parse_args()
    domain=(args.domain or '').lower()
    if args.domain and (len(domain)>253 or not all(re.fullmatch(r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?',x) for x in domain.split('.'))):parser.error('invalid DNS domain (no scheme, path or port)')
    bank=(args.bank_host or '').lower()
    if args.bank_host and (not domain or bank==domain or len(bank)>253 or not all(re.fullmatch(r'[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?',x) for x in bank.split('.'))):parser.error('bank host must be a distinct DNS hostname and requires --domain')
    if args.owner_ids and (not args.telegram or not all(re.fullmatch(r'[1-9][0-9]{0,18}',x) and int(x)<=2**63-1 for x in args.owner_ids.split(',')) or len(set(args.owner_ids.split(',')))!=len(args.owner_ids.split(','))):parser.error('owner IDs require Telegram and distinct numeric user IDs')
    if args.output.exists() or args.output.is_symlink():parser.error('output already exists; preserve the current secrets')
    token=getpass.getpass('New Telegram bot token: ') if args.telegram else ''
    if args.telegram and not re.fullmatch(r'[0-9]+:[A-Za-z0-9_-]{20,100}',token):parser.error('invalid token format')
    text=(root/'docs/postgres-legacy.env.example').read_text().replace('CHANGE_ME_RANDOM_HEX',secrets.token_hex(32)).replace('CHANGE_ME_OTHER_RANDOM_HEX',secrets.token_hex(32)).replace('VELORA_MFA_KEY=\n','VELORA_MFA_KEY='+secrets.token_hex(32)+'\n')
    if domain:
        text=text.replace('APP_ENV=development','APP_ENV=production').replace('ALLOWED_HOSTS=localhost:8080,127.0.0.1:8080','ALLOWED_HOSTS='+domain).replace('VELORA_DB_CONNECTIONS=12','VELORA_DB_CONNECTIONS=4').replace('VELORA_PASSWORD_SLOTS=4','VELORA_PASSWORD_SLOTS=1')
    if bank:
        text=text.replace('ALLOWED_HOSTS='+domain+'\n','ALLOWED_HOSTS='+domain+','+bank+'\n').replace('BANK_HOST=\n','BANK_HOST='+bank+'\n').replace('LANDING_HOST=\n','LANDING_HOST='+domain+'\n')
    text=text.replace('# VELORA_RUST_IMAGE=rust:bookworm','VELORA_RUST_IMAGE=rust:bookworm')
    if token:
        text=text.replace('TELEGRAM_BOT_TOKEN=\n','TELEGRAM_BOT_TOKEN='+token+'\n').replace('TELEGRAM_OWNER_IDS=\n','TELEGRAM_OWNER_IDS='+args.owner_ids+'\n')
        if domain:text=text.replace('TELEGRAM_MINI_ORIGIN=\n','TELEGRAM_MINI_ORIGIN=https://'+(bank or domain)+'\n')
    fd=os.open(args.output,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
    with os.fdopen(fd,'w') as f:f.write(text)
    print('Created private environment file. Keep it private; do not commit.')

if __name__=='__main__':main()
