#!/usr/bin/env python3
"""Live integration for v0.16 reports, scoped access and migration grants. Disposable only."""
import csv, io, os, urllib.request, uuid, time
from smoke import req, ok, make, BASE
from regulation_smoke import sql

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_REPORTS_TEST')=='1'
    a,aa,ca=make(); b,bb,_=make()
    endpoint='/reports/history'; params='?days=30&limit=1'
    assert req(endpoint)[0]==401
    assert req(endpoint+'?account='+bb['id'],token=a)[0]==404
    assert req(endpoint+'?days=367',token=a)[0]==400
    assert req(endpoint+'?currency=USD',token=a)[0]==400
    assert req(endpoint+'?direction=sideways',token=a)[0]==400
    assert req(endpoint+'?limit=101',token=a)[0]==400
    initial=ok('/reports/summary?days=30',token=a)['totals'][0]
    assert initial['net_minor']==aa['balance_minor']
    for n in ('101','202','303'):
        ok('/transfers',{'from_id':aa['id'],'to_id':bb['id'],'amount_minor':n},a,str(uuid.uuid4()))
    result=ok(endpoint+params,token=a); seen=set(); cursor=result['next_cursor']
    while True:
        for x in result['items']:
            assert x['account_id']==aa['id'] and x['id'] not in seen;seen.add(x['id'])
        if not cursor:break
        assert req(endpoint+params+'&cursor='+cursor,token=b)[0]==400
        result=ok(endpoint+params+'&cursor='+cursor,token=a);cursor=result['next_cursor']
    assert len(seen)==4
    summary=ok('/reports/summary?days=30&currency=SIM%3AVLR',token=a)
    total=summary['totals'][0];assert total['debit_minor']=='606' and int(total['net_minor'])==int(aa['balance_minor'])-606
    assert sum(int(x['net_minor']) for x in summary['daily'])==int(total['net_minor'])
    assert sum(int(x['net_minor']) for x in summary['categories'])==int(total['net_minor'])
    out=ok(endpoint+'?direction=out&event=transfer',token=a)['items'];assert len(out)==3 and all(int(x['amount_minor'])<0 for x in out)
    assert not ok(endpoint+'?currency=SIM%3AELN',token=a)['items']
    r=urllib.request.Request(BASE+'/api/v1/reports/export?event=transfer&direction=out',headers={'Authorization':'Bearer '+a})
    with urllib.request.urlopen(r,timeout=10) as response:
        assert response.headers['Content-Type'].startswith('text/csv');lines=list(csv.DictReader(io.StringIO(response.read().decode())))
    assert len(lines)==3 and all(x['simulation']=='NOT REAL MONEY' and x['account_id']==aa['id'] for x in lines)
    # Explicit catalog-based privilege assertions (no mutation).
    sql("""DO $$ BEGIN
      IF has_table_privilege('velora_runtime','accounts','INSERT') OR has_table_privilege('velora_runtime','users','INSERT') OR has_table_privilege('velora_runtime','sessions','INSERT,DELETE') OR has_table_privilege('velora_runtime','outbox','INSERT') OR has_table_privilege('velora_runtime','transfers','INSERT') OR has_table_privilege('velora_runtime','grants','INSERT') OR has_function_privilege('velora_runtime','post_pair(uuid,text,text,text,uuid,uuid,uuid,uuid,bigint)','EXECUTE') THEN RAISE EXCEPTION 'runtime bypass privileges'; END IF;
      IF NOT has_function_privilege('velora_runtime','core_transfer(bytea,uuid,uuid,uuid,bigint)','EXECUTE') OR NOT has_table_privilege('velora_runtime','_sqlx_migrations','SELECT') THEN RAISE EXCEPTION 'required runtime privileges missing'; END IF;
    END $$;""")
    # Session cap: age only the test bucket between calls to avoid legitimate login throttling.
    for _ in range(10):
        sql(f"UPDATE auth_attempts SET window_start=now()-interval '2 minutes' WHERE bucket='login:{ca['username']}';")
        current=ok('/auth/login',ca)['token']
    assert len(ok('/security/sessions',token=current)['items'])==10
    assert req('/me',token=a)[0]==401
    print('PASS: pagination, filters, cross-user denial, exact totals, CSV, DB grants, session cap')
if __name__=='__main__':main()
