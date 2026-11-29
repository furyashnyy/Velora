#!/usr/bin/env python3
"""Live integration test; requires explicit permission for disposable DB role provisioning."""
import os, uuid, concurrent.futures
from smoke import req, ok, make
from regulation_smoke import sql

def key(): return str(uuid.uuid4())
def act(token, op, body, idem=None): return ok('/support/actions/'+op,body,token,idem or key())

def main():
    assert os.environ.get('ALLOW_DISPOSABLE_SUPPORT_TEST')=='1'
    customer,_,_=make(); outsider,_,_=make(); a1,_,c1=make(); a2,_,c2=make()
    sql("INSERT INTO support_agents(user_id) SELECT id FROM users WHERE username IN ('%s','%s');"%(c1['username'],c2['username']))
    assert req('/support')[0]==401
    data={'subject':'Test simulation ticket','body':'Virtual account question'}; idem=key()
    ticket=act(customer,'create',data,idem)['id']; assert act(customer,'create',data,idem)['replayed']
    assert req('/support/actions/create',{**data,'body':'Different'},customer,idem)[0]==409
    url='/support/tickets/'+ticket
    assert req(url,token=outsider)[0]==404 and req(url,token=a1)[0]==404
    assert not ok('/support',token=outsider)['queue']; assert not ok('/support',token=outsider)['items']
    assert any(q['id']==ticket and 'subject' not in q for q in ok('/support',token=a1)['queue'])
    assert req('/support/actions/claim',{'reference':ticket},outsider,key())[0]==404
    assert req('/support/actions/reply',{'reference':ticket,'body':'Intrusion'},outsider,key())[0]==404
    with concurrent.futures.ThreadPoolExecutor(2) as pool:
        claims=list(pool.map(lambda t:req('/support/actions/claim',{'reference':ticket},t,key())[0],[a1,a2]))
    assert sorted(claims)==[200,404]; agent,other=(a1,a2) if claims[0]==200 else (a2,a1)
    assert req(url,token=other)[0]==404
    act(agent,'reply',{'reference':ticket,'body':'Support answer'}); act(customer,'reply',{'reference':ticket,'body':'Thank you'})
    messages=ok(url,token=customer)['messages']; assert [m['sender_kind'] for m in messages]==['customer','agent','customer']
    act(agent,'release',{'reference':ticket}); assert req(url,token=agent)[0]==404
    act(other,'claim',{'reference':ticket}); act(customer,'close',{'reference':ticket}); assert ok(url,token=other)['status']=='closed'
    assert req('/support/actions/reply',{'reference':ticket,'body':'After close'},customer,key())[0]==409
    print('PASS: authentication, scoped ticket reads, role and claim race, idempotency, reply, release, closure')
if __name__=='__main__':main()
