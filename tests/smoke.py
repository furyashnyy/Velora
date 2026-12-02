#!/usr/bin/env python3
"""Run against a disposable started instance, never production. Stdlib only."""
import json, os, urllib.request, urllib.error, uuid, concurrent.futures
BASE=os.environ.get('TEST_BASE_URL','http://127.0.0.1:8080')
def req(path, data=None, token=None, key=None, method=None):
    headers={'Content-Type':'application/json'}
    if token: headers['Authorization']='Bearer '+token
    if key: headers['Idempotency-Key']=key
    request=urllib.request.Request(BASE+'/api/v1'+path,data=json.dumps(data).encode() if data is not None else None,headers=headers,method=method)
    try:
        with urllib.request.urlopen(request,timeout=20) as r: return r.status,json.load(r)
    except urllib.error.HTTPError as e:
        body=e.read()
        try: return e.code,json.loads(body)
        except (UnicodeDecodeError,json.JSONDecodeError): return e.code,body.decode(errors='replace')
def ok(*a,**kw):
    code,data=req(*a,**kw);assert code==200,(code,data);return data
def make():
    c={'username':'test_'+uuid.uuid4().hex[:16],'password':uuid.uuid4().hex};t=ok('/auth/register',c)['token'];m=ok('/me',token=t)['accounts'][0];assert req('/auth/register',c)[0]==409;return t,m,c

def receive_card(token, bank='velora'):
    cards=ok('/cards',token=token)['items']
    card=next((c for c in cards if c['bank']==bank and c['status']=='active' and c['currency']=='SIM:VLR'),None)
    cid=card['id'] if card else ok('/cards',{'design':'azure','network':'velora','currency':'SIM:VLR','bank':bank},token,str(uuid.uuid4()))['id']
    return ok('/cards/'+cid,token=token)['card']

def transfer_body(sender, source, receiver, amount, bank='velora'):
    card=receive_card(receiver,bank)
    q=ok('/transfers/quote',{'from_id':source,'card_number':card['number'],'amount_minor':str(amount)},sender)
    option=next(x for x in q['options'] if x['bank_name']==card['bank_name'])
    return {'quote_id':option['quote_id']}

def send_to_card(sender,source,receiver,amount,bank='velora'):
    return ok('/transfers',transfer_body(sender,source,receiver,amount,bank),sender,str(uuid.uuid4()))

def main():
    assert req('/me')[0]==401
    catalog=ok('/catalog'); assert len(catalog['currencies'])==3; assert sum(x['kind']=='central_bank' for x in catalog['institutions'])==3
    a,aa,ca=make();b,bb,cb=make();start_a=int(aa['balance_minor']);start_b=int(bb['balance_minor']);assert start_a>100
    assert len(ok('/history',token=a)['items'])==1
    card=receive_card(b); pan=card['number']
    assert len(pan)==17 and pan.startswith('0') and pan.isascii() and pan.isdigit()
    assert sum(int(x) if i%2==0 else int(x)*2-9*(int(x)>4) for i,x in enumerate(pan))%10==5
    assert 'number' not in ok('/cards',token=b)['items'][0]
    assert req('/cards/'+card['id'],token=a)[0]==404
    q={'from_id':aa['id'],'card_number':pan,'amount_minor':'100'}
    assert req('/transfers/quote',q,b)[0]==404
    assert req('/transfers/quote',{**q,'amount_minor':'0'},a)[0]==400
    assert req('/transfers/quote',{**q,'card_number':('4'+pan[1:])},a)[0]==400
    unknown='0'*16+'5' if pan!='0'*16+'5' else '0'*15+'18'
    assert req('/transfers/quote',{**q,'card_number':unknown},a)[0]==400
    grouped=f'{pan[:5]} {pan[5:9]}-{pan[9:13]} {pan[13:]}'
    preview=ok('/transfers/quote',{**q,'card_number':grouped},a)
    assert preview['last_four']==pan[-4:] and preview['currency']=='SIM:VLR' and len(preview['options'])==1
    assert set(preview['options'][0])=={'quote_id','bank_name'}
    p={'quote_id':preview['options'][0]['quote_id']};k=str(uuid.uuid4())
    assert req('/transfers',p,b,str(uuid.uuid4()))[0]==400
    assert req('/transfers',{'from_id':aa['id'],'to_id':bb['id'],'amount_minor':'100'},a,str(uuid.uuid4()))[0]==422
    assert req('/settlements',{'from_id':aa['id'],'to_id':bb['id'],'amount_minor':'100'},a,str(uuid.uuid4()))[0]==400
    result=ok('/transfers',p,a,k)
    assert result['status']=='settled' and ok('/transfers',p,a,k)['id']==result['id']
    assert req('/transfers',p,a,str(uuid.uuid4()))[0]==400
    newp=transfer_body(a,aa['id'],b,101)
    assert req('/transfers',newp,a,k)[0]==409
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==start_a-100
    assert int(ok('/me',token=b)['accounts'][0]['balance_minor'])==start_b+100
    frozen=ok('/cards/'+card['id']+'/status',{'version':card['version'],'status':'frozen'},b)
    assert req('/transfers',newp,a,str(uuid.uuid4()))[0]==400
    ok('/cards/'+card['id']+'/status',{'version':frozen['version'],'status':'active'},b)
    bodies=[transfer_body(a,aa['id'],b,start_a-100) for _ in range(2)]
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        statuses=list(pool.map(lambda body:req('/transfers',body,a,str(uuid.uuid4()))[0],bodies))
    assert sorted(statuses)==[200,409],statuses
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==0
    assert int(ok('/me',token=b)['accounts'][0]['balance_minor'])==start_a+start_b
    ok('/auth/logout',token=a,method='POST');assert req('/me',token=a)[0]==401
    assert ok('/auth/login',ca)['token']!=a
    print('Smoke: registry, registration, duplicate grant, ownership, replay, mismatch, concurrent spend, conservation, logout passed')
if __name__=='__main__':main()
