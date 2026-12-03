"""Chromium fixtures for terminal and packaged mobile UI; no native/SQL execution."""
from pathlib import Path
import os,re
from playwright.sync_api import sync_playwright
root=Path(__file__).resolve().parents[1];web=root/'apps/web';out=Path(os.environ.get('VELORA_DEVICE_UI_SHOTS',root/'docs/screenshots'));out.mkdir(parents=True,exist_ok=True)
fixture=r'''
const KEY='vpos_'+'a'.repeat(64),T='a1111111-1111-4111-8111-111111111111',P='d4444444-4444-4444-8444-444444444444';let cred=null,pay=null,failed=false,idem=null;
window.confirm=()=>true;window.print=()=>{if(!document.getElementById('print-receipt').querySelector('.vpr-paper'))throw Error('receipt paper missing');window.printed=true};
if(!crypto.randomUUID)Object.defineProperty(crypto,'randomUUID',{value:()=>T});
window.fetch=async(path,o={})=>{if(path==='/healthz')return {ok:true,status:200};const x=path.slice(7),h=o.headers||{},b=o.body?JSON.parse(o.body):null;let data,status=200;
 if(x==='/auth/login')data={token:'owner'};
 else if(x==='/service-links')data={pay:'https://pay.example.test'};
 else if(x==='/auth/logout')data={ok:true};
 else if(x==='/network/merchants'){if(h.Authorization!=='Bearer owner')throw Error('wrong owner auth');data={items:[{name:'Luma Market',terminals:[{id:T,name:'Касса 01'}]}]};}
 else if(x.endsWith('/credential')&&o.method==='GET')data={credential:cred};
 else if(x.endsWith('/credential')){if(b.expected_id!==(cred?.id||null))throw Error('wrong credential expectation');cred={id:T,active:true,expires_at:'2026-12-29T00:00:00Z'};data={...cred,device_key:KEY};}
 else if(x.endsWith('/credential/revoke')){if(b.expected_id!==T)throw Error('wrong revoke');cred=null;data={ok:true};}
 else if(x.startsWith('/device/')){if(h.Authorization!=='Bearer '+KEY||!cred){status=401;data={error:'unauthorized'};}
 else if(x==='/device/info')data={terminal_id:T,terminal:'Касса 01',merchant:'Velora · Магазин',currency:'SIM:VLR',bank:{id:'velora',name:'Velora Bank'}};
 else if(x==='/device/payments'&&o.method==='GET')data={items:pay?[pay]:[]};
 else if(x==='/device/payments'){if(b.amount_minor!=='450'||b.description!=='Оплата по счёту'||!h['Idempotency-Key'])throw Error('wrong invoice');if(!failed){failed=true;idem=h['Idempotency-Key'];pay={id:P,amount_minor:'450',fee_minor:'9',merchant_net_minor:'441',payment_method:'card',currency:'SIM:VLR',description:'Оплата по счёту',status:'pending',changed_at:'2026-11-29T12:00:00Z'};throw Error('simulated lost response');}if(h['Idempotency-Key']!==idem)throw Error('changed retry key');data={id:P,status:pay.status,replayed:true};}
 else if(x.endsWith('/capture')){if(pay.status!=='authorized')throw Error('invalid fixture state');pay.status='captured';data={id:P,status:'captured'};}
 else if(x.endsWith('/cancel')){pay.status='cancelled';data={id:P,status:'cancelled'};}
 else if(x==='/device/payments/'+P)data=pay;else throw Error('unexpected device endpoint '+x);
 }else throw Error('unexpected endpoint '+x);
 return {ok:status===200,status,json:async()=>data};};
Object.defineProperty(navigator,'clipboard',{value:{writeText:async text=>{window.copied=text;}}});
window.authorizeFixture=()=>{pay.status='authorized'};window.pendingFixture=()=>{pay.status='pending'};
'''
mobile_fixture=r'''
let signed=false;window.__TAURI__={core:{invoke:async(n,a)=>{if(n==='configured')return true;if(n==='login'){if(a.username!=='demo'||a.password!=='fake-password')throw Error('wrong input');signed=true;return;}if(n==='logout'){signed=false;return;}if(n==='snapshot'&&signed)return {me:{username:'demo',accounts:[{id:'one',bank:'velora',currency:'SIM:VLR',balance_minor:'124000',reserved_minor:'2000',fx_reserved_minor:'0'},{id:'two',bank:'velora',currency:'SIM:NVA',balance_minor:'98400'}]},history:{items:[{type:'grant',amount_minor:'100000',currency:'SIM:VLR',created_at:'2026-11-29T12:00:00Z'}]}};throw 'unauthorized';}}};
'''
def source(path):
    s=path.read_text();return re.sub(r'<script[^>]+src=[^>]+></script>|<link[^>]+rel="stylesheet"[^>]+>','',s)
def test_widths(page):
    for w in [320,360,390,768,1366]:
        page.set_viewport_size({'width':w,'height':844});assert page.evaluate('document.documentElement.scrollWidth <= innerWidth'),w
    page.set_viewport_size({'width':390,'height':844})
with sync_playwright() as p:
    browser=p.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox']);page=browser.new_page(viewport={'width':390,'height':844});errors=[];page.on('pageerror',lambda e:errors.append(str(e)));page.set_default_timeout(5000)
    page.set_content(source(web/'terminal-management.html'));page.add_style_tag(content=(web/'terminal.css').read_text());page.add_style_tag(content=(web/'terminal-receipt.css').read_text());page.add_script_tag(content=(web/'terminal-receipt.js').read_text());page.add_script_tag(content=fixture);page.add_script_tag(content=(web/'terminal.js').read_text());
    assert page.get_by_role('heading',name='Веб-терминал',exact=True).is_visible() and page.locator('#velora-preloader').count()==0
    assert page.locator('.pos-wordmark').inner_text()=='velora.'
    assert page.get_by_text('Корзина',exact=False).count()==0
    assert page.locator('.pos-head').evaluate('(el) => getComputedStyle(el).animationName') == 'none'
    page.emulate_media(reduced_motion='reduce')
    assert page.locator('.pos-head').evaluate('(el) => getComputedStyle(el).animationName') == 'none'
    assert page.locator('h1').is_visible()
    assert page.locator('#device-tab').get_attribute('aria-pressed')=='true' and page.locator('#owner-panel').is_hidden()
    test_widths(page);page.screenshot(path=str(out/'terminal-connect-mobile.png'),full_page=True)
    page.set_viewport_size({'width':1440,'height':1000});page.screenshot(path=str(out/'terminal-connect-desktop.png'),full_page=True);page.set_viewport_size({'width':390,'height':844})
    page.locator('#owner-tab').click();page.set_viewport_size({'width':1440,'height':1000});page.screenshot(path=str(out/'terminal-owner-login-desktop.png'),full_page=True);page.set_viewport_size({'width':390,'height':844});page.screenshot(path=str(out/'terminal-owner-login-mobile.png'),full_page=True);page.locator('#owner-name').fill('demo');page.locator('#owner-password').fill('fake-password');page.locator('#owner-form button').click();page.locator('#issue-key').click();page.locator('#new-key-box').wait_for();key=page.locator('#new-key').input_value();assert key.startswith('vpos_');page.locator('#copy-key').click();assert page.evaluate('window.copied')==key;page.locator('#hide-key').click();assert page.locator('#new-key').input_value()=='';test_widths(page);page.screenshot(path=str(out/'terminal-provision-mobile.png'),full_page=True)
    page.locator('#device-tab').click();page.locator('#device-key').fill(key);page.locator('#device-form button').click();page.locator('#device-work').wait_for()
    page.locator('#pos-menu-main [data-pos-menu=service]').click()
    page.locator('[data-pos-menu=info]').click()
    assert page.locator('#info-terminal').inner_text() == 'Касса 01'
    page.locator('#device-info button').click()
    page.locator('[data-pos-menu=back]').click()
    page.locator('[data-pos-menu=amount]').click()
    assert page.locator('#invoice-currency').inner_text()=='VLR';page.locator('[data-digit="4"]').click();page.locator('[data-digit=","]').click();page.locator('[data-digit="5"]').click();page.locator('[data-digit="0"]').click();assert page.locator('#invoice-amount').input_value()=='4,50';page.locator('#invoice-desc').fill('Оплата по счёту');page.locator('#invoice-submit').click();page.locator('#pos-result-window[open]').wait_for();assert 'Результат не подтверждён' in page.locator('#pos-result').inner_text();page.screenshot(path=str(out/'terminal-no-response-mobile.png'),full_page=True,animations='disabled');page.locator('#pos-result .vpr-close').click();assert page.locator('#invoice-retry').is_disabled();page.locator('#pos-reconnect').click();page.locator('#invoice-retry').click();page.locator('#payment-card').wait_for();assert page.locator('#capture').is_disabled();page.evaluate('authorizeFixture()');page.locator('#payment-refresh').click();page.locator('#capture').click();page.wait_for_function("document.getElementById('payment-status').textContent==='Оплачено'");assert '0,09 VLR' in page.locator('#pos-result').inner_text();page.screenshot(path=str(out/'terminal-paid-mobile.png'),full_page=True,animations='disabled');page.locator('#pos-result .vpr-print').click();page.wait_for_function('window.printed===true');page.locator('#pos-result .vpr-close').click();test_widths(page);page.screenshot(path=str(out/'terminal-mobile.png'),full_page=True);page.set_viewport_size({'width':1440,'height':1000});page.screenshot(path=str(out/'terminal-desktop.png'),full_page=True);page.locator('#copy-payment').click();assert page.evaluate('window.copied')==page.locator('#payment-id').inner_text();page.locator('#copy-checkout-link').click();assert page.evaluate('window.copied')=='https://pay.example.test/'+page.locator('#payment-id').inner_text()
    page.evaluate('pendingFixture()');page.locator('#payment-refresh').click();page.locator('#cancel-payment').click();page.wait_for_function("document.getElementById('payment-status').textContent==='Отменён'");page.locator('#pos-result .vpr-close').click();page.locator('#owner-tab').click();page.locator('#revoke-key').click();page.wait_for_function("document.getElementById('credential-state').textContent.includes('не выпущен')");page.locator('#device-tab').click();page.locator('#history-refresh').click();page.wait_for_function("document.getElementById('pos-message').textContent.includes('недействительны')");assert not errors,errors
    page.close();page=browser.new_page(viewport={'width':390,'height':844});page.on('pageerror',lambda e:errors.append(str(e)));ui=root/'apps/mobile/ui';page.set_content(source(ui/'index.html'));page.add_style_tag(content=(ui/'mobile.css').read_text());page.add_script_tag(content=mobile_fixture);page.add_script_tag(content=(ui/'mobile.js').read_text());page.locator('#username').fill('demo');page.locator('#password').fill('fake-password');page.locator('#login-button').click();page.locator('#account-view').wait_for();page.wait_for_function("document.getElementById('balance').textContent.includes('VLR')");test_widths(page);page.screenshot(path=str(out/'native-client-ui-mobile.png'),full_page=True);page.locator('#accounts').select_option('two');assert 'NVA' in page.locator('#balance').inner_text();page.locator('#refresh').click();page.wait_for_function("document.getElementById('balance').textContent.includes('NVA')");page.locator('#logout').click();page.locator('#login-view').wait_for();assert page.locator('#history').inner_text()=='';assert not errors,errors;browser.close()
print('PASS: POS key issuance/revoke, retry same UUID, capture, cancel, print marking, mobile fixture login, account switch, logout, responsive widths')
