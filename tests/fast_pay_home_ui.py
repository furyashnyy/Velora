"""Phone QR and checkout OIDC boundaries in Chromium with a disposable local bank."""
import hashlib
import hmac
import http.client
import json
import os
import secrets
import socket
import sqlite3
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.parse import urlencode, urlparse, parse_qs
from urllib.request import urlopen
from uuid import uuid4

from playwright.sync_api import expect, sync_playwright
import smoke

ANDROID = 'Mozilla/5.0 (Linux; Android 14; Pixel 7) AppleWebKit/537.36 Chrome/138.0 Mobile Safari/537.36'
BOT = '1:' + 'x' * 32
TELEGRAM_USER = 123456
PAY_HOST = 'pay.example.test'


def screenshot(page, name):
    if destination := os.getenv('VELORA_FAST_PAY_SHOTS'):
        folder = Path(destination)
        folder.mkdir(parents=True, exist_ok=True)
        page.screenshot(path=folder / (name + '.png'), animations='disabled')


def request(port, host, path):
    conn = http.client.HTTPConnection('127.0.0.1', port)
    conn.request('GET', path, headers={'Host': host})
    response = conn.getresponse()
    result = response.status, dict(response.getheaders()), response.read()
    conn.close()
    return result


def invoice_fixture():
    merchant, _, _ = smoke.make()
    for _ in range(2):
        donor, account, _ = smoke.make()
        smoke.send_to_card(donor, account['id'], merchant, int(account['balance_minor']))
    def post(path, body):
        return smoke.ok(path, body, merchant, str(uuid4()))
    company = post('/companies', {'name':'Учебный магазин','tariff_version':smoke.ok('/companies/quote',token=merchant)['version']})
    version = smoke.ok('/network/quote',token=merchant)['version']
    store = post('/network/merchants', {'company_id':company['id'],'tariff_version':version})
    terminal = post('/network/terminals', {'merchant_id':store['id'],'tariff_version':version,'name':'Демо'})
    return post('/network/payments', {'terminal_id':terminal['id'],'amount_minor':'2500','description':'Учебный заказ'})['id']


def bridge(page, platform, *, native=True, telegram_user=TELEGRAM_USER):
    data = {'auth_date':str(int(time.time())), 'query_id':uuid4().hex, 'user':json.dumps({'id':telegram_user})}
    key = hmac.digest(b'WebAppData', BOT.encode(), 'sha256')
    data['hash'] = hmac.digest(key, '\n'.join(k+'='+v for k,v in sorted(data.items())).encode(), 'sha256').hex()
    sdk = 'window.Telegram={WebApp:{platform:'+json.dumps(platform)+',initData:'+json.dumps(urlencode(data))+''',
      ready(){},expand(){},isVersionAtLeast(){return '''+str(native).lower()+'''},
      onEvent(name,fn){window.scanEvents??={};window.scanEvents[name]=fn},
      offEvent(name,fn){if(window.scanEvents?.[name]===fn)delete window.scanEvents[name]},
      showScanQrPopup(_,cb){
        window.startHadDialog=document.querySelectorAll('dialog[open]').length;
        window.scans=(window.scans||0)+1;window.scanResult=cb;
      }}};'''
    page.route('https://telegram.org/js/telegram-web-app.js',lambda r:r.fulfill(content_type='application/javascript',body=sdk))


def exercise(browser, origin, buyer, invoice, width, mobile, platform=None, *, handoff=False, native=True, telegram_user=TELEGRAM_USER):
    options = dict(viewport={'width':width,'height':850}, is_mobile=mobile, has_touch=mobile, reduced_motion='reduce')
    if mobile:options['user_agent']=ANDROID
    with browser.new_context(**options) as context:
        p=context.new_page()
        p.set_default_timeout(8000)
        faults=[]
        p.on('pageerror', lambda error:faults.append(str(error)))
        if platform:
            bridge(p, platform, native=native, telegram_user=telegram_user)
            path='/mini'+('?view=fast-pay&invoice='+invoice if handoff else '')
        else:
            assert context.request.post(origin+'/api/v1/auth/browser/session',data={},headers={'Authorization':'Bearer '+buyer,'Origin':origin}).ok
            path='/bank'
        p.goto(origin+path)
        expect(p.locator('#dashboard')).to_be_visible()
        if handoff:
            expect(p.locator('#payment-review')).to_be_visible()
            expect(p.locator('#payment-id')).to_have_value(invoice)
            expect(p.locator('#payment-card-mode')).to_be_hidden()
            expect(p.locator('#checkout-merchant')).to_contain_text('Учебный магазин')
            assert p.url.split('?')[0].endswith('/mini/bank')
            p.once('dialog',lambda d:d.dismiss())
            p.locator('#authorize-button').click()
            assert smoke.ok('/network/payments/'+invoice,token=buyer)['status']=='pending'
            p.once('dialog',lambda d:d.accept())
            with p.expect_response(lambda r:r.url.endswith('/'+invoice+'/authorize-fast-pay')) as actual:
                p.locator('#authorize-button').click()
            assert actual.value.ok
            expect(p.locator('#payment-feedback')).to_be_visible()
            assert not faults,faults
            return
        opener=p.locator('#home-fast-pay')
        if not mobile or platform=='tdesktop':
            expect(opener).to_be_hidden()
            return
        buttons=p.locator('.vx-actions button:visible')
        expect(buttons).to_have_count(5)
        for b in buttons.all():
            rect=b.bounding_box()
            assert rect['width']>=44 and rect['height']>=44 and rect['x']>=0 and rect['x']+rect['width']<=width+1,rect
        boxes=[b.bounding_box() for b in buttons.all()]
        row_left=boxes[0]['x'];row_right=boxes[2]['x']+boxes[2]['width']
        pair_left=boxes[3]['x'];pair_right=boxes[4]['x']+boxes[4]['width']
        assert abs((pair_left-row_left)-(row_right-pair_right))<2
        assert boxes[3]['y']==boxes[4]['y']>boxes[0]['y']
        label=opener.locator('span').last
        expect(label).to_have_text('QR-сканер')
        assert label.evaluate('e=>{const r=document.createRange();r.selectNodeContents(e);return r.getClientRects().length===1}')
        screenshot(p,('mini' if platform else 'web')+'-home-'+str(width))
        if not platform:
            p.evaluate('window.BarcodeDetector=undefined')
        opener.click()
        expect(p.locator('#home-qr-dialog')).to_be_hidden()
        expect(p.locator('#home-qr-form, #home-qr-id')).to_have_count(0)
        if platform and native:
            assert p.evaluate('[window.scans, window.startHadDialog]') == [1,0]
            p.evaluate("window.scanEvents.scanQrPopupClosed()")
            expect(p.locator('#home-qr-status')).to_contain_text('Камера закрыта')
            expect(p.locator('#home-qr-fallback')).to_be_visible()
            assert p.evaluate("id=>scanResult('velora-fast-pay:v1:'+id)",invoice)
            expect(p.locator('#payment-review')).to_be_hidden()
            opener.click()
            assert p.evaluate("scanResult('https://example.invalid/order')")
            expect(p.locator('#home-qr-status')).to_contain_text('не QR')
            opener.click()
            assert p.evaluate("id=>scanResult('velora-fast-pay:v1:'+id)",invoice)
            expect(p.locator('#payment-review')).to_be_visible()
            expect(p.locator('#payment-id')).to_have_value(invoice)
            expect(p.locator('#home-qr-dialog')).to_be_hidden()
            screenshot(p,'mini-review-'+str(width))
        else:
            expect(p.locator('#home-qr-status')).to_contain_text('недоступен' if platform else 'не поддерживает')
            expect(p.locator('#home-qr-fallback')).to_be_visible()
            p.locator('#home-qr-fallback').click()
            expect(p.locator('#payment-id')).to_be_visible()
            expect(p.locator('#home-qr-dialog')).to_be_hidden()
        assert smoke.ok('/network/payments/'+invoice,token=buyer)['status']=='pending'
        assert not faults,faults


def photo_flow(browser, origin, host, port, buyer, invoice, width):
    # Render the actual QR returned by checkout. Linux headless Chromium has no
    # Android detector, so inject only its result and use the real file/bitmap path.
    status,_,svg=request(port,PAY_HOST,'/api/v1/pay/checkout/'+invoice+'/qr.svg')
    assert status==200
    art=browser.new_page()
    art.set_content(svg.decode())
    image=art.locator('body > svg').screenshot()
    art.close()
    with browser.new_context(user_agent=ANDROID,viewport={'width':width,'height':850},is_mobile=True,has_touch=True) as ctx:
        assert ctx.request.post(origin+'/api/v1/auth/browser/session',data={},headers={'Origin':origin,'Authorization':'Bearer '+buyer}).ok
        p=ctx.new_page()
        p.add_init_script("""window.BarcodeDetector=class{
          async detect(bitmap){if(!bitmap.width||!bitmap.height)throw Error('empty bitmap');
            return window.fixtureResults.map(rawValue=>({rawValue}));}
        };""")
        def upload(button, results):
            p.evaluate('v=>window.fixtureResults=v',results)
            with p.expect_file_chooser() as chooser:button.click()
            expect(p.locator('#home-qr-dialog')).to_be_hidden()
            chooser.value.set_files({'name':'checkout.png','mimeType':'image/png','buffer':image})
        p.goto(origin+'/bank')
        qr='velora-fast-pay:v1:'+invoice
        upload(p.locator('#home-fast-pay'),[qr,'velora-fast-pay:v1:'+str(uuid4())])
        expect(p.locator('#home-qr-status')).to_contain_text('один QR')
        expect(p.locator('#home-qr-review')).to_be_hidden()
        retry=p.locator('#home-fast-pay')
        # Exercise the same synthetic getMe username that the bot unit test uses.
        chat='https://t.me/fixturebot?start=pay_'+invoice
        def with_bot(r):
            result=r.fetch()
            r.fulfill(response=result,json={**result.json(),'fast_pay_chat':chat})
        def disabled(r):
            result=r.fetch()
            r.fulfill(response=result,json={**result.json(),'fast_pay':False})
        p.route('**/api/v1/network/payments/'+invoice,disabled,times=1)
        upload(retry,[qr])
        expect(p.locator('#home-qr-status')).to_contain_text('недоступен')
        expect(p.locator('#home-qr-chat')).to_be_hidden()
        expect(p.locator('#home-qr-handoff')).to_be_hidden()
        def without_bot(r):
            result=r.fetch()
            r.fulfill(response=result,json={**result.json(),'fast_pay_chat':None})
        p.route('**/api/v1/network/payments/'+invoice,without_bot,times=1)
        upload(retry,[qr])
        expect(p.locator('#home-qr-merchant')).to_have_text('Учебный магазин')
        p.locator('#home-qr-command-route').click()
        expect(p.locator('#home-qr-command')).to_have_text('/pay '+invoice)
        expect(p.locator('#home-qr-handoff')).to_be_visible()
        p.locator('#home-qr-close').click()
        p.route('**/api/v1/network/payments/'+invoice,with_bot,times=1)
        upload(retry,[qr])
        expect(p.locator('#home-qr-chat')).to_have_attribute('href',chat)
        expect(p.locator('#home-qr-merchant')).to_have_text('Учебный магазин')
        expect(p.locator('#home-qr-id')).to_have_count(0)
        expect(p.locator('#home-qr-handoff')).to_be_hidden()
        controls=[p.locator('#'+key).bounding_box() for key in ('home-qr-merchant','home-qr-amount','home-qr-chat')]
        assert all(a['y']+a['height']<=b['y']+1 for a,b in zip(controls,controls[1:]))
        screenshot(p,'web-photo-review-'+str(width))
        p.route(chat,lambda r:r.fulfill(status=200,body='Synthetic Telegram handoff'))
        p.locator('#home-qr-chat').click()
        assert p.url==chat
        p.go_back()
        expect(p.locator('#home-fast-pay')).to_be_visible()
        with p.expect_file_chooser():p.locator('#home-fast-pay').click()
        p.locator('#home-qr-photo').dispatch_event('cancel')
        expect(p.locator('#home-qr-status')).to_contain_text('камера недоступна')
        expect(p.locator('#home-qr-dialog')).to_be_hidden()
        assert smoke.ok('/network/payments/'+invoice,token=buyer)['status']=='pending'


def oidc(browser, origin, host, port, invoice, db):
    callback='https://'+host+'/auth/telegram/callback'
    _,_,body=request(port,PAY_HOST,'/api/v1/pay/checkout/'+invoice)
    assert json.loads(body)['bank_url']=='https://'+host+'/bank?checkout='+invoice
    status,headers,_=request(port,host,'/auth/telegram/start')
    assert status==303 and parse_qs(urlparse(headers['location']).query)['redirect_uri']==[callback]
    # A callback opened in a separate browser has no state cookie.
    state=parse_qs(urlparse(headers['location']).query)['state'][0]
    status,headers,_=request(port,host,'/auth/telegram/callback?state='+state+'&code=fixture')
    assert status==303 and headers['location']=='/bank?telegram=error'
    with browser.new_context() as ctx:
        p=ctx.new_page()
        p.goto(origin+'/bank?checkout='+invoice)
        expect(p.locator('#oidc-login')).to_be_visible()
        # Start after a successfully verified callback. No provider key or live login is used here.
        proof=secrets.token_hex(32)
        with sqlite3.connect(db) as conn:
            conn.execute('INSERT INTO telegram_oidc_grants VALUES(?,?,unixepoch()+300)',(hashlib.sha256(proof.encode()).digest(),TELEGRAM_USER))
        ctx.add_cookies([{'name':'__Host-velora_oidc_grant','value':proof,'url':'https://'+host+'/','secure':True,'httpOnly':True,'sameSite':'Lax'}])
        finishes=[]
        p.on('request',lambda req:finishes.append(1) if req.url.endswith('/auth/telegram/finish') else None)
        p.route('**/api/v1/me',lambda r:r.abort('failed'),times=1)
        p.goto(origin+'/bank?telegram=ready')
        expect(p.locator('#payment-review')).to_be_visible()
        expect(p.locator('#payment-id')).to_have_value(invoice)
        assert len(finishes)==1, finishes
        assert p.evaluate("fetch('/api/v1/me').then(r=>r.ok)")


def main():
    binary=str(Path(os.environ['VELORA_BIN']).resolve())
    with tempfile.TemporaryDirectory(prefix='velora-qr-auth-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port=sock.getsockname()[1]
        host='127.0.0.1:'+str(port)
        origin=smoke.BASE='http://'+host
        db=tmp+'/fixture.sqlite'
        env=dict(PATH=os.environ['PATH'],APP_BIND=host,APP_ENV='development',SQLITE_PATH=db,
                 ALLOWED_HOSTS=host+',landing.example.test,'+PAY_HOST,BANK_HOST=host,
                 LANDING_HOST='landing.example.test',PAY_HOST=PAY_HOST,TELEGRAM_MINI_ORIGIN='https://'+host,
                 TELEGRAM_BOT_TOKEN=BOT,TELEGRAM_OIDC_CLIENT_ID='1',TELEGRAM_OIDC_CLIENT_SECRET='fixture',
                 TELEGRAM_OIDC_REDIRECT_URI='https://'+host+'/auth/telegram/callback')
        subprocess.run([binary,'--init'],cwd=tmp,env=env,check=True,stdout=subprocess.DEVNULL)
        with subprocess.Popen([binary],cwd=tmp,env=env,stdout=subprocess.DEVNULL) as server:
            try:
                for _ in range(150):
                    try:
                        if urlopen(origin+'/healthz',timeout=.3).status==200:break
                    except OSError:time.sleep(.05)
                invoice=invoice_fixture()
                buyer,_,credentials=smoke.make()
                smoke.receive_card(buyer)
                with sqlite3.connect(db) as conn:
                    conn.execute('UPDATE users SET email=?,email_verified=1 WHERE username=?',('buyer@example.test',credentials['username']))
                    conn.execute('INSERT INTO telegram_links(user_id,telegram_id) SELECT id,? FROM users WHERE username=?',(TELEGRAM_USER,credentials['username']))
                    conn.execute('INSERT INTO mini_consents(user_id) SELECT id FROM users WHERE username=?',(credentials['username'],))
                # Desktop checks use another linked fixture: do not exhaust the real
                # per-Telegram-account limit when opening six independent contexts.
                desktop_buyer,_,desktop_credentials=smoke.make()
                desktop_name=desktop_credentials['username']
                with sqlite3.connect(db) as conn:
                    conn.execute('UPDATE users SET email=?,email_verified=1 WHERE username=?',('desktop@example.test',desktop_name))
                    conn.execute('INSERT INTO telegram_links(user_id,telegram_id) SELECT id,? FROM users WHERE username=?',(TELEGRAM_USER+1,desktop_name))
                    conn.execute('INSERT INTO mini_consents(user_id) SELECT id FROM users WHERE username=?',(desktop_name,))
                for path in ('/bank','/mini/bank'):
                    _,headers,_=request(port,host,path)
                    assert 'camera=()' in headers['permissions-policy'] and "default-src 'none'" in headers['content-security-policy']
                with sync_playwright() as pw:
                    browser=pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'),args=['--no-sandbox'])
                    oidc(browser,origin,host,port,invoice,db)
                    for width in (320,390):
                        photo_flow(browser,origin,host,port,buyer,invoice,width)
                        for platform in (None,'android'):
                            exercise(browser,origin,buyer,invoice,width,True,platform)
                    for width in (320,1280):
                        for platform in (None,'tdesktop'):
                            exercise(browser,origin,desktop_buyer,invoice,width,False,platform,telegram_user=TELEGRAM_USER+1)
                    exercise(browser,origin,buyer,invoice,390,True,'android',native=False)
                    exercise(browser,origin,buyer,invoice,390,True,'android',handoff=True)
                    browser.close()
                print('PASS: phone-only QR, web fallback, Mini scanner and confirmation, invoice handoff, OIDC cookie recovery')
            finally:server.terminate()


if __name__=='__main__':
    main()
