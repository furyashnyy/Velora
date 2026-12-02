#!/usr/bin/env python3
"""Multi-currency card routing uses funded disposable Velora wallets, never real money."""
from smoke import req, ok, make, receive_card
from uuid import uuid4

def key():
    return str(uuid4())

def balances(token):
    return {a['currency']: int(a['balance_minor']) for a in ok('/me',token=token)['accounts']}

def main():
    a, _, _ = make()
    b, _, _ = make()
    foreign = ok('/fx/wallets', {'currency':'SIM:NVA'}, a)['id']
    fixed = receive_card(b)
    ok('/fx/orders', {'market':'NVA-VLR','side':'buy','tif':'IOC','price_minor':'205','lots':'10'}, a, key())
    def quote(card):
        return req('/transfers/quote', {'from_id':foreign,'card_number':card,'amount_minor':'100'}, a)
    assert quote(fixed['number'])[0] == 400
    ok('/fx/wallets', {'currency':'SIM:NVA'}, b)
    # A wallet alone must not make an ordinary VLR card multi-currency.
    assert quote(fixed['number'])[0] == 400
    args={'design':'lilac','network':'velora','currency':'SIM:VLR','bank':'velora','multicurrency':True}
    k=key()
    c=ok('/cards',args,b,k)['id']
    assert ok('/cards',args,b,k)['replayed']
    assert req('/cards',{**args,'multicurrency':False},b,k)[0] == 409
    assert req('/cards',{**args,'network':'nova','currency':'SIM:NVA'},b,key())[0] == 400
    card=ok('/cards/'+c,token=b)['card']
    assert card['multicurrency'] is True
    assert next(card for card in ok('/cards',token=b)['items'] if card['id']==c)['multicurrency'] is True
    status, q = quote(card['number'])
    assert status==200 and q['currency']=='SIM:NVA' and len(q['options'])==1 and q['fee_minor']=='0', q
    a_before=balances(a)
    b_before=balances(b)
    result=ok('/transfers',{'quote_id':q['options'][0]['quote_id']},a,key())
    assert result['status']=='settled'
    a_after,b_after=balances(a),balances(b)
    assert a_after['SIM:VLR']==a_before['SIM:VLR'] and b_after['SIM:VLR']==b_before['SIM:VLR']
    assert a_after['SIM:NVA']==a_before['SIM:NVA']-100 and b_after['SIM:NVA']==b_before['SIM:NVA']+100
    print('PASS: fixed versus opted-in multicurrency card, account currency, no FX during card transfer.')

if __name__=='__main__':
    main()
