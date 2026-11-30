#!/usr/bin/env python3
"""Disposable SQLite HTTP integration with disabled Telegram transport. No real credentials.
"""
import os,hashlib,secrets
from smoke import req,ok,make
import sqlite_fixture as fixture

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MINI_TEST')=='1'
    a,aa,ca=make();b,bb,cb=make();before=ok('/me',token=a)
    t=123456789;t2=987654321
    assert req('/telegram/mini')[0]==401
    assert ok('/telegram/mini',token=a)['configured'] is False
    assert req('/telegram/mini',{'action':'enable','password':ca['password']},a)[0]==503
    assert req('/mini/exchange',{'init_data':'forged'})[0]==503
    assert req('/mini/view/home',token=a)[0]==503
    # No external bot in HTTP suite; separate Rust tests exercise signed initData.
    fixture.link(ca['username'],t);fixture.link(cb['username'],t2)
    mini='vmini_'+secrets.token_hex(32)
    fixture.seed_mini(ca['username'],mini)
    assert req('/me',token=mini)[0]==401
    assert ok('/telegram/mini',token=a)['active_sessions']==1
    assert not ok('/telegram/mini',token=b)['enabled']
    ok('/telegram/mini',{'action':'revoke'},a)
    assert ok('/telegram/mini',token=a)['active_sessions']==0
    fixture.seed_mini(ca['username'],mini)
    ok('/security/password',{'current_password':ca['password'],'new_password':secrets.token_hex(24)},a)
    assert fixture.mini_count(ca['username'])==0
    fixture.seed_mini(cb['username'],mini)
    ok('/telegram/unlink',token=b,method='POST')
    assert fixture.mini_count(cb['username'])==0
    assert ok('/me',token=b)['accounts'][0]['balance_minor']==bb['balance_minor']
    assert fixture.balance(aa['id'])==int(before['accounts'][0]['balance_minor'])
    fixture.ledger()
    print('PASS: disabled Mini HTTP, token namespace, revocation/password/unlink cascades; signed exchange covered by Rust tests')
if __name__=='__main__':main()
