#!/usr/bin/env python3
"""Chromium exercises history and recent operation receipts in bank and Mini App.
The HTTP fixture contains synthetic postings only; server ownership lives in separate tests.
"""
import json
import os
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

WEB = Path(__file__).resolve().parents[1] / 'apps/web'
ORIGIN = 'http://localhost:8765'
ACCOUNT = '11111111-1111-4000-8000-000000000000'
DATE = '2026-12-01T12:30:00Z'
EVENTS = [
    ('transfer', 'card_transfer', '-12345', {'counterparty_username':'demo_recipient','card_last_four':'0192'}),
    ('rtgs', 'card_transfer', '2450', {'counterparty_username':'demo_sender','card_last_four':'1174'}),
    ('payment_hold', 'velora_pay', '-1200', {'merchant_name':'Книжный магазин','comment':'Учебник <b>Rust</b>','card_last_four':'9910'}),
    ('payment_refund', 'fast_pay', '1000', {'merchant_name':'Книжный магазин','card_last_four':'9910'}),
    ('currency_burn', 'currency_burn', '-500', {'counterparty_username':'must_not_render'}),
    ('transfer', None, '100', {'counterparty_username':'must_not_render','card_last_four':'1111'}),
    ('payment_fee', None, '-90', {}),
    ('card_issuance', None, '-300', {}),
    ('payment_partial_return', 'velora_pay', '400', {'merchant_name':'Книжный магазин'}),
]
ROWS = [
    dict(id=f'11111111-1111-4000-8000-{i+1:012d}',account_id=ACCOUNT,
         type=event,receipt_kind=kind,amount_minor=amount,currency='SIM:VLR',created_at=DATE,bank='velora')
    for i,(event,kind,amount,_) in enumerate(EVENTS)
]
RECEIPTS = {
    row['id']: dict(journal_id=row['id'],account_id=ACCOUNT,event_type=event,
                    amount_minor=amount,currency='SIM:VLR',created_at=DATE,bank='velora',details=dict(kind=kind or 'other',**fields))
    for row,(event,kind,amount,fields) in zip(ROWS,EVENTS)
}


class BrowserFixture:
    def __init__(self,mini):
        self.mini=mini
        self.requested=[]
        self.defer_id=None
        self.deferred=None
        self.omit_card=False
        self.fail_id=None
        self.paginate=False
        self.pages=[]

    def handle(self,route):
        parsed=urlsplit(route.request.url)
        path=parsed.path
        if path in ('/bank','/mini/bank'):
            body=(WEB/'bank.html').read_text()
            if self.mini:
                body=body.replace('<body class="bank">','<body class="bank mini-bank">').replace(
                    '<section id="auth" class="auth rev-auth">','<section id="auth" class="auth rev-auth" hidden inert>'
                ).replace('<main><div id="dashboard"',
                    '<section id="mini-bank-gate" hidden><p id="mini-bank-message"></p><form id="mini-bank-proof" hidden>'
                    '<input id="mini-bank-code"></form></section><main><div id="dashboard"')
            route.fulfill(status=200,body=body,content_type='text/html')
            return
        if path.startswith('/assets/'):
            asset=WEB/path.rsplit('/',1)[1]
            mime={'.js':'application/javascript','.css':'text/css','.svg':'image/svg+xml'}.get(asset.suffix)
            if asset.is_file():
                route.fulfill(status=200,body=asset.read_bytes(),content_type=mime)
            else: route.fulfill(status=404,body='')
            return
        if not path.startswith('/api/v1/'):
            route.fulfill(status=404,body='')
            return
        path=path.removeprefix('/api/v1')
        me={'username':'test_receipt_actor','accounts':[],'telegram_only':self.mini,'email_verified':True}
        body={'items':[],'events':[],'unread':0}
        if path=='/me': body=me
        elif path=='/mini/bank-session': body={'token':'b'*64,'me':me}
        elif path=='/history':
            if not self.paginate:body={'items':ROWS}
            elif parsed.query=='before=next-history':
                self.pages.append(parsed.query)
                body={'items':ROWS[-3:],'next_cursor':None}  # Duplicate anchor defensive check.
            else:body={'items':ROWS[:-2],'next_cursor':'next-history'}
        elif path=='/catalog': body={'currencies':[],'institutions':[]}
        elif path.startswith('/receipts/'):
            _,journal,account=path.removeprefix('/').split('/')
            assert account==ACCOUNT
            self.requested.append(journal)
            if journal==self.fail_id:
                route.fulfill(status=503,body='{"error":"busy"}',content_type='application/json')
                return
            body=RECEIPTS[journal]
            if self.omit_card: body=dict(body,details={k:v for k,v in body['details'].items() if k!='card_last_four'})
            if journal==self.defer_id:
                self.deferred=(route,body)
                return
        route.fulfill(status=200,body=json.dumps(body),content_type='application/json')


def check(browser,mini,width):
    mobile=width<701
    context=browser.new_context(viewport={'width':width,'height':850},has_touch=mobile,is_mobile=mobile,reduced_motion='reduce')
    page=context.new_page()
    page.set_default_timeout(5000)
    page.add_init_script("""localStorage.setItem('velora-lang','ru');
      window.Telegram={WebApp:{initData:'user=%7B%22id%22%3A6789%7D',ready(){},expand(){},
        BackButton:{onClick(callback){window.telegramBack=callback;},show(){window.telegramBackVisible=true;},hide(){window.telegramBackVisible=false;}}}};
      window.VeloraMiniStore={
        async read(key){return key.startsWith('velora.mini.session.')?JSON.stringify({token:'vmini_'+'a'.repeat(64),deadline:Date.now()+3600000}):''},
        async put(){},async clear(){}
      };""")
    faults=[]
    page.on('pageerror',lambda error:faults.append(str(error)))
    fixture=BrowserFixture(mini)
    page.route('**/*',fixture.handle)
    page.goto(ORIGIN+('/mini/bank' if mini else '/bank'))
    expect(page.locator('#dashboard')).to_be_visible()
    recent=page.locator('#recent button.bank-receipt-row')
    expect(recent.first).to_be_visible()
    assert len(fixture.requested)==0
    recent.first.focus()
    recent.first.press('Enter')
    dialog=page.locator('#bank-history-receipt')
    fields=dialog.locator('dl')
    expect(dialog).to_be_visible()
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк','Получатель','Карта получателя'])
    expect(fields.locator('dd').last).to_have_text('•••• 0192')
    expect(dialog.locator('#bank-receipt-close')).to_be_focused()
    if shots:=os.getenv('VELORA_BANK_RECEIPT_SHOTS'):
        path=Path(shots);path.mkdir(exist_ok=True,parents=True)
        page.screenshot(path=path/f"receipt-transfer-{'mini' if mini else 'bank'}-{width}.png",animations='disabled')
    page.keyboard.press('Escape')
    expect(dialog).to_be_hidden()
    expect(recent.first).to_be_focused()
    expect(fields).to_be_empty()

    page.locator('.nav[data-view=history]:visible').first.click()
    clickable=page.locator('#history button.bank-receipt-row')
    expect(clickable).to_have_count(len(ROWS))
    assert page.locator('#history div.row').count()==0
    # Fast Pay and actual payment rows must remain distinguishable even when both have metadata.
    clickable.nth(1).click()
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк','Отправитель','Карта зачисления'])
    expect(dialog).to_contain_text('demo_sender')
    dialog.locator('#bank-receipt-close').click()
    clickable.nth(2).click()
    expect(dialog.locator('h2')).to_have_text('Velora Pay')
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк','Магазин','Описание','Операция','Карта оплаты'])
    expect(fields).to_contain_text('Учебник <b>Rust</b>')
    assert fields.locator('b').count()==0
    assert dialog.evaluate("el=>{const r=el.getBoundingClientRect();return r.left>=0&&r.right<=innerWidth&&Math.abs(innerHeight-r.bottom)<1}")
    assert dialog.evaluate("el=>getComputedStyle(el).animationName")=='none'
    if shots:=os.getenv('VELORA_BANK_RECEIPT_SHOTS'):
        path=Path(shots);path.mkdir(exist_ok=True,parents=True)
        page.screenshot(path=path/f"receipt-{'mini' if mini else 'bank'}-{width}.png")
    dialog.locator('#bank-receipt-close').click()
    clickable.nth(3).click()
    expect(dialog.locator('h2')).to_have_text('Fast Pay')
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк','Магазин','Операция'])
    expect(fields).to_contain_text('Возврат покупки')
    dialog.locator('#bank-receipt-close').click()
    expect(clickable.nth(4).locator('.row-symbol')).to_have_attribute('data-direction','burn')
    clickable.nth(4).click()
    expect(dialog.locator('h2')).to_have_text('Сжигание виртуальной валюты')
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк'])
    dialog.locator('#bank-receipt-close').click()

    clickable.nth(5).click()
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк'])
    expect(dialog.locator('h2')).to_have_text('Входящий перевод')
    assert 'must_not_render' not in dialog.inner_text() and '••••' not in dialog.inner_text()
    if mini:
        assert page.evaluate('telegramBackVisible')
        page.evaluate('telegramBack()')
    else:
        page.evaluate('history.back()')
    expect(dialog).to_be_hidden()
    expect(clickable.nth(5)).to_be_focused()
    expect(page.locator('[data-panel="history"]')).to_be_visible()
    fixture.fail_id=ROWS[6]['id']
    clickable.nth(6).click()
    expect(dialog.locator('h2')).to_have_text('Комиссия за оплату')
    expect(dialog).to_contain_text('Не удалось загрузить дополнительные детали')
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк'])
    fixture.fail_id=None
    dialog.locator('#bank-receipt-retry').click()
    expect(dialog.locator('#bank-receipt-retry')).to_be_hidden()
    expect(dialog.locator('#bank-receipt-status')).to_be_empty()
    page.mouse.click(width//2,20)
    expect(dialog).to_be_hidden()
    clickable.nth(7).click()
    expect(dialog.locator('h2')).to_have_text('Выпуск карты')
    # A live refresh replaces the underlying button. Dismissal restores focus by entry identity.
    page.evaluate("renderHistory('history',historyItems)")
    page.evaluate("()=>{const close=document.getElementById('bank-receipt-close');close.click();close.click();}")
    expect(dialog).to_be_hidden()
    expect(clickable.nth(7)).to_be_focused()
    expect(page.locator('[data-panel="history"]')).to_be_visible()
    assert page.evaluate('history.state?.view')=='history'
    clickable.nth(8).click()
    expect(dialog.locator('h2')).to_have_text('Velora Pay')
    expect(fields).to_contain_text('Возврат покупки')
    dialog.locator('#bank-receipt-close').click()

    # A late response after closing cannot put data in a different receipt.
    fixture.defer_id=ROWS[0]['id']
    fixture.omit_card=True
    clickable.first.click()
    expect(dialog.locator('[role=status]')).to_have_text('Загружаем реквизиты…')
    dialog.locator('#bank-receipt-close').click()
    clickable.nth(1).click()
    expect(fields).to_contain_text('demo_sender')
    delayed,body=fixture.deferred
    delayed.fulfill(status=200,body=json.dumps(body),content_type='application/json')
    expect(fields.locator('dt')).to_have_text(['Дата и время','Банк','Отправитель'])
    assert len(fixture.requested)==12
    dialog.locator('#bank-receipt-close').click()
    expect(dialog).to_be_hidden()
    fixture.paginate=True
    page.evaluate("refresh({quiet:true})")
    expect(clickable).to_have_count(len(ROWS)-2)
    search=page.locator('#history-search')
    search.fill('выпуск карты')
    expect(clickable).to_have_count(0)
    page.locator('#history-more').click()
    expect(clickable).to_have_count(1)
    expect(page.locator('#history-more')).to_be_hidden()
    expect(search).to_have_value('выпуск карты')
    clickable.first.click()
    expect(dialog.locator('h2')).to_have_text('Выпуск карты')
    dialog.locator('#bank-receipt-close').click()
    expect(dialog).to_be_hidden()
    search.clear()
    expect(clickable).to_have_count(len(ROWS))
    page.evaluate("refresh({quiet:true})")  # Latest-page refresh must not discard loaded older rows.
    expect(clickable).to_have_count(len(ROWS))
    assert fixture.pages==['before=next-history']
    assert not faults,faults
    context.close()


def check_lite(browser):
    context=browser.new_context(viewport={'width':390,'height':844},has_touch=True,is_mobile=True)
    page=context.new_page()
    page.add_init_script("""localStorage.setItem('velora-lang','ru');
      window.Telegram={WebApp:{initData:'user=%7B%22id%22%3A6789%7D',ready(){},expand(){},
        BackButton:{onClick(callback){window.telegramBack=callback;},show(){window.telegramBackVisible=true;},hide(){window.telegramBackVisible=false;}}}};
    """)
    fixture=BrowserFixture(False)
    calls=[]
    def route_lite(route):
        parsed=urlsplit(route.request.url)
        path=parsed.path
        if path=='/mini':
            return route.fulfill(status=200,body=(WEB/'mini.html').read_text(),content_type='text/html')
        if path.endswith('/telegram-web-app.js'):
            return route.fulfill(status=200,body='',content_type='application/javascript')
        if not path.startswith('/api/v1/'):
            return fixture.handle(route)
        calls.append(path)
        view=path.removeprefix('/api/v1/mini/')
        if view=='exchange':
            body={'token':'vmini_'+'a'*64,'scope':'mini:read','expires_in':900}
        elif view=='email':
            body={'email_verified':True}
        elif view=='view/home':
            body={'simulation':True,'username':'fixture','accounts':[],'as_of':DATE}
        elif view=='view/history':
            older=parsed.query=='before=next-lite'
            items=ROWS[-3:] if older else ROWS[:-2]
            body={'simulation':True,'as_of':DATE,'next_cursor':None if older else 'next-lite','items':[
                dict(journal_id=x['id'],account_id=x['account_id'],kind=x['type'],bank='velora',currency=x['currency'],
                     created_at=x['created_at'],amount_minor=x['amount_minor']) for x in items
            ]}
        else:
            body={}
        route.fulfill(status=200,body=json.dumps(body),content_type='application/json')
    errors=[]
    page.on('pageerror',lambda error:errors.append(str(error)))
    page.route('**/*',route_lite)
    page.goto(ORIGIN+'/mini?view=read')
    page.locator('#navigation [data-view="history"]').click()
    rows=page.locator('#content button.history-open')
    expect(rows).to_have_count(len(ROWS)-2)
    fee=rows.nth(6)
    fee.click()
    dialog=page.locator('#mini-history-sheet')
    expect(dialog.locator('h2')).to_have_text('Комиссия за оплату')
    expect(dialog.locator('#mini-history-bank')).to_have_text('velora')
    expect(dialog.locator('#mini-history-close')).to_be_focused()
    assert dialog.evaluate("el=>getComputedStyle(el).animationName")=='velora-sheet-enter'
    if shots:=os.getenv('VELORA_BANK_RECEIPT_SHOTS'):
        path=Path(shots);path.mkdir(exist_ok=True,parents=True)
        page.screenshot(path=path/'receipt-mini-lite-mobile.png',animations='disabled')
    assert page.evaluate('telegramBackVisible')
    page.evaluate('telegramBack()')
    expect(dialog).to_be_hidden()
    expect(fee).to_be_focused()
    assert not page.evaluate('telegramBackVisible')
    expect(rows).to_have_count(len(ROWS)-2)
    page.locator('#mini-history-more').click()
    expect(rows).to_have_count(len(ROWS))
    expect(page.locator('#mini-history-more')).to_be_hidden()
    rows.nth(7).click()
    expect(dialog.locator('h2')).to_have_text('Выпуск карты')
    assert not any('/receipts/' in x for x in calls)
    assert not errors,errors
    context.close()


if __name__=='__main__':
    with sync_playwright() as pw:
        browser=pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'),args=['--no-sandbox'])
        for mini in (False,True):
            for width in (320,1366):
                check(browser,mini,width)
        check_lite(browser)
        browser.close()
    print('PASS: all recent/history rows including legacy, fees/card issuance/returns, bottom geometry, Escape/Back/Telegram/dismissal, retry, and stale response')
