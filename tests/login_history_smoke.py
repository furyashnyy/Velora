#!/usr/bin/env python3
"""Retention, authenticated keyset paging, and linked Mini revocation on a disposable DB."""
from hashlib import sha256
from urllib.parse import quote
from smoke import make, ok, req
from sqlite_fixture import connect


def hashed(token):
    return sha256(token.encode()).digest()


def main():
    bank, _, user = make()
    foreign, _, _ = make()
    current_mini = 'b' * 64
    other_mini = 'c' * 64
    with connect(write=True) as db:
        uid = db.execute('SELECT id FROM users WHERE username=?', (user['username'],)).fetchone()[0]
        db.execute("UPDATE users SET email='login-journal@example.test',email_verified=1 WHERE id=?", (uid,))
        db.execute('INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,246810)', (uid,))
        db.execute('INSERT INTO mini_consents(user_id) VALUES(?)', (uid,))
        db.execute("INSERT INTO session_events(user_id,session_id,kind) VALUES(?,'keep-me','password_changed')", (uid,))
        for i in range(106):
            db.execute('INSERT INTO sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+1000)', (i.to_bytes(32, 'big'), uid))
        for i, child in enumerate((current_mini, other_mini, None, None)):
            parent = (10000 + i).to_bytes(32, 'big')
            db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+2000)',(parent,uid))
            if child:
                db.execute('INSERT INTO sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+1000)',(hashed(child),uid))
                db.execute('INSERT INTO mini_bank_sessions VALUES(?,?)',(hashed(child),parent))
        assert db.execute("SELECT count(*) FROM session_events WHERE user_id=? AND kind='login'", (uid,)).fetchone()[0] == 100
        assert db.execute("SELECT count(*) FROM session_events WHERE user_id=? AND kind='password_changed'", (uid,)).fetchone()[0] == 1
        assert db.execute("SELECT count(*) FROM mini_sessions WHERE user_id=?", (uid,)).fetchone()[0] == 4
    assert req('/security/login-history')[0] == 401
    assert req('/security/login-history?before=invalid',token=bank)[0] == 400
    sessions = ok('/security/sessions',token=current_mini)['items']
    assert len(sessions) == 109 and sessions[0]['current']
    assert len({s['id'] for s in sessions}) == 109
    route='/security/login-history';page=ok(route,token=bank);seen=[]
    first = page['items'][0]['session_id']
    while True:
        assert len(page['items']) == 5
        assert all(x['kind']=='login' for x in page['items'])
        seen+= [x['session_id'] for x in page['items']]
        if not page['next_cursor']: break
        page=ok(route+'?before='+quote(page['next_cursor']),token=current_mini)
    assert len(set(seen)) == len(seen) == 100
    assert sessions[0]['id'] != sessions[-1]['id']
    assert first not in {x['session_id'] for x in ok(route,token=foreign)['items']}
    assert req('/me',token=bank)[0] == 200
    current=next(x['id'] for x in sessions if x['current'])
    other=ok('/security/sessions',token=other_mini)['items'][0]['id']
    assert req('/security/sessions/'+current+'/revoke',token=current_mini,method='POST')[0]==409
    assert req('/security/sessions/'+other+'/revoke',token=foreign,method='POST')[0]==404
    assert ok('/security/sessions/'+other+'/revoke',token=current_mini,method='POST')['revoked']==1
    assert req('/me',token=other_mini)[0]==401
    with connect() as db:
        assert db.execute('SELECT count(*) FROM mini_sessions WHERE user_id=?',(uid,)).fetchone()[0]==3
    assert ok('/security/sessions/revoke-others',token=current_mini,method='POST')['revoked']==107
    assert req('/me',token=current_mini)[0]==200
    assert req('/me',token=foreign)[0]==200
    assert req('/me',token=bank)[0]==401
    remaining=ok('/security/sessions',token=current_mini)['items']
    assert len(remaining)==1 and remaining[0]['current']
    with connect() as db:
        assert db.execute('SELECT count(*) FROM mini_sessions WHERE user_id=?',(uid,)).fetchone()[0]==1
        assert db.execute('SELECT count(*) FROM session_events WHERE kind=\'login\' AND user_id=?',(uid,)).fetchone()[0]==100
        assert db.execute('SELECT count(*) FROM session_events WHERE kind=\'ended\' AND user_id=?',(uid,)).fetchone()[0]==108
        assert db.execute("SELECT session_id FROM session_events WHERE kind='password_changed' AND user_id=?",(uid,)).fetchone()[0]=='keep-me'
    assert ok('/security/sessions',token=current_mini)['has_others'] is False
    with connect(write=True) as db:
        db.execute('INSERT INTO mini_sessions(token_hash,user_id,expires_at) VALUES(?,?,unixepoch()+2000)',((44444).to_bytes(32,'big'),uid))
    snapshot=ok('/security/sessions',token=current_mini)
    assert len(snapshot['items'])==1 and snapshot['has_others'] is True
    assert ok('/security/sessions/revoke-others',token=current_mini,method='POST')['revoked']==0
    assert ok('/security/sessions',token=current_mini)['has_others'] is False
    print('PASS: 109 live sessions, 100 retained logins across 20 pages, isolated account and Mini parent revocation')


if __name__=='__main__':
    main()
