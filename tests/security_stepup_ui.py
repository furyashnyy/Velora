#!/usr/bin/env python3
"""Chromium fixtures for both deployed bank shells; HTTP contract only, no real email/TOTP."""
import json
import os
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

ROOT = Path(__file__).resolve().parents[1]
WEB = ROOT / 'apps' / 'web'
ORIGIN = 'http://localhost:8765'
TOKEN = 'b' * 64
CODE = '123456'
SECRET = 'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA'
PASSWORD = 'fixture_password_123'
NEW = 'новыйпароль123'
SHOTS = Path(os.getenv('VELORA_SECURITY_SHOTS', '/tmp/velora-security-shots'))
SHOTS.mkdir(parents=True, exist_ok=True)


class Fixture:
    def __init__(self, mini, telegram_only=None):
        self.mini = mini
        self.telegram_only = mini if telegram_only is None else telegram_only
        self.calls = []
        self.send_limited = False
        self.verify_limited = False
        self.bank_session = 0
        self.signed = True
        self.email_verified = True
        self.mfa_enabled = False

    def serve(self, route):
        req = route.request
        path = urlsplit(req.url).path
        if path in ('/bank', '/mini/bank'):
            html = (WEB / 'bank.html').read_text()
            if self.mini:
                html = html.replace('<body class="bank">', '<body class="bank mini-bank">').replace(
                    '<section id="auth" class="auth rev-auth">', '<section id="auth" class="auth rev-auth" hidden inert>'
                ).replace(
                    '<main><div id="dashboard"',
                    '<section id="mini-bank-gate" hidden><p id="mini-bank-message"></p><form id="mini-bank-proof" hidden>'
                    '<input id="mini-bank-code"></form></section><div id="mini-admin-link" hidden></div><main><div id="dashboard"'
                )
            route.fulfill(status=200,content_type='text/html',body=html)
            return
        if path.startswith('/assets/'):
            asset = WEB / path.split('/')[-1]
            if asset.is_file():
                mime = {'.js':'application/javascript','.css':'text/css','.svg':'image/svg+xml'}.get(asset.suffix)
                route.fulfill(status=200,content_type=mime,body=asset.read_bytes())
            else: route.fulfill(status=404,body='')
            return
        if not path.startswith('/api/v1/'):
            route.fulfill(status=404,body='')
            return
        path = path.removeprefix('/api/v1')
        data = req.post_data_json or {} if req.method == 'POST' else {}
        self.calls.append((path, data))
        status, body = 200, {}
        if path == '/mini/bank-session':
            self.bank_session += 1
            assert self.mini
            body = {'token':TOKEN,'me':{'telegram_only':True,'email_verified':self.email_verified,'username':'fixture','accounts':[]}}
        elif path == '/me':
            body = {'telegram_only':self.telegram_only,'email_verified':self.email_verified,'username':'fixture','accounts':[]}
            if not self.signed: status,body=401,{'error':'unauthorized'}
        elif path == '/security/mfa':
            body = {'enabled':self.mfa_enabled,'pending':False,'configured':True,'recovery_remaining':4,'events':[]}
        elif path == '/security/step-up':
            assert self.telegram_only and data in ({'purpose':'mfa_begin'},{'purpose':'password_set'})
            if self.mini: assert req.headers.get('authorization') == 'Bearer ' + TOKEN
            if self.send_limited: status,body=429,{'error':'rate_limited'}
            else: body={'ok':True,'expires_in':600}
        elif path == '/security/mfa/begin':
            assert data.keys()=={'password'}
            if self.verify_limited: status,body=429,{'error':'rate_limited'}
            elif data['password'] != (CODE if self.mini else PASSWORD):
                status,body=403,{'error':'password_incorrect'}
            else: body = {'secret':SECRET,'expires_in':600,'qr':['10'*10+'1']*21}
        elif path == '/security/mfa/confirm':
            assert data == {'code':CODE}
            body={'recovery_codes':['a' * 32],'reauthenticate':True}
        elif path == '/security/password/initial/verify':
            assert self.telegram_only and set(data)=={'email_code'}
            if data['email_code']!=CODE: status,body=403,{'error':'password_incorrect'}
            else: body={'ok':True,'proof':'test_short_lived_proof','expires_in':300}
        elif path == '/security/password/initial':
            assert self.telegram_only and data['new_password']==NEW
            assert set(data)<= {'proof','new_password','code'}
            if data.get('proof')!='test_short_lived_proof': status,body=403,{'error':'password_incorrect'}
            elif self.mfa_enabled and not data.get('code'): status,body=403,{'error':'mfa_required'}
            elif self.mfa_enabled and data.get('code')!=CODE: status,body=403,{'error':'mfa_invalid'}
            else: self.signed=False;body={'reauthenticate':True}
        elif path == '/security/password':
            assert not self.mini and data['new_password']==NEW
            if data['current_password'] != PASSWORD: status,body=403,{'error':'password_incorrect'}
            elif data.get('code')!=CODE: status,body=403,{'error':'mfa_required'}
            else: self.signed=False;body={'reauthenticate':True}
        elif path in ('/history','/notifications','/companies','/cards','/security/sessions'):
            body={'items':[],'events':[],'unread':0}
        elif path == '/catalog':
            body={'currencies':[],'institutions':[]}
        elif path == '/companies/quote':
            body={'fee_minor':'0','capital_minor':'0','total_minor':'0','version':1}
        route.fulfill(status=status,content_type='application/json',body=json.dumps(body))

    def hits(self, path):
        return sum(p==path for p,_ in self.calls)


def opened(browser, mini, width, telegram_only=None):
    context=browser.new_context(viewport={'width':width,'height':900},locale='ru-RU',reduced_motion='reduce',
                                has_touch=width<=480,is_mobile=width<=480)
    context.grant_permissions(['clipboard-read','clipboard-write'],origin=ORIGIN)
    page=context.new_page()
    page.set_default_timeout(5000)
    page.add_init_script("""localStorage.setItem('velora-lang','ru');
      window.Telegram={WebApp:{initData:'user=%7B%22id%22%3A6789%7D',ready(){},expand(){}}};
      window.VeloraMiniStore={
        async read(key){return key.startsWith('velora.mini.session.')?JSON.stringify({token:'vmini_'+'a'.repeat(64),deadline:Date.now()+3600000}):''},
        async put(){},async clear(){}
      };""")
    clock0 = page.evaluate('Date.now()')
    page.clock.install(time=datetime.fromtimestamp(clock0/1000,timezone.utc))
    faults=[]
    page.on('pageerror',lambda error:faults.append(str(error)))
    fixture=Fixture(mini,telegram_only)
    page.route('**/*',fixture.serve)
    page.goto(ORIGIN+('/mini/bank' if mini else '/bank'))
    expect(page.locator('#dashboard')).to_be_visible()
    security(page)
    return page,fixture,faults


def security(page):
    page.evaluate("show('sessions')")
    expect(page.locator('#mfa-state')).to_have_text('Выключена')


with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox'])
    p,f,faults=opened(browser,True,1366)
    assert f.bank_session==1
    dialogs=[]
    p.on('dialog',lambda d:(dialogs.append(d.message),d.dismiss()))
    send=p.locator('#mfa-email-send')
    otp=p.locator('#mfa-email-code')
    bad=p.locator('#mfa-email-error')
    expect(p.locator('#password-change-form')).to_be_hidden()
    expect(p.locator('#passwordless-note')).to_be_visible()
    assert p.locator('#mfa-refresh').count()==0
    assert p.locator('[data-panel="sessions"] h2:visible').all_text_contents()==[
        'Безопасность','Установить пароль','Двухфакторная защита','Активные сессии','Журнал входов'
    ]
    expect(p.locator('#mfa-begin')).to_be_hidden()
    expect(otp).to_be_hidden()
    send.click()
    expect(otp).to_be_focused()
    expect(p.locator('#mfa-email-expiry')).to_contain_text('Код истекает через')
    expect(send).to_be_disabled()
    assert otp.bounding_box()['width']<=330
    p.screenshot(path=SHOTS/'two-factor-email-desktop.png',animations='disabled')
    otp.press('Enter')
    expect(bad).to_have_text('Введите все 6 цифр из письма.')
    assert f.hits('/security/mfa/begin')==0
    # Real Chromium keyboard paste into single semantic input, no clipboard network access.
    def paste(code):
        p.evaluate("text => navigator.clipboard.writeText(text)",code)
        otp.focus()
        p.keyboard.press('Control+v')
    paste('письмо целиком')
    expect(bad).to_contain_text('только цифры')
    paste('654 321')
    expect(bad).to_contain_text('Код неверен')
    expect(otp).to_have_attribute('aria-invalid','true')
    assert f.hits('/security/mfa/begin')==1
    for width in (320,390,768,1366):
        p.set_viewport_size({'width':width,'height':900})
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'),width
        slots=p.locator('.security-code-slots span').all()
        assert len(slots)==6 and slots[-1].bounding_box()['x']+slots[-1].bounding_box()['width']<=width
    p.set_viewport_size({'width':390,'height':844})
    p.screenshot(path=SHOTS/'two-factor-email-error-mobile.png',animations='disabled')
    f.verify_limited=True
    paste(CODE)
    expect(bad).to_contain_text('Слишком много попыток')
    assert f.hits('/security/mfa/begin')==2
    f.verify_limited=False
    p.clock.fast_forward(60_000)
    expect(send).to_be_enabled()
    send.click()
    expect(otp).to_be_focused()
    paste(CODE)
    expect(p.locator('#mfa-enrollment')).to_be_visible()
    expect(p.locator('#mfa-secret')).to_have_text(SECRET)
    expect(p.locator('#mfa-qr svg')).to_be_visible()
    expect(p.locator('#mfa-qr svg')).to_have_attribute('viewBox','0 0 29 29')
    expect(p.locator('#mfa-manual')).not_to_have_attribute('open','')
    p.locator('#mfa-manual summary').click()
    expect(p.locator('#mfa-secret')).to_be_visible()
    expect(otp).to_have_value('')
    expect(otp).to_be_hidden()
    assert f.hits('/security/mfa/begin')==3 and f.hits('/security/mfa/confirm')==0 and not dialogs
    p.locator('#mfa-confirm-code').fill(CODE)
    p.locator('#mfa-confirm>button.primary').click()
    assert len(dialogs)==1 and f.hits('/security/mfa/confirm')==0
    p.screenshot(path=SHOTS/'two-factor-app-mobile.png',animations='disabled')
    # Resume after the app had no opportunity to decrement interval ticks.
    p.clock.set_system_time(datetime.fromtimestamp(p.evaluate('Date.now()')/1000+30*60,timezone.utc))
    p.evaluate("window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true}))")
    expect(p.locator('#mfa-enrollment')).to_be_hidden()
    expect(p.locator('#mfa-secret')).to_have_text('')
    expect(p.locator('#mfa-qr svg')).to_have_count(0)
    expect(p.locator('#mfa-message')).to_contain_text('Время настройки истекло')
    send.click()
    expect(otp).to_be_focused()
    otp.press_sequentially('12')
    p.clock.set_system_time(datetime.fromtimestamp(p.evaluate('Date.now()')/1000+30*60,timezone.utc))
    p.evaluate("document.dispatchEvent(new Event('visibilitychange'))")
    expect(otp).to_be_hidden()
    expect(otp).to_have_value('')
    expect(p.locator('#mfa-email-status')).to_contain_text('Код истёк')
    f.send_limited=True
    send.click()
    expect(p.locator('#mfa-email-status')).to_contain_text('Слишком много попыток')
    expect(send).to_be_disabled()
    p.evaluate("show('profile')")
    security(p)
    expect(otp).to_be_hidden()
    expect(p.locator('#mfa-email-status')).to_be_empty()
    assert not faults,faults
    p.context.close()

    p,f,faults=opened(browser,True,390)
    p.evaluate("configureSecurity(true,false)")
    expect(p.locator('#password-email-required')).to_be_visible()
    expect(p.locator('#password-setup-open')).to_be_hidden()
    p.evaluate("configureSecurity(true,true)")
    f.mfa_enabled=True
    p.clock.fast_forward(31_000)
    expect(p.locator('#mfa-state')).to_contain_text('Включена')
    expect(p.locator('#mfa-change')).to_be_visible()
    f.mfa_enabled=False
    p.clock.fast_forward(31_000)
    expect(p.locator('#mfa-state')).to_have_text('Выключена')
    expect(p.locator('#mfa-change')).to_be_hidden()
    f.mfa_enabled=True
    p.clock.fast_forward(31_000)
    expect(p.locator('#mfa-state')).to_contain_text('Включена')
    wizard=p.locator('#initial-password')
    opener=p.locator('#password-setup-open')
    submit=p.locator('#password-setup-submit')
    otp=p.locator('#password-email-code')
    new=p.locator('#password-setup-new')
    duplicate=p.locator('#password-setup-confirm')
    mfa=p.locator('#password-setup-mfa')
    message=p.locator('#password-code-status')
    back=p.locator('#password-setup-back')
    opener.click()
    expect(wizard).to_be_visible()
    expect(p.locator('.layout aside nav')).to_be_hidden()
    assert wizard.bounding_box()['width']==390
    assert wizard.locator('input:visible').count()==0
    assert f.hits('/security/step-up')==0
    submit.click()
    expect(otp).to_be_focused()
    expect(wizard.locator('input:visible')).to_have_count(1)
    assert f.calls.count(('/security/step-up',{'purpose':'password_set'}))==1
    otp.fill('654321')
    submit.click()
    expect(message).to_contain_text('Код из письма неверен')
    expect(otp).to_have_value('')
    expect(new).to_be_hidden()
    assert f.hits('/security/password/initial')==0

    otp.fill(CODE)
    submit.click()
    expect(new).to_be_focused()
    expect(new).to_have_attribute('type','password')
    expect(new).to_have_attribute('autocomplete','new-password')
    p.screenshot(path=SHOTS/'first-password-new-mini-mobile.png',animations='disabled')
    expect(otp).to_have_value('')
    new.fill(NEW)
    submit.click()
    expect(duplicate).to_be_focused()
    expect(new).to_have_value('')
    duplicate.fill('mismatch')
    submit.click()
    expect(message).to_contain_text('Пароли не совпадают')
    expect(new).to_have_value('')
    expect(duplicate).to_have_value('')
    assert f.hits('/security/password/initial')==0

    new.fill(NEW)
    submit.click()
    duplicate.fill(NEW)
    submit.click()
    expect(mfa).to_be_focused()
    expect(wizard.locator('input:visible')).to_have_count(1)
    assert f.hits('/security/password/initial')==0
    assert NEW not in p.content() and 'test_short_lived_proof' not in p.content()
    assert p.evaluate("""() => Object.values(localStorage).concat(Object.values(sessionStorage))
      .every(value=>!value.includes('test_short_lived_proof')&&!value.includes('новыйпароль123'))""")
    mfa.fill('654321')
    submit.click()
    expect(message).to_contain_text('введите его снова')
    expect(new).to_be_focused()
    expect(mfa).to_have_value('')
    new.fill(NEW)
    submit.click()
    duplicate.fill(NEW)
    submit.click()
    expect(mfa).to_be_focused()
    back.click()
    expect(new).to_be_focused()
    expect(new).to_have_value('')
    expect(duplicate).to_have_value('')

    new.fill(NEW)
    submit.click()
    duplicate.fill(NEW)
    submit.click()
    mfa.fill(CODE)
    p.screenshot(path=SHOTS/'first-password-mini-mobile.png',animations='disabled')
    submit.click()
    expect(p.locator('#mini-bank-message')).to_contain_text('Пароль установлен')
    expect(wizard).to_be_hidden()
    assert f.hits('/security/password/initial')==2
    assert f.hits('/security/password/initial/verify')==2
    assert not faults,faults
    p.context.close()

    p,f,faults=opened(browser,False,1366,telegram_only=True)
    popup=p.locator('#initial-password')
    p.locator('#password-setup-open').click()
    expect(popup).to_be_visible()
    assert popup.bounding_box()['width']==1366
    p.locator('#password-setup-submit').click()
    p.locator('#password-email-code').fill(CODE)
    p.locator('#password-setup-submit').click()
    expect(p.locator('#password-setup-new')).to_be_focused()
    p.screenshot(path=SHOTS/'first-password-new-web-desktop.png',animations='disabled')
    p.locator('#password-setup-new').fill(NEW)
    p.locator('#password-setup-submit').click()
    p.clock.fast_forward(301_000)
    expect(p.locator('#password-code-status')).to_contain_text('Срок подтверждения истёк')
    expect(p.locator('#password-setup-confirm')).to_be_hidden()
    assert f.hits('/security/password/initial')==0
    p.locator('#password-setup-submit').click()
    p.locator('#password-email-code').fill(CODE)
    p.locator('#password-setup-submit').click()
    p.locator('#password-setup-new').fill(NEW)
    p.locator('#password-setup-submit').click()
    p.evaluate("show('profile')")
    expect(popup).to_be_hidden()
    expect(p.locator('#password-setup-confirm')).to_have_value('')
    expect(p.locator('.layout aside nav')).to_be_visible()
    security(p)
    p.locator('#password-setup-open').click()
    assert popup.locator('input:visible').count()==0
    p.locator('#password-setup-submit').click()
    p.locator('#password-email-code').fill(CODE)
    p.locator('#password-setup-submit').click()
    p.locator('#password-setup-new').fill(NEW)
    p.locator('#password-setup-submit').click()
    p.locator('#password-setup-confirm').fill(NEW)
    p.locator('#password-setup-submit').click()
    expect(p.locator('#auth-error')).to_contain_text('Пароль установлен')
    assert f.hits('/security/password/initial')==1
    assert any(path=='/security/password/initial' and set(body)=={'proof','new_password'} for path,body in f.calls)
    assert not faults,faults
    p.context.close()

    p,f,faults=opened(browser,False,1366)
    expect(p.locator('#mfa-email')).to_be_hidden()
    expect(p.locator('#mfa-begin')).to_be_visible()
    p.locator('#mfa-password').fill(PASSWORD)
    p.locator('#mfa-begin>button.primary').click()
    expect(p.locator('#mfa-enrollment')).to_be_visible()
    expect(p.locator('#mfa-secret')).to_have_text(SECRET)
    p.locator('#mfa-confirm-code').fill(CODE)
    assert f.hits('/security/mfa/confirm')==0
    current=p.locator('#password-current')
    new=p.locator('#password-new')
    again=p.locator('#password-confirm')
    password_msg=p.locator('#password-change-message')
    change=p.locator('#password-change-submit')
    change.click()
    expect(password_msg).to_have_text('Введите текущий пароль.')
    expect(current).to_be_focused()
    confirm_dialog={'accept':False,'seen':0}
    def handle(dialog):
        confirm_dialog['seen']+=1
        dialog.accept() if confirm_dialog['accept'] else dialog.dismiss()
    p.on('dialog',handle)
    def password_attempt(value, other=NEW, mfa=None):
        current.fill(value);new.fill(NEW);again.fill(other)
        if mfa: p.locator('#password-mfa').fill(mfa)
        change.click()
    password_attempt(PASSWORD, 'not matching')
    expect(password_msg).to_contain_text('Пароли не совпадают')
    expect(again).to_be_focused()
    password_attempt(PASSWORD)
    assert confirm_dialog['seen']==1 and f.hits('/security/password')==0
    confirm_dialog['accept']=True
    password_attempt('wrong_current_password')
    expect(password_msg).to_contain_text('Текущий пароль неверен')
    expect(current).to_be_focused()
    password_attempt(PASSWORD)
    expect(password_msg).to_contain_text('Введите код приложения')
    expect(p.locator('#password-mfa')).to_be_focused()
    password_attempt(PASSWORD,mfa=CODE)
    expect(p.locator('#auth[data-screen="login"]')).to_be_visible()
    expect(p.locator('#auth-error')).to_have_text('Пароль изменён. Войдите с новым паролем.')
    expect(p.locator('#dashboard')).to_be_hidden()
    assert f.hits('/security/password')==3 and not faults,faults
    p.context.close()
    browser.close()
print('PASS: Mini and web security, Ctrl+V/Enter, visual/error OTP, one POST per input, timed expiry and resume, staged initial password and password reauth')
