#!/usr/bin/env python3
"""Live v0.11 API and Telegram SQL protocol test. Disposable DB only; no real bot token needed."""
import os, uuid, secrets, concurrent.futures
from smoke import req, ok, make
from regulation_smoke import sql

def balance(token): return int(ok('/me',token=token)['accounts'][0]['balance_minor'])
def post(path,token,body=None,key=None): return ok(path,body,token,key,method='POST')
def main():
    assert os.environ.get('ALLOW_DISPOSABLE_ENGAGEMENT_TEST')=='1'
    a,aa,ca=make(); b,bb,cb=make()
    assert req('/notifications')[0]==401 and req('/loyalty')[0]==401
    assert ok('/notifications',token=a)['unread']==1
    ai=ok('/notifications',token=a)['items'][0]['event_id']; bi=ok('/notifications',token=b)['items'][0]['event_id']
    assert ai!=bi and req('/notifications/read',{'event_id':bi},a)[0]==404
    assert req('/notifications/read',{'event_id':123},a)[0]==400
    post('/notifications/read',a,{'event_id':ai});post('/notifications/read',a,{'event_id':ai})
    assert ok('/notifications',token=a)['unread']==0 and ok('/notifications',token=b)['unread']==1
    post('/transfers',a,{'from_id':aa['id'],'to_id':bb['id'],'amount_minor':'100'},str(uuid.uuid4()))
    assert ok('/notifications',token=a)['unread']==1 and ok('/notifications',token=b)['unread']==2
    post('/notifications/read',b,{'event_id':None});assert ok('/notifications',token=b)['unread']==0
    coffee=next(p for p in ok('/shop/products')['items'] if p['id']=='coffee')
    p=post('/shop/purchases',a,{'product':'coffee','version':coffee['version'],'quantity':2},str(uuid.uuid4()))['id']
    assert req('/loyalty/'+p+'/claim',token=b,method='POST')[0]==404
    before=balance(a)
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        out=list(pool.map(lambda _:post('/loyalty/'+p+'/claim',a),range(2)))
    reward=int(coffee['price_minor'])*2*200//10000
    assert all(int(x['amount_minor'])==reward for x in out) and sorted(x['replayed'] for x in out)==[False,True]
    assert balance(a)==before+reward
    assert ok('/loyalty',token=a)['earned_today_minor']==str(reward)
    assert any(n['kind']=='cashback' for n in ok('/notifications',token=a)['items'])
    assert not ok('/loyalty',token=b)['items']
    electronic=next(p for p in ok('/shop/products')['items'] if p['id']=='electronics')
    big=post('/shop/purchases',a,{'product':'electronics','version':electronic['version'],'quantity':2},str(uuid.uuid4()))['id']
    assert post('/loyalty/'+big+'/claim',a)['amount_minor']==str(1000-reward)
    assert ok('/loyalty',token=a)['earned_today_minor']=='1000'
    p2=post('/shop/purchases',a,{'product':'coffee','version':coffee['version'],'quantity':1},str(uuid.uuid4()))['id']
    assert req('/loyalty/'+p2+'/claim',token=a,method='POST')[0]==409
    # Simulate Bot API verified sender at the SQL boundary; all mutations rolled back.
    # Random test IDs are not sent to Telegram or used in production.
    h1=secrets.token_hex(32);h2=secrets.token_hex(32);tid=secrets.randbelow(10**12)+10**12
    sql(f"""BEGIN; DO $$ DECLARE a uuid; b uuid; r jsonb; BEGIN
      SELECT id INTO a FROM users WHERE username='{ca['username']}'; SELECT id INTO b FROM users WHERE username='{cb['username']}';
      IF telegram_summary({tid}) IS NOT NULL THEN RAISE EXCEPTION 'fixture collision'; END IF;
      PERFORM telegram_begin(a,decode('{h1}','hex'));
      IF (telegram_confirm(a,{tid})->>'error') IS DISTINCT FROM 'telegram_conflict' THEN RAISE EXCEPTION 'confirm before claim'; END IF;
      IF NOT telegram_claim(decode('{h1}','hex'),{tid}) THEN RAISE EXCEPTION 'claim rejected'; END IF;
      IF telegram_claim(decode('{h1}','hex'),{tid+1}) THEN RAISE EXCEPTION 'claim stolen'; END IF;
      IF (telegram_confirm(b,{tid})->>'error') IS DISTINCT FROM 'telegram_conflict' THEN RAISE EXCEPTION 'foreign confirm'; END IF;
      IF (telegram_confirm(a,{tid})->>'ok') IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'confirm failed'; END IF;
      IF telegram_summary({tid}) IS NULL THEN RAISE EXCEPTION 'summary missing'; END IF;
      PERFORM telegram_begin(b,decode('{h2}','hex'));
      IF telegram_claim(decode('{h2}','hex'),{tid}) THEN RAISE EXCEPTION 'duplicate Telegram ID'; END IF;
      PERFORM telegram_unlink(a);
      IF telegram_summary({tid}) IS NOT NULL THEN RAISE EXCEPTION 'revocation failed'; END IF;
      UPDATE telegram_challenges SET expires_at=now()-interval '1 second' WHERE user_id=b;
      IF telegram_claim(decode('{h2}','hex'),{tid}) THEN RAISE EXCEPTION 'expired code accepted'; END IF;
    END $$; ROLLBACK;""")
    print('PASS: inbox ownership/read markers, funded cashback/concurrent replay, two-sided Telegram linking at SQL boundary')
if __name__=='__main__':main()
