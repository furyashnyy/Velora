#!/usr/bin/env python3
"""Disposable integration: new metadata, receipt and request privacy, existing transfer replay."""
import os,uuid,concurrent.futures
from smoke import req,ok,make
from regulation_smoke import sql

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_WORKSPACE_TEST')=='1'
    a,aa,_=make();b,bb,_=make();c,cc,_=make();aid=aa['id'];bid=bb['id']
    def snap(t=a):return ok('/workspace',token=t)
    def cmd(op,data,t=a):return ok('/workspace/'+op,data,t)
    def status(op,data,t=a):return req('/workspace/'+op,data,t)[0]
    key=lambda:str(uuid.uuid4())
    before_a=ok('/me',token=a);before_b=ok('/me',token=b)
    assert req('/workspace')[0]==401 and not snap()['templates']
    template={'label':'Кофе','recipient':bid,'amount_minor':'450'}
    tid=cmd('template_set',template)['id'];assert snap()['templates'][0]['amount_minor']=='450'
    assert status('template_set',template)==409
    assert status('template_set',{**template,'reference':tid},b)==404
    assert status('template_set',{**template,'recipient':aid})==400
    assert status('template_set',{**template,'amount_minor':'0'})==400
    assert status('template_set',{**template,'amount_minor':'1000000000001'})==400
    assert status('template_delete',{'reference':tid},b)==404
    cmd('template_set',{**template,'reference':tid,'label':'Обед','amount_minor':'1200'});assert snap()['templates'][0]['label']=='Обед'
    assert not snap(b)['templates']
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        statuses=list(pool.map(lambda _:status('template_set',{**template,'label':'Concurrent'}),range(2)))
    assert sorted(statuses)==[200,409],statuses
    cmd('template_delete',{'reference':next(x['id'] for x in snap()['templates'] if x['label']=='Concurrent')})
    cmd('watch_add',{'market':'NVA-VLR'});cmd('watch_add',{'market':'NVA-VLR'});assert snap()['watchlist']==['NVA-VLR'] and not snap(b)['watchlist']
    assert status('watch_add',{'market':'USD-EUR'})==404
    cmd('watch_remove',{'market':'NVA-VLR'},b);assert snap()['watchlist']==['NVA-VLR']
    cmd('watch_remove',{'market':'NVA-VLR'});cmd('template_delete',{'reference':tid});assert not snap()['templates'] and not snap()['watchlist']
    assert ok('/me',token=a)==before_a and ok('/me',token=b)==before_b
    body={'from_id':aid,'to_id':bid,'amount_minor':'1200'};k=key();transfer=ok('/transfers',body,a,k);assert ok('/transfers',body,a,k)['id']==transfer['id']
    posting=ok('/reports/history?event=transfer',token=a)['items'][0];path='/receipts/'+posting['id']+'/'+aid
    receipt=ok(path,token=a);assert receipt['simulation'] and receipt['amount_minor']=='-1200' and receipt['document_type']=='posting_receipt'
    assert req(path,token=b)[0]==404 and req(path)[0]==401
    assert ok('/receipts/'+posting['id']+'/'+bid,token=b)['amount_minor']=='1200'
    request=ok('/extensions/request',{'reference':bid,'amount_minor':'150','text':'Обед'},a,key());print('Request result:', sorted(request))
    rid=next(x['id'] for x in ok('/extensions',token=a)['requests'] if x['outgoing'] and x['status']=='pending')
    path='/requests/'+rid;assert ok(path,token=a)['outgoing'];assert not ok(path,token=b)['outgoing'];assert req(path,token=c)[0]==404 and req(path)[0]==401
    assert ok(path,token=b)['amount_minor']=='150'
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==int(aa['balance_minor'])-1200
    assert int(ok('/me',token=b)['accounts'][0]['balance_minor'])==int(bb['balance_minor'])+1200
    ok('/extensions/decline',{'reference':rid},b,key());assert ok(path,token=a)['status']=='declined'
    ok('/extensions/request',{'reference':bid,'amount_minor':'150','text':'Expiry fixture'},a,key())
    rid2=next(x['id'] for x in ok('/extensions',token=a)['requests'] if x['status']=='pending')
    # Only the disposable DB; force expiry without waiting seven days.
    assert str(uuid.UUID(rid2))==rid2
    sql("UPDATE money_requests SET expires_at=now()-interval '1 minute' WHERE id='"+rid2+"';")
    assert ok('/requests/'+rid2,token=b)['status']=='expired'
    assert req('/extensions/pay',{'reference':rid2,'amount_minor':'150'},b,key())[0]==409
    sql("""DO $$ DECLARE t text; BEGIN FOREACH t IN ARRAY ARRAY['payment_templates','market_watchlist'] LOOP IF has_table_privilege('velora_runtime',t,'SELECT,INSERT,UPDATE,DELETE') THEN RAISE EXCEPTION 'metadata raw privilege %',t; END IF; END LOOP; END $$;""")
    ok('/auth/logout',token=a,method='POST');assert req('/workspace',token=a)[0]==401
    print('PASS: template CRUD, limits, watchlist dedupe, private receipt/request, grant isolation, transfer replay and conservation')
if __name__=='__main__':main()
