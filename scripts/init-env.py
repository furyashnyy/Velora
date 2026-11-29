#!/usr/bin/env python3
import os, secrets
from pathlib import Path
root=Path(__file__).resolve().parents[1]
path=root/'.env'
text=(root/'.env.example').read_text().replace('CHANGE_ME_RANDOM_HEX',secrets.token_hex(32)).replace('CHANGE_ME_OTHER_RANDOM_HEX',secrets.token_hex(32)).replace('VELORA_MFA_KEY=\n','VELORA_MFA_KEY='+secrets.token_hex(32)+'\n')
fd=os.open(path,os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600)
with os.fdopen(fd,'w') as f:f.write(text)
print('Created .env. Keep it private.')
