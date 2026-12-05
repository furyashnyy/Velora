#!/usr/bin/env python3
"""Live HTTP MFA tests, only on isolated instance with generated VELORA_MFA_KEY.
Uses a standard-library independent RFC 6238 implementation, not a fixture API.
"""
import os, base64, hmac, hashlib, struct, time, concurrent.futures, secrets
from smoke import req, ok, make


def totp(secret, step=None):
    counter=int(time.time())//30 if step is None else step
    mac=hmac.new(base64.b32decode(secret),struct.pack('>Q',counter),hashlib.sha1).digest()
    return f'{(int.from_bytes(mac[mac[-1]&15:(mac[-1]&15)+4],"big")&0x7fffffff)%1000000:06d}'


def main():
    assert os.environ.get('ALLOW_DISPOSABLE_MFA_TEST')=='1'
    a,aa,ca=make();b,bb,cb=make()
    initial=ok('/security/mfa',token=a);assert initial['configured'] and not initial['enabled']
    assert req('/security/mfa')[0]==401
    assert req('/security/mfa/begin',{'password':'bad'},a)[0]==403
    second=ok('/auth/login',ca)['token']
    key=ok('/developer/keys',{'label':'old','scope':'accounts:read'},a)['key']
    p=ok('/security/mfa/begin',{'password':ca['password']},a);assert len(p['secret'])==32 and p['expires_in']==600 and p['uri'].startswith('otpauth://totp/')
    matrix=p['qr']
    side=len(matrix);assert 21<=side<=177 and (side-21)%4==0
    assert all(len(line)==side and set(line)<={'0','1'} for line in matrix)
    assert matrix[0].startswith('1111111') and matrix[1].startswith('1000001')
    assert req('/security/mfa/confirm',{'code':totp(p['secret'])},b)[0]==409
    assert req('/security/mfa/confirm',{'code':totp(p['secret'])},second)[0]==409
    assert ok('/security/mfa/cancel',token=a,method='POST')['ok']
    assert req('/security/mfa/confirm',{'code':totp(p['secret'])},a)[0]==409
    p=ok('/security/mfa/begin',{'password':ca['password']},a);secret=p['secret']
    counter=int(time.time())//30; activation=totp(secret,counter)
    enabled=ok('/security/mfa/confirm',{'code':activation},a);codes=enabled['recovery_codes'];assert len(codes)==len(set(codes))==8 and enabled['reauthenticate']
    assert req('/me',token=a)[0]==401 and req('/me',token=second)[0]==401
    assert req('/developer/accounts',token=key)[0]==401
    assert req('/auth/login',ca)[1]['error']=='mfa_required'
    # Activation code cannot be replayed (even within the accepted time window).
    assert req('/auth/login',{**ca,'code':activation})[1]['error']=='mfa_invalid'
    # Exactly one concurrent login using the same backup proof can succeed.
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        outcomes=list(pool.map(lambda _:req('/auth/login',{**ca,'code':codes[0]}),range(2)))
    assert sorted(status for status,_ in outcomes)==[200,403],outcomes
    a=next(d['token'] for status,d in outcomes if status==200)
    st=ok('/security/mfa',token=a);assert st['enabled'] and st['recovery_remaining']==7 and not {'secret','sealed','qr','uri'}.intersection(st)
    assert req('/developer/keys',{'label':'new','scope':'accounts:read'},a)[1]['error']=='mfa_required'
    new_key=ok('/developer/keys',{'label':'new','scope':'accounts:read','code':codes[1]},a)['key']
    assert req('/developer/accounts',token=new_key)[0]==200
    assert req('/security/password',{'current_password':ca['password'],'new_password':secrets.token_hex(24)},a)[1]['error']=='mfa_required'
    rotated=ok('/security/mfa/change',{'password':ca['password'],'code':codes[2],'action':'rotate'},a)['recovery_codes'];assert len(rotated)==8 and not set(rotated)&set(codes)
    assert req('/me',token=a)[0]==401 and req('/developer/accounts',token=new_key)[0]==401
    assert req('/auth/login',{**ca,'code':codes[3]})[1]['error']=='mfa_invalid'
    a=ok('/auth/login',{**ca,'code':rotated[0]})['token']
    next_password=secrets.token_hex(24)
    ok('/security/password',{'current_password':ca['password'],'new_password':next_password,'code':rotated[1]},a)
    assert req('/me',token=a)[0]==401
    ca['password']=next_password
    # Successful password replacement must retain MFA.
    assert req('/auth/login',ca)[1]['error']=='mfa_required'
    # Use another enrolled user's session to verify isolation before disabling.
    assert not ok('/security/mfa',token=b)['enabled']
    # Wait for the per-username login window to reset if needed (runner disposable only).
    time.sleep(61)
    a=ok('/auth/login',{**ca,'code':rotated[2]})['token']
    ok('/security/mfa/change',{'password':ca['password'],'code':rotated[3],'action':'disable'},a)
    assert req('/me',token=a)[0]==401
    a=ok('/auth/login',ca)['token'];assert not ok('/security/mfa',token=a)['enabled']
    assert ok('/me',token=a)['accounts'][0]['balance_minor']==aa['balance_minor']
    assert ok('/me',token=b)['accounts'][0]['balance_minor']==bb['balance_minor']
    # Exercise an actual TOTP login and replay with a second factor generation.
    q=ok('/security/mfa/begin',{'password':cb['password']},b)
    t=int(time.time())//30; first=totp(q['secret'],t)
    ok('/security/mfa/confirm',{'code':first},b)
    # Use the next window, accepted by the +/-1 tolerance. Avoid a rare adjacent code collision.
    fresh=totp(q['secret'],t+1)
    if fresh==first:
        time.sleep(31);fresh=totp(q['secret'],t+2)
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        attempts=list(pool.map(lambda _:req('/auth/login',{**cb,'code':fresh}),range(2)))
    assert sorted(status for status,_ in attempts)==[200,403],attempts
    b=next(d['token'] for status,d in attempts if status==200)
    assert ok('/security/mfa',token=b)['recovery_remaining']==8
    assert ok('/me',token=b)['accounts'][0]['balance_minor']==bb['balance_minor']
    print('PASS: MFA enrollment/cancel/session isolation/replay/concurrent TOTP/recovery/step-up/rotate/password retention/disable/no balance changes')
if __name__=='__main__':main()
