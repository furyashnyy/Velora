#!/usr/bin/env python3
"""Read-only ledger comparison against a frozen, offline source snapshot. No import or repair."""
import argparse,json,re,sqlite3,sys
from pathlib import Path
SECTIONS={
 'users':(('id','username'),1,'SELECT id,username FROM users ORDER BY id'),
 'accounts':(('id','book','currency','owner_id','kind','balance'),1,'SELECT id,book,currency,owner_id,kind,CAST(balance AS TEXT) FROM account_balances ORDER BY id'),
 'journals':(('id','book','currency','event_type','correlation','actor'),1,'SELECT id,book,currency,event_type,correlation,actor FROM journal ORDER BY id'),
 'postings':(('journal_id','account_id','book','currency','amount'),2,'SELECT journal_id,account_id,book,currency,CAST(amount AS TEXT) FROM postings ORDER BY journal_id,account_id'),
}
def normalize(section,rows):
    fields,n,_=SECTIONS[section];result={}
    for r in rows:
        if not isinstance(r,dict) or set(r)!=set(fields):raise ValueError('invalid snapshot row: '+section)
        values=tuple(r[k] for k in fields)
        if any(not isinstance(x,str) and x is not None for x in values) or any(not isinstance(x,str) or not x for x in values[:n]):raise ValueError('invalid snapshot field: '+section)
        if section in ('accounts','postings') and (not isinstance(values[-1],str) or not re.fullmatch(r'-?(0|[1-9][0-9]*)',values[-1])):raise ValueError('invalid integer amount')
        key=values[:n]
        if key in result:raise ValueError('duplicate identity: '+section)
        result[key]=values[n:]
    return result

def snapshot(db):
    return {'format':1,**{name:[dict(zip(fields,row)) for row in db.execute(query)] for name,(fields,_,query) in SECTIONS.items()}}

def compare(expected,actual):
    if not isinstance(expected,dict) or set(expected)!=set(SECTIONS)|{'format'} or expected['format']!=1:raise ValueError('invalid source snapshot format')
    if not all(isinstance(expected[k],list) for k in SECTIONS):raise ValueError('invalid source snapshot sections')
    result={}
    for section in SECTIONS:
        a=normalize(section,expected[section]);b=normalize(section,actual[section]);ak,bk=set(a),set(b)
        result[section]={'source':len(a),'target':len(b),'missing':len(ak-bk),'extra':len(bk-ak),'changed':sum(a[k]!=b[k] for k in ak&bk)}
    return result

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('source',type=Path);p.add_argument('target',type=Path);a=p.parse_args()
    try:
        expected=json.loads(a.source.read_text());db=sqlite3.connect(a.target.resolve(strict=True).as_uri()+'?mode=ro',uri=True);db.execute('BEGIN')
        try:report=compare(expected,snapshot(db))
        finally:db.close()
        print(json.dumps(report,indent=2));return int(any(v[k] for v in report.values() for k in ('missing','extra','changed')))
    except (OSError,ValueError,TypeError,sqlite3.Error) as e:print('FAIL: reconciliation could not be completed ('+type(e).__name__+')',file=sys.stderr);return 1
if __name__=='__main__':sys.exit(main())
