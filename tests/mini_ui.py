#!/usr/bin/env python3
"""Chromium fixtures; no real Telegram or server authentication."""
import os,re,json
from pathlib import Path
from playwright.sync_api import sync_playwright
root=Path(__file__).resolve().parents[1];web=root/'apps/web';out=root/'docs/screenshots';out.mkdir(parents=True,exist_ok=True);NOW='2026-11-29T15:00:00Z';TOKEN='vmini_'+'a'*64;INIT='user=%7B%22id%22%3A123%7D&hash=fixture'
A='a1111111-1111-4111-8111-111111111111';ACCOUNT={'id':A,'bank':'velora','currency':'SIM:VLR','balance_minor':'124000'}
def source(path):return re.sub(r'<script[^>]+src=[^>]+></script>|<link[^>]+rel="stylesheet"[^>]+>','',path.read_text())
def widths(p):
    for w in (320,360,390,768,1366):
        p.set_viewport_size({'width':w,'height':844});assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'),w
    p.set_viewport_size({'width':390,'height':844})
with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox']);errors=[]
    p=browser.new_page(viewport={'width':390,'height':844});p.on('pageerror',lambda e:errors.append(str(e)));p.set_content(source(web/'mini.html'));p.add_style_tag(content=(web/'mini.css').read_text());p.add_script_tag(content="window.fetch=()=>{throw Error('ordinary browser must not call API')}");p.add_script_tag(content=(web/'mini-storage.js').read_text());p.add_script_tag(content=(web/'mini.js').read_text());assert p.locator('#connect').is_hidden();assert 'обычном браузере' in p.locator('#entry-status').inner_text();p.close()
    state={'exchange_error':None,'expired':False,'logout_fail':False,'email_verified':True,'email_error':False,'calls':[]}
    def fixture(path,options):
        state['calls'].append(path);assert path.startswith('/api/v1/mini/');assert options.get('redirect')=='error' and options.get('credentials')=='omit'
        name=path.removeprefix('/api/v1/mini/');base={'simulation':True,'as_of':NOW}
        if name=='exchange':
            assert options['method']=='POST' and 'Authorization' not in options['headers'] and json.loads(options['body'])=={'init_data':INIT}
            return [409,{'error':state['exchange_error']}] if state['exchange_error'] else [200,{'token':TOKEN,'scope':'mini:read','expires_in':900}]
        assert options['headers']['Authorization']=='Bearer '+TOKEN
        if name=='logout':return [503,{'error':'database_error'}] if state['logout_fail'] else [200,{'ok':True}]
        if state['expired']:return [401,{'error':'unauthorized'}]
        if name=='resume':return [200,{'email':'demo@example.test','email_verified':state['email_verified'],'expires_in':900}]
        if name=='email':return [503,{'error':'database_error'}] if state['email_error'] else [200,{'email':'demo@example.test','email_verified':state['email_verified']}]
        if name=='admin':return [403,{'error':'forbidden'}]
        if name=='view/home':return [200,{**base,'username':'demo <script>','accounts':[ACCOUNT,{'bank':'velora','currency':'SIM:NVA','balance_minor':'98400'}],'unread':2}]
        if name=='view/history':return [200,{**base,'items':[{'kind':'transfer','bank':'velora','created_at':NOW,'currency':'SIM:VLR','amount_minor':'-5800'}]}]
        if name=='view/notifications':return [200,{**base,'unread':1,'items':[{'kind':'support_reply','created_at':NOW,'read':False}]}]
        if name=='view/cards':return [200,{**base,'items':[{'design':'azure','status':'frozen','expires_at':NOW}]}]
        raise AssertionError(name)
    def launch(cached=False,signed_out=False,full_bank=False):
        p=browser.new_page(viewport={'width':390,'height':844});p.set_default_timeout(5000);p.on('pageerror',lambda e:errors.append(str(e)));p.route('https://velora.test/mini',lambda route:route.fulfill(status=200,content_type='text/html',body=source(web/'mini.html').replace('<body>','<body data-full-bank="true">') if full_bank else source(web/'mini.html')));p.route('https://velora.test/mini/bank',lambda route:route.fulfill(status=200,content_type='text/html',body='<p>Full bank route fixture</p>'));p.goto('https://velora.test/mini');p.add_style_tag(content=(web/'mini.css').read_text());p.expose_function('miniFixture',fixture);p.add_script_tag(content="window.Telegram={WebApp:{initData:'"+INIT+"',colorScheme:'light',ready(){},expand(){},close(){}}};window.fetch=async(path,o)=>{const [status,data]=await miniFixture(path,{method:o.method,body:o.body,headers:o.headers,redirect:o.redirect,credentials:o.credentials});return new Response(JSON.stringify(data),{status,headers:{'Content-Type':'application/json'}});};");p.evaluate("([cached,out,token])=>{if(cached)localStorage.setItem('velora.mini.session.123',JSON.stringify({token,deadline:Date.now()+900000}));if(out)localStorage.setItem('velora.mini.signed-out.123','1')}",[cached,signed_out,TOKEN]);p.add_script_tag(content=(web/'mini-storage.js').read_text());p.add_script_tag(content=(web/'mini.js').read_text());return p
    p=launch();p.wait_for_function("document.getElementById('content').textContent.includes('VLR')");assert '984,00 NVA' in p.locator('#content').inner_text();assert p.locator('#signed script').count()==0;assert 'demo <script>' in p.locator('#welcome').inner_text();widths(p);assert p.locator('#admin-nav').is_hidden();p.screenshot(path=str(out/'mini-home-dark-fixture.png'),full_page=True);p.locator('#theme').click();widths(p);p.screenshot(path=str(out/'mini-home-light-fixture.png'),full_page=True);p.locator('#theme').click()
    for view,expected in [('history','58,00 VLR'),('notifications','Ответ поддержки'),('cards','Заморожена')]:
        p.locator('[data-view='+view+']').click();p.wait_for_function('(x)=>document.getElementById("content").textContent.includes(x)',arg=expected);widths(p);p.screenshot(path=str(out/f'mini-{view}-fixture.png'),full_page=True)
    state['expired']=True;p.locator('[data-view=home]').click();p.locator('#entry').wait_for();assert p.locator('#content').inner_text()=='' and p.locator('#navigation').is_hidden();p.close();state['expired']=False
    state['exchange_error']='mini_replay';p=launch();p.wait_for_function("document.getElementById('entry-status').textContent.includes('уже использован')");assert p.locator('#signed').is_hidden();p.close();state['exchange_error']=None
    p=launch();p.wait_for_function("document.getElementById('content').textContent.includes('VLR')");state['logout_fail']=True;p.locator('#signout').click();p.wait_for_function("document.getElementById('entry-status').textContent.includes('истечёт сама')");assert p.locator('#content').inner_text()=='';assert p.evaluate("localStorage.getItem('velora.mini.signed-out.123')")=='1'
    p.close();state['logout_fail']=False
    state['email_verified']=False;state['calls'].clear();p=launch();p.locator('#email-gate').wait_for();assert p.locator('#signed').is_hidden() and not any('/view/' in x for x in state['calls']);p.close()
    state['email_verified']=True;state['email_error']=True;state['calls'].clear();p=launch();p.locator('#connect').wait_for();assert p.locator('#signed').is_hidden() and not any('/view/' in x for x in state['calls']);p.close()
    state['email_error']=False;state['calls'].clear();p=launch(cached=True);p.wait_for_function("document.getElementById('content').textContent.includes('VLR')");assert any('/resume' in x for x in state['calls']) and not any('/exchange' in x for x in state['calls']);assert p.evaluate("localStorage.getItem('velora.mini.session.123')") is None;assert p.evaluate("sessionStorage.getItem('velora.mini.session.123')") is not None;p.close()
    state['calls'].clear();p=launch(signed_out=True);p.locator('#connect').wait_for();assert not state['calls'];p.close()
    state['calls'].clear();p=launch(full_bank=True);p.wait_for_url('**/mini/bank');assert any('/email' in x for x in state['calls']);p.close()
    assert not errors,errors;browser.close()
print('PASS: Mini App UI fixtures, four views, 5 widths, themes, no Telegram mode, replay/expired/logout failure')
