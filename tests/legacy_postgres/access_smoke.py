#!/usr/bin/env python3
"""Live HTTP security regression tests; run only on a disposable deployment."""
import os, uuid
from smoke import req, ok, make


def main():
    assert os.environ.get('ALLOW_DISPOSABLE_ACCESS_TEST') == '1'
    a, account, credentials = make()
    b, _, _ = make()
    assert req('/security/sessions')[0] == 401
    assert req('/developer/keys')[0] == 401
    second = ok('/auth/login', credentials)['token']
    third = ok('/auth/login', credentials)['token']
    sessions = ok('/security/sessions', token=a)
    assert len(sessions['items']) == 3
    assert len([s for s in sessions['items'] if s['current']]) == 1
    assert all('token_hash' not in s and 'token' not in s for s in sessions['items'])
    current = next(s['id'] for s in sessions['items'] if s['current'])
    second_id = next(s['id'] for s in ok('/security/sessions', token=second)['items'] if s['current'])
    assert req('/security/sessions/'+current+'/revoke', token=a, method='POST')[0] == 409
    assert req('/security/sessions/'+second_id+'/revoke', token=b, method='POST')[0] == 404
    assert ok('/security/sessions/'+second_id+'/revoke', token=a, method='POST')['revoked'] == 1
    assert req('/me', token=second)[0] == 401
    assert ok('/security/sessions/revoke-others', token=a, method='POST')['revoked'] == 1
    assert req('/me', token=third)[0] == 401
    assert len(ok('/security/sessions',token=a)['items']) == 1
    assert any(e['kind']=='ended' for e in ok('/security/sessions',token=a)['events'])
    k = ok('/developer/keys', {'label':'Account reader','scope':'accounts:read'}, a)
    token = k['key']; kid = k['id']
    assert token.startswith('vdev_') and len(token)==69
    listing = ok('/developer/keys',token=a)['items']
    assert all('token_hash' not in i and 'key' not in i for i in listing)
    assert not ok('/developer/keys',token=b)['items']
    assert req('/developer/keys/'+kid+'/revoke',token=b,method='POST')[0] == 404
    data=ok('/developer/accounts',token=token)
    assert data['simulation'] and len(data['items'])==1 and data['items'][0]['id']==account['id']
    assert req('/developer/history',token=token)[0]==403
    assert req('/me',token=token)[0]==401
    assert req('/developer/accounts',token=a)[0]==401
    assert req('/developer/accounts',token='vdev_'+uuid.uuid4().hex*2)[0]==401
    assert req('/developer/keys',{'label':'Forbidden','scope':'payments:write'},a)[0]==400
    # Key creation rate limit: invalid scope consumed a slot; use only three more issuances.
    history=ok('/developer/keys',{'label':'History','scope':'history:read'},a)['key']
    assert ok('/developer/history',token=history)['items']
    assert req('/developer/accounts',token=history)[0]==403
    ok('/developer/keys/'+kid+'/revoke',token=a,method='POST')
    assert req('/developer/accounts',token=token)[0]==401
    # Idempotent revocation and independently scoped key lifetime.
    ok('/developer/keys/'+kid+'/revoke',token=a,method='POST')
    ok('/auth/logout',token=a,method='POST')
    assert req('/me',token=a)[0]==401
    assert ok('/developer/history',token=history)['items']
    print('PASS: session isolation/revocation, login history, scoped keys, secret omission, read-only endpoint separation, independent expiry/revocation')

if __name__=='__main__': main()
