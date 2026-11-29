#!/usr/bin/env python3
"""Real browser assets against explicitly fake API. No real secrets or TOTP validation."""
import os,re,json
from pathlib import Path
from playwright.sync_api import sync_playwright
root=Path(__file__).resolve().parents[1];web=root/'apps/web';ui=root/'apps/mobile/ui';out=root/'docs/screenshots'
A='a1111111-1111-4111-8111-111111111111';NOW='2026-11-29T15:00:00Z';ACCOUNT={'id':A,'bank':'velora','currency':'SIM:VLR','balance_minor':'124000'}
SECRET='AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA';CODES=[f'{i:032x}' for i in range(1,9)]
state={'enabled':False,'pending':False,'calls':[],'configured':True,'rotated':False,'login_fail':False}
PW='fixture_password_123';CODE='123456'
def source(p):return re.sub(r'<script[^>]+src=[^>]+></script>|<link[^>]+rel="stylesheet"[^>]+>','',p.read_text())
def response(path,method,body):
    p=path.removeprefix('/api/v1');b=json.loads(body) if body else {};state['calls'].append((p,b))
    def ok(d):return [200,d]
    if p=='/auth/login':
        if state['enabled'] and b.get('code')!=CODE:return [403,{'error':'mfa_required'}]
        return ok({'token':'fixture'})
    if p=='/me':return ok({'username':'demo','accounts':[ACCOUNT]})
    if p=='/history':return ok({'items':[]})
    if p=='/catalog':return ok({'currencies':[],'institutions':[]})
    if p=='/companies':return ok({'items':[]})
    if p=='/companies/quote':return ok({'fee_minor':'50000','capital_minor':'200000','total_minor':'250000','version':1})
    if p=='/notifications':return ok({'items':[],'unread':0})
    if p=='/security/sessions':return ok({'items':[],'events':[]})
    if p=='/security/mfa':return ok({'enabled':state['enabled'],'pending':state['pending'],'configured':state['configured'],'recovery_remaining':8 if state['enabled'] else 0,'events':[{'kind':'enabled','created_at':NOW}] if state['enabled'] else []})
    if p=='/security/mfa/begin':
        if b.get('password')!=PW:return [403,{'error':'password_incorrect'}]
        state['pending']=True;return ok({'secret':SECRET,'expires_in':600})
    if p=='/security/mfa/cancel':state['pending']=False;return ok({'ok':True})
    if p=='/security/mfa/confirm':
        assert state['pending']
        if b.get('code')!=CODE:return [403,{'error':'mfa_invalid'}]
        state['enabled']=True;state['pending']=False;return ok({'recovery_codes':CODES,'reauthenticate':True})
    if p=='/security/mfa/change':
        assert b['password']==PW and b['code']==CODE
        if b['action']=='rotate':state['rotated']=True;return ok({'recovery_codes':CODES,'reauthenticate':True})
        assert b['action']=='disable';state['enabled']=False;return ok({'recovery_codes':[],'reauthenticate':True})
    if p=='/developer/keys':
        if method=='GET':return ok({'items':[]})
        assert b.get('code')==CODE;return ok({'key':'vdev_'+'0'*64})
    if p=='/security/password':assert b.get('code')==CODE;return ok({'reauthenticate':True})
    return ok({})
with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox']);p=browser.new_page(viewport={'width':390,'height':844});p.set_default_timeout(5000);errors=[];p.on('pageerror',lambda e:errors.append(str(e)));p.on('dialog',lambda d:d.accept());p.set_content(source(web/'bank.html'));p.add_style_tag(content=(web/'style.css').read_text());p.expose_function('mfaFixture',response);p.add_script_tag(content="window.fetch=async(path,o={})=>{const [status,data]=await mfaFixture(path,o.method||'GET',o.body||'');return new Response(JSON.stringify(data),{status,headers:{'Content-Type':'application/json'}})};")
    for js in re.findall(r'<script defer src="/assets/([^"/]+)"></script>',(web/'bank.html').read_text()):p.add_script_tag(content=(web/js).read_text())
    def login(code=None):
        p.locator('#username').fill('demo');p.locator('#password').fill(PW)
        if code:p.locator('#login-mfa').fill(code)
        p.locator('#auth-submit').click()
    def nav():p.evaluate("show('sessions')");p.locator('#mfa-state').wait_for()
    def begin(password=PW):p.locator('#mfa-password').fill(password);p.locator('#mfa-begin button').click()
    def change(action):p.locator('#mfa-change-password').fill(PW);p.locator('#mfa-change-code').fill(CODE);p.locator('#mfa-action').select_option(action);p.locator('#mfa-change button').click()
    def widths():
        for w in [320,360,390,768,1366]:p.set_viewport_size({'width':w,'height':844});assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'),w
        p.set_viewport_size({'width':390,'height':844})
    login();p.locator('#dashboard').wait_for();nav();p.locator('#mfa-begin').wait_for();begin('wrong');p.wait_for_function("document.getElementById('mfa-message').textContent.toLowerCase().includes('невер')");begin();p.locator('#mfa-secret').wait_for();assert p.locator('#mfa-secret').inner_text()==SECRET
    widths();p.screenshot(path=str(out/'mfa-enrollment-mobile-fixture.png'),full_page=True);p.locator('#mfa-cancel').click();p.locator('#mfa-begin').wait_for();assert p.locator('#mfa-secret').inner_text()==''
    begin();p.locator('#mfa-enrollment').wait_for();p.locator('#mfa-confirm-code').fill('654321');p.locator('#mfa-confirm button').click();p.wait_for_function("document.getElementById('mfa-message').textContent.includes('неверен')");p.locator('#mfa-confirm-code').fill(CODE);p.locator('#mfa-confirm button').click();p.locator('#mfa-recovery-screen').wait_for();assert len(p.locator('#mfa-recovery-codes').inner_text().splitlines())==8 and p.locator('#auth-form').is_hidden();widths();p.screenshot(path=str(out/'mfa-recovery-fixture.png'),full_page=True);p.locator('#mfa-done').click();assert p.locator('#mfa-recovery-codes').inner_text()==''
    login();p.wait_for_function("document.getElementById('auth-error').textContent.includes('код приложения')");assert p.locator('#password').input_value()=='';login(CODE);p.locator('#dashboard').wait_for();nav();p.locator('#mfa-change').wait_for();assert 'Включена' in p.locator('#mfa-state').inner_text();widths();p.screenshot(path=str(out/'mfa-settings-light-fixture.png'),full_page=True);p.locator('#theme').click();widths();p.screenshot(path=str(out/'mfa-settings-dark-fixture.png'),full_page=True);p.locator('#theme').click()
    p.evaluate("show('api-keys')");p.locator('#key-label').fill('Integration');p.locator('#key-mfa').fill(CODE);p.locator('#key-submit').click();p.locator('#key-secret').wait_for();assert p.locator('#key-mfa').input_value()==''
    nav();p.locator('#mfa-change').wait_for();change('rotate');p.locator('#mfa-recovery-screen').wait_for();assert state['rotated'];p.locator('#mfa-done').click();login(CODE);p.locator('#dashboard').wait_for();nav();p.locator('#mfa-change').wait_for();change('disable');p.locator('#auth-form').wait_for();assert not state['enabled'];assert not errors,errors;p.close()
    p=browser.new_page(viewport={'width':390,'height':844});p.set_default_timeout(5000);p.set_content(source(ui/'index.html'));p.add_style_tag(content=(ui/'mobile.css').read_text());p.add_script_tag(content="window.__TAURI__={core:{invoke:async(n,a={})=>{if(n==='configured')return true;if(n==='login'){if(a.code!=='123456')throw 'mfa_required';return;}if(n==='snapshot')return {me:{username:'demo',accounts:["+json.dumps(ACCOUNT)+"]},history:{items:[]}};throw 'invalid_view';}}};");p.add_script_tag(content=(ui/'mobile.js').read_text());p.locator('#login-button').wait_for();p.locator('#username').fill('demo');p.locator('#password').fill(PW);p.locator('#login-button').click();p.wait_for_function("document.getElementById('message').textContent.includes('резервный код')");p.locator('#password').fill(PW);p.locator('#login-mfa').fill(CODE);p.screenshot(path=str(out/'native-mfa-login-fixture.png'),full_page=True);p.locator('#login-button').click();p.locator('#account-view').wait_for();assert p.locator('#login-mfa').input_value()=='';browser.close()
print('PASS: web MFA enrollment/cancel/error/recovery display/reauth/step-up/rotation/disable; both themes and five widths; mobile MFA login fixture')
