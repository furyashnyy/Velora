#!/usr/bin/env python3
"""Disposable integration: personal budgets, contacts, notes, category summaries, no ledger mutation."""
import os,uuid
from smoke import req,ok,make
from regulation_smoke import sql

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_PLANNING_TEST')=='1'
    a,aa,_=make();b,bb,_=make();aid=aa['id'];bid=bb['id']
    def command(op,body,t=a):return ok('/planning/'+op,body,t)
    def snapshot(t=a):return ok('/planning',token=t)
    assert req('/planning')[0]==401
    assert not snapshot()['budgets'] and not snapshot()['contacts']
    initial=ok('/me',token=a)
    data={'label':'План переводов','currency':'SIM:VLR','event_type':'transfer','limit_minor':'200'}
    id=command('budget_set',data)['id']
    assert req('/planning/budget_set',data,a)[0]==409
    assert req('/planning/budget_set',{**data,'limit_minor':'-1'},a)[0]==400
    assert req('/planning/budget_set',{**data,'currency':'USD'},a)[0]==400
    assert req('/planning/budget_set',{**data,'event_type':'fx_hold'},a)[0]==400
    assert req('/planning/budget_set',{**data,'reference':id},b)[0]==404
    command('budget_set',{**data,'reference':id,'limit_minor':'250'})
    assert snapshot()['budgets'][0]['limit_minor']=='250'
    command('budget_delete',{'reference':id},b);assert len(snapshot()['budgets'])==1
    command('contact_set',{'reference':bid,'label':'Личный контакт'})
    command('contact_set',{'reference':bid,'label':'Друг'})
    assert len(snapshot()['contacts'])==1 and snapshot()['contacts'][0]['label']=='Друг'
    assert not snapshot(b)['contacts']
    preview=ok('/planning/recipient/'+bid,token=a);assert preview['label']=='Друг' and preview['account_id']==bid and set(preview)=={'label','account_id','bank','currency','simulation'}
    assert req('/planning/recipient/'+aid,token=a)[0]==400
    assert req('/planning/recipient/'+str(uuid.uuid4()),token=a)[0]==400
    assert req('/planning/contact_set',{'reference':aid,'label':'Сам'},a)[0]==400
    assert ok('/me',token=a)==initial
    ok('/transfers',{'from_id':aid,'to_id':bid,'amount_minor':'300'},a,str(uuid.uuid4()))
    budget=snapshot()['budgets'][0];assert budget['used_minor']=='300' and budget['limit_minor']=='250'
    posting=ok('/reports/history?event=transfer',token=a)['items'][0];jid=posting['id'];ref={'journal_id':jid,'account_id':aid}
    body={'reference':aid,'journal_id':jid,'label':'Подарки','note':'Тестовая заметка'}
    command('note_set',body);assert req('/planning/note_set',body,b)[0]==404
    assert not ok('/planning/notes',{'refs':[ref]},b)['items']
    assert ok('/planning/notes',{'refs':[ref]},a)['items'][0]['note']=='Тестовая заметка'
    assert req('/planning/notes',{'refs':[ref]*101},a)[0]==400
    categories=ok('/planning/categories',token=a)['items'];assert len(categories)==1 and categories[0]['debit_minor']=='300' and categories[0]['category']=='Подарки'
    assert not ok('/planning/categories',token=b)['items']
    export=ok('/planning/export',token=a);assert export['simulation'] and len(export['notes'])==1 and len(export['planning']['contacts'])==1
    foreign=ok('/planning/export',token=b);assert not foreign['notes'] and not foreign['planning']['contacts'] and not foreign['planning']['budgets']
    command('note_set',{**body,'label':'Другое','note':'Изменено'});assert ok('/planning/categories',token=a)['items'][0]['category']=='Другое'
    command('note_delete',{'reference':aid,'journal_id':jid});assert not ok('/planning/notes',{'refs':[ref]},a)['items']
    command('contact_delete',{'reference':bid});command('budget_delete',{'reference':id});assert not snapshot()['budgets'] and not snapshot()['contacts']
    assert int(ok('/me',token=a)['accounts'][0]['balance_minor'])==int(aa['balance_minor'])-300
    sql("""DO $$ DECLARE t text; BEGIN FOREACH t IN ARRAY ARRAY['personal_budgets','personal_contacts','personal_posting_notes'] LOOP IF has_table_privilege('velora_runtime',t,'SELECT,INSERT,UPDATE,DELETE') THEN RAISE EXCEPTION 'metadata raw privilege %',t; END IF; END LOOP; END $$;""")
    ok('/auth/logout',token=a,method='POST');assert req('/planning',token=a)[0]==401
    print('PASS: budget lifecycle, exact debit sum, contact preview, private notes and categories, cross-user denial, raw grants, unchanged ledger apart from deliberate transfer')
if __name__=='__main__':main()
