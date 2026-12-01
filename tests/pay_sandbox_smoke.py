#!/usr/bin/env python3
"""HTTP tests for isolated checkout; run against a disposable Velora instance."""
from smoke import req,ok,make
from uuid import uuid4

def main():
    owner,_,_=make()
    before=ok('/me',token=owner)
    key=str(uuid4()); body={'amount_minor':'2500','description':'Sandbox test'}
    route='/pay/test/sessions'
    first=ok(route,body,None,key)
    again=ok(route,body,None,key)
    assert first==again and first['test_mode'] and first['status']=='pending'
    pid=first['id']; assert first['checkout_path']=='/pay/test/'+pid
    assert req(route,{**body,'amount_minor':'2600'},None,key)[0]==409
    assert req(route+'/'+pid+'/confirm',{'test_card':'not-a-test-card'})[0]==400
    assert ok(route+'/'+pid)['status']=='pending'
    paid=ok(route+'/'+pid+'/confirm',{'test_card':'VELORA-TEST-0001'})
    assert paid['status']=='captured'
    assert ok(route+'/'+pid+'/confirm',{'test_card':'VELORA-TEST-0002'})['status']=='captured'
    assert ok(route+'/'+pid)['status']=='captured'
    other=ok(route,body,None,str(uuid4()))['id']
    assert ok(route+'/'+other+'/confirm',{'test_card':'VELORA-TEST-0002'})['status']=='declined'
    assert req('/network/payments/'+pid,token=owner)[0]==404
    assert ok('/me',token=owner)['accounts']==before['accounts']
    print('PASS: test checkout idempotency, success, decline, isolation')
if __name__=='__main__':main()
