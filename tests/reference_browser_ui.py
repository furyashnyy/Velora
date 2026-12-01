#!/usr/bin/env python3
"""Actual web assets in Chromium with an isolated, explicit HTTP API fixture.
Run: python3 tests/reference_browser_ui.py
Requires Playwright and Chromium. Never contacts a bank, SMTP or Telegram.
"""
import json
import mimetypes
import os
from pathlib import Path
from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1]
web = root / 'apps/web'
out = root / 'docs/screenshots/reference-ui'
out.mkdir(parents=True, exist_ok=True)
TOKEN = 'a' * 64
PASSWORD = 'fixture-password-123'
EMAIL = 'demo@example.test'
ACCOUNTS = [
    dict(id='a1111111-1111-4111-8111-111111111111', bank='velora', currency='SIM:VLR', balance_minor='140000', reserved_minor='1200'),
    dict(id='b2222222-2222-4222-8222-222222222222', bank='orion', currency='SIM:VLR', balance_minor='60000'),
    dict(id='c3333333-3333-4333-8333-333333333333', bank='velora', currency='SIM:NVA', balance_minor='32145'),
    dict(id='d4444444-4444-4444-8444-444444444444', bank='velora', currency='SIM:ELN', balance_minor='0'),
]
state = {'signed':False, 'calls':[], 'cards':[], 'email_requests':0}
def handle(route):
    req = route.request
    path = req.url.split('velora.test', 1)[1].split('?', 1)[0].split('#',1)[0]
    if path == '/bank':
        route.fulfill(status=200, content_type='text/html', body=(web/'bank.html').read_text())
        return
    if path.startswith('/assets/'):
        f = web / path.removeprefix('/assets/')
        if not f.is_file():
            route.fulfill(status=404, body='missing fixture asset')
        else:
            route.fulfill(status=200, content_type=mimetypes.guess_type(f.name)[0] or 'application/octet-stream', body=f.read_bytes())
        return
    if not path.startswith('/api/v1/'):
        route.fulfill(status=404, body='unknown fixture route')
        return
    api = path.removeprefix('/api/v1')
    b = json.loads(req.post_data) if req.post_data else {}
    state['calls'].append((api, req.method, b))
    status = 200
    if api == '/auth/email/register':
        assert b == {'email':EMAIL,'password':PASSWORD}
        state['email_requests'] += 1
        data = {'email':EMAIL,'verification_required':True,'email_sent':True,'expires_in':900}
    elif api == '/auth/email/verify':
        assert b == {'email':EMAIL,'code':'123456'}
        data = {'token':TOKEN,'expires_in':604800}
    elif api == '/auth/email/login':
        assert b['email']==EMAIL and b['password']==PASSWORD
        data = {'token':TOKEN,'expires_in':604800}
    elif api == '/auth/browser/session':
        assert req.headers.get('authorization')=='Bearer '+TOKEN
        state['signed']=True
        data={'ok':True,'expires_in':604800}
    elif api == '/auth/browser/logout':
        state['signed']=False
        data={'ok':True}
    elif api == '/me':
        if not state['signed']:
            status=401
            data={'error':'unauthorized'}
        else:
            data={'username':'demo','telegram_only':False,'accounts':ACCOUNTS}
    elif not state['signed']:
        status=401
        data={'error':'unauthorized'}
    elif api == '/history':
        data={'items':[]}
    elif api == '/catalog':
        data={'currencies':[],'institutions':[]}
    elif api == '/companies':
        data={'items':[]}
    elif api == '/companies/quote':
        data={'fee_minor':'50000','capital_minor':'200000','total_minor':'250000','version':1}
    elif api == '/planning':
        data={'month':'2026-12','simulation':True,'budgets':[],'contacts':[]}
    elif api == '/notifications':
        data={'items':[],'unread':0}
    elif api == '/cards':
        if req.method=='POST':
            assert b['design']=='midnight'
            assert b['currency']=='SIM:VLR'
            assert req.headers.get('idempotency-key')
            card={'id':'e5555555-5555-4555-8555-555555555555','identifier':'fixture-card','design':b['design'],'network':b['network'],'currency':b['currency'],'account_id':ACCOUNTS[0]['id'],'status':'active','version':1,'expires_at':'2029-12-01T12:00:00Z'}
            state['cards'].append(card)
            data={'id':card['id']}
        else:
            data={'items':state['cards']}
    else:
        status=404
        data={'error':'not_found'}
    route.fulfill(status=status,content_type='application/json',body=json.dumps(data))

def fit(page, name):
    for w,h in [(320,640),(360,700),(390,844),(768,1024),(1366,900)]:
        page.set_viewport_size({'width':w,'height':h})
        page.wait_for_timeout(100)
        assert page.evaluate('document.documentElement.scrollWidth <= innerWidth+1'), (name,w)
        if w==390:
            page.screenshot(path=str(out/f'{name}-390.png'))
    page.set_viewport_size({'width':390,'height':844})

with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox'])
    p=browser.new_page(viewport={'width':390,'height':844},has_touch=True,is_mobile=True)
    p.set_default_timeout(10000)
    errors=[]
    p.on('pageerror',lambda e: errors.append(str(e)))
    p.route('https://velora.test/**',handle)
    p.goto('https://velora.test/bank',wait_until='load')
    p.locator('#velora-preloader').wait_for(state='hidden')
    p.locator('[data-screen=welcome]').wait_for()
    fit(p,'welcome')
    p.locator('[data-auth-go=register]').first.click()
    p.locator('[data-screen=register]').wait_for()
    p.locator('[data-auth-action=register-email]').wait_for()
    assert p.locator('[data-auth-action=register-email]').is_disabled()
    p.locator('#email').fill(EMAIL)
    fit(p,'register')
    p.locator('[data-auth-action=register-email]').click()
    p.locator('#password').fill(PASSWORD)
    p.locator('[data-screen=register-password] button[type=submit]').click()
    p.locator('[data-screen=verify]').wait_for()
    assert p.locator('#verify-address').inner_text()==EMAIL
    assert p.locator('#verify-resend').is_disabled()
    p.evaluate('verifyResendAt=Date.now()-1; updateAuthControls()')
    p.locator('#verify-resend').click()
    p.wait_for_function('document.getElementById("verify-resend").disabled')
    assert state['email_requests']==2
    fit(p,'verify')
    p.locator('#email-code').fill('123456')
    p.locator('[data-screen=verify] button[type=submit]').click()
    p.locator('#dashboard').wait_for()
    p.wait_for_function('document.querySelectorAll(".currency-slide").length===3')
    assert p.locator('#balance-currency').inner_text()=='VLR'
    assert p.evaluate('groupCurrencyBalances(currencyState.accounts)[0].balance.toString()')=='200000'
    fit(p,'home')
    p.locator('#currency-dots button').nth(2).click()
    p.wait_for_function('currencyState.selected==="SIM:NVA"')
    p.wait_for_timeout(400)
    assert p.evaluate('account.id')==ACCOUNTS[0]['id']
    p.locator('#currency-track').evaluate('(el)=>el.scrollTo({left:el.clientWidth,behavior:"instant"})')
    p.wait_for_function('currencyState.selected==="SIM:ELN"')
    p.locator('[data-go=cards]').first.click()
    p.locator('#cards-hero').wait_for()
    fit(p,'cards')
    p.locator('[data-design-choice=midnight]').click()
    p.wait_for_function('selectedCardDesign==="midnight"')
    p.wait_for_timeout(400)
    p.locator('#card-new-open').click()
    assert p.locator('#card-design').input_value()=='midnight'
    p.locator('#issue-card').click()
    p.locator('#card-list .card-tile').wait_for()
    assert state['cards'][0]['design']=='midnight'
    p.reload(wait_until='load')
    p.locator('#dashboard').wait_for()
    p.wait_for_function('currencyState.groups.length===3')
    p.evaluate("show('overview')")
    p.wait_for_function('document.querySelector("[data-panel=overview]").hidden===false')
    p.evaluate("show('profile')")
    p.locator('#logout').click()
    p.locator('[data-screen=welcome]').wait_for()
    assert p.evaluate('currencyState.groups.length===0')
    p.locator('[data-auth-go=login]').first.click()
    p.locator('#login-email').fill(EMAIL)
    fit(p,'login')
    p.locator('[data-auth-action=login-email]').click()
    p.locator('#login-password').fill(PASSWORD)
    fit(p,'login-password')
    assert not errors,errors
    browser.close()
print('PASS: reference browser auth, card issue fixture, three currencies, five viewport sizes, logout and restore')
