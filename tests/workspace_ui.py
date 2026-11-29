#!/usr/bin/env python3
"""Browser integration of actual web/mobile assets with mock HTTP/Tauri responses. No real money/DB."""
import json,os,re
from pathlib import Path
from urllib.parse import urlparse
from playwright.sync_api import sync_playwright
root=Path(__file__).resolve().parents[1];web=root/'apps/web';ui=root/'apps/mobile/ui';out=root/'docs/screenshots'
A='a1111111-1111-4111-8111-111111111111';B='b2222222-2222-4222-8222-222222222222';J='c3333333-3333-4333-8333-333333333333';R='d4444444-4444-4444-8444-444444444444';T='e5555555-5555-4555-8555-555555555555';F='f6666666-6666-4666-8666-666666666666';NOW='2026-11-29T13:57:00Z'
account={'id':A,'bank':'velora','currency':'SIM:VLR','balance_minor':'124000'}
posting={'id':J,'account_id':A,'bank':'velora','currency':'SIM:VLR','type':'transfer','amount_minor':'-5800','created_at':NOW}
receipt={'journal_id':J,'account_id':A,'bank':'velora','currency':'SIM:VLR','event_type':'transfer','amount_minor':'-5800','created_at':NOW,'simulation':True,'document_type':'posting_receipt'}
request={'id':R,'outgoing':False,'counterpart':'luma_player','amount_minor':'1200','note':'Обед <script>','status':'pending','expires_at':'2026-12-06T13:57:00Z','created_at':NOW,'currency':'SIM:VLR','simulation':True}
markets=[{'id':m,'active':True,'base':'SIM:'+m[:3],'quote':'SIM:VLR'} for m in ['NVA-VLR','ELN-VLR']]
book={'market':'NVA-VLR','as_of':NOW,'bids':[{'price':'195','lots':'10'}],'asks':[{'price':'205','lots':'12'}],'trades':[]}
state={'templates':[],'watchlist':[],'writes':0,'deny':False,'request':request.copy(),'mini':{'configured':True,'linked':True,'enabled':False,'active_sessions':0,'events':[]}}
def handle(path,body):
    p=urlparse(path).path.removeprefix('/api/v1');b=json.loads(body) if body else {};status=200;data={}
    if p=='/auth/login':data={'token':'fixture'}
    elif p=='/auth/logout':data={'ok':True}
    elif p=='/me':data={'username':'demo','accounts':[account]}
    elif p=='/history':data={'items':[posting]}
    elif p=='/catalog':data={'currencies':[],'institutions':[]}
    elif p=='/companies':data={'items':[]}
    elif p=='/companies/quote':data={'fee_minor':'50000','capital_minor':'200000','total_minor':'250000','version':1}
    elif p=='/notifications':data={'items':[],'unread':0}
    elif p=='/telegram':data={'enabled':True,'linked_id':'123456','pending':False}
    elif p=='/telegram/mini':
        data=state['mini']
        if b.get('action')=='enable':
            if b.get('password')!='fixture_password_123':return [403,{'error':'password_incorrect'}]
            data.update(enabled=True,active_sessions=2,events=[{'kind':'enabled','created_at':NOW}])
        elif b.get('action')=='revoke':data.update(active_sessions=0,events=[{'kind':'revoked','created_at':NOW}])
        elif b.get('action')=='disable':data.update(enabled=False,active_sessions=0,events=[{'kind':'disabled','created_at':NOW}])
    elif p=='/workspace':data={k:state[k] for k in ['templates','watchlist']}
    elif p=='/workspace/template_set':state['templates']=[{'id':T,'label':b['label'],'recipient':b['recipient'],'amount_minor':b['amount_minor']}];data={'id':T}
    elif p=='/workspace/template_delete':state['templates']=[];data={'ok':True}
    elif p=='/workspace/watch_add':state['watchlist']=sorted(set(state['watchlist']+[b['market']]));data={'ok':True}
    elif p=='/workspace/watch_remove':state['watchlist']=[m for m in state['watchlist'] if m!=b['market']];data={'ok':True}
    elif p=='/planning/recipient/'+B:data={'account_id':B,'currency':'SIM:VLR','bank':'velora','label':'Контакт'}
    elif p=='/transfers':state['writes']+=1;data={'id':T,'status':'settled'}
    elif p=='/reports/history':data={'items':[posting],'next_cursor':None}
    elif p=='/reports/summary':data={'totals':[],'categories':[],'daily':[]}
    elif p=='/receipts/'+J+'/'+A:data=receipt
    elif p=='/fx/markets':data={'items':markets,'reference':'Симуляция'}
    elif p=='/fx/orders' or p=='/fx/benchmarks':data={'items':[]}
    elif p.startswith('/fx/markets/') and p.endswith('/candles'):data={'items':[]}
    elif p.startswith('/fx/markets/'):data={**book,'market':p.rsplit('/',1)[1]}
    elif p=='/extensions':data={'terms':{'premium_bps':1000,'coverage_bps':8000,'cap_minor':'10000','days':30},'eligible':[],'policies':[],'regulator':False,'products':[],'recalls':[],'companies':[],'distributions':[],'requests':[state['request']]}
    elif p=='/requests/'+R:
        if state['deny']:status=404;data={'error':'workspace_not_found'}
        else:data=state['request']
    elif p=='/extensions/decline':state['request']['status']='declined';data={'ok':True};state['writes']+=1
    else:status=404;data={'error':'fixture_missing'}
    return [status,data]
def widths(p):
    for w in [320,360,390,768,1366]:
        p.set_viewport_size({'width':w,'height':844});assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'),w
    p.set_viewport_size({'width':390,'height':844})
def login(p):
    p.locator('#username').fill('demo');p.locator('#password').fill('fixture_password_123');p.locator('#auth-submit').click();p.wait_for_function("document.getElementById('balance').textContent.includes('VLR')")
def source(path):return re.sub(r'<script[^>]+src=[^>]+></script>|<link[^>]+rel="stylesheet"[^>]+>','',path.read_text())
MOBILE_FIXTURE='''
const A=__A__,B=__B__,J=__J__,F=__F__,T=__T__,account=__ACCOUNT__,posting=__POSTING__,receipt=__RECEIPT__,request=__REQUEST__,markets=__MARKETS__,book=__BOOK__;
let signed=false,draft=null,attempts=0,settled=0,failFirst=true,card='active',unread=true,watch=[],other=true;
window.__TAURI__={core:{invoke:async(n,a)=>{if(n==='configured')return true;if(n==='login'){signed=true;return;}if(n==='logout'){signed=false;draft=null;return;}if(!signed)throw 'unauthorized';
if(n==='snapshot')return {me:{username:'demo',accounts:[account]},history:{items:[posting]}};
if(n==='personal_view'){switch(a.view){case 'contacts':return {contacts:[{label:'Личный контакт',account_id:B}]};case 'templates':return {templates:[{label:'Обед',recipient:B,amount_minor:'1200'}]};case 'history':return {items:[posting]};case 'requests':return {requests:[request]};case 'markets':return {items:markets};case 'watchlist':return {watchlist:watch};case 'orders':return {items:[{market:'NVA-VLR',side:'buy',status:'open',lots:'5',remaining:'3',price:'195'}]};case 'sessions':return {items:[{id:A,current:true,expires_at:request.expires_at},...(other?[{id:B,current:false,expires_at:request.expires_at}]:[])],events:[]};case 'notifications':return {unread:unread?1:0,items:[{event_id:'event:1',kind:'transfer',currency:'SIM:VLR',created_at:posting.created_at,amount_minor:'1200',read:!unread}]};case 'cards':return {items:[{id:F,design:'azure',status:card,version:1,expires_at:request.expires_at}]};}}
if(n==='prepare_transfer'){if(draft)throw 'draft_exists';if(a.source!==A||a.recipient!==B||a.amountMinor!=='1200')throw 'invalid_amount';draft={...a,key:'fixture-key'};return {source:A,recipient:B,amount_minor:'1200',label:'Личный контакт'};}
if(n==='confirm_transfer'){if(!draft)throw 'draft_missing';attempts++;if(failFirst){failFirst=false;settled++;throw 'Нет связи с сервером';}draft=null;return {id:T,status:'settled'};}
if(n==='cancel_transfer'){if(attempts)throw 'transfer_result_unknown';draft=null;return;}
if(n==='personal_action'){switch(a.action){case 'notification_read':unread=false;break;case 'freeze_card':card='frozen';break;case 'unfreeze_card':card='active';break;case 'watch_add':watch=[a.reference];break;case 'watch_remove':watch=[];break;case 'revoke_session':other=false;break;default:throw 'invalid_action';}return {ok:true};}
if(n==='market_book')return {...book,market:a.market};if(n==='receipt')return receipt;throw Error('unexpected invoke '+n);}}};window.mobileCounts=()=>[attempts,settled];window.expire=()=>signed=false;
'''
for k,v in {'A':A,'B':B,'J':J,'F':F,'T':T,'ACCOUNT':account,'POSTING':posting,'RECEIPT':receipt,'REQUEST':request,'MARKETS':markets,'BOOK':book}.items():MOBILE_FIXTURE=MOBILE_FIXTURE.replace('__'+k+'__',json.dumps(v,ensure_ascii=False))
with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox']);ctx=browser.new_context(viewport={'width':390,'height':844},accept_downloads=True);p=ctx.new_page();p.set_default_timeout(6000);errors=[];p.on('pageerror',lambda e:errors.append(str(e)));p.on('dialog',lambda d:d.accept());p.set_content(source(web/'bank.html'));p.add_style_tag(content=(web/'style.css').read_text());p.expose_function('workspaceFixture',handle);p.add_script_tag(content="window.fetch=async(path,o={})=>{const [status,data]=await workspaceFixture(path,o.body||null);return new Response(JSON.stringify(data),{status,headers:{'Content-Type':'application/json'}});};if(!crypto.randomUUID)Object.defineProperty(crypto,'randomUUID',{value:()=> 'e5555555-5555-4555-8555-555555555555'});");
    for js in re.findall(r'<script defer src="/assets/([^"/]+)"></script>',(web/'bank.html').read_text()):p.add_script_tag(content=(web/js).read_text())
    login(p)
    p.locator('[data-view=payments]').click();p.locator('[data-go=templates]').click();p.wait_for_function("document.getElementById('template-items').textContent.includes('пока нет')")
    p.locator('#template-label').fill('Кофе <script>');p.locator('#template-recipient').fill(B);p.locator('#template-amount').fill('4.50');p.locator('#template-form .primary').click();p.wait_for_function("document.getElementById('template-items').textContent.includes('Кофе <script>')");assert p.locator('#template-items script').count()==0
    p.locator('#template-items').get_by_role('button',name='Изменить').click();p.locator('#template-label').fill('Обед');p.locator('#template-amount').fill('12');p.locator('#template-form .primary').click();p.wait_for_function("document.getElementById('template-items').textContent.includes('Обед')")
    widths(p);p.evaluate('scrollTo(0,0)');p.screenshot(path=str(out/'templates-mobile-light.png'),full_page=True);p.locator('#theme').click();widths(p);p.screenshot(path=str(out/'templates-mobile-dark.png'),full_page=True);p.locator('#theme').click();p.set_viewport_size({'width':1366,'height':900});p.screenshot(path=str(out/'templates-desktop.png'),full_page=True)
    p.locator('#template-items').get_by_role('button',name='Использовать').click();assert p.locator('#recipient').input_value()==B and p.locator('#sum').input_value()=='12.00' and state['writes']==0;p.locator('#review').click();p.locator('#confirm-box').wait_for();assert state['writes']==0;p.locator('#cancel').click()
    p.locator('[data-go=templates]').click();p.locator('#template-items').get_by_role('button',name='Удалить').click();p.wait_for_function("document.getElementById('template-items').textContent.includes('пока нет')")
    p.evaluate("show('fx')");p.locator('#fx-market').select_option('NVA-VLR');p.locator('#watch-toggle').click();p.wait_for_function("document.getElementById('watch-items').textContent.includes('NVA-VLR')");p.locator('#fx-market').select_option('ELN-VLR');p.locator('#watch-items').get_by_role('button',name='Открыть').click();assert p.locator('#fx-market').input_value()=='NVA-VLR';p.locator('#watch-items').get_by_role('button',name='Убрать').click();p.wait_for_function("document.getElementById('watch-items').textContent.includes('Нет избранных')")
    p.evaluate("show('reports')");p.locator('#report-items').get_by_role('button',name='Квитанция').click();p.locator('#receipt-detail').wait_for();assert J in p.locator('#receipt-fields').inner_text();p.set_viewport_size({'width':390,'height':844});widths(p);p.screenshot(path=str(out/'receipt-mobile.png'),full_page=True)
    with p.expect_download() as downloaded:p.locator('#receipt-download').click()
    assert json.loads(Path(downloaded.value.path()).read_text())['journal_id']==J;p.locator('#receipt-close').click();assert p.locator('#receipt-detail').is_hidden()
    p.evaluate("show('requests')");p.locator('#request-incoming').get_by_role('button',name='Ссылка на запрос').wait_for();p.evaluate(f"location.hash='request={R}'");p.wait_for_function("document.getElementById('linked-request-info').textContent.includes('luma_player')");assert p.locator('#linked-request-info script').count()==0 and state['writes']==0 and p.url=='about:blank';widths(p);p.screenshot(path=str(out/'linked-request-mobile.png'),full_page=True);p.locator('#linked-request-actions').get_by_role('button',name='Отклонить').click();p.locator('#linked-request').wait_for(state='hidden');assert state['request']['status']=='declined' and state['writes']==1
    p.evaluate("show('telegram')");p.wait_for_function("document.getElementById('telegram-state').textContent.includes('123456')");p.locator('#mini-settings-refresh').click();p.locator('#mini-consent-form').wait_for();p.locator('#mini-password').fill('wrong');p.locator('#mini-consent-form .primary').click();p.wait_for_function("document.getElementById('mini-settings-message').textContent.includes('неверен')");assert p.locator('#mini-password').input_value()=='';p.locator('#mini-password').fill('fixture_password_123');p.locator('#mini-consent-form .primary').click();p.locator('#mini-revoke').wait_for();assert state['mini']['enabled'];p.locator('#mini-revoke').click();p.wait_for_function("document.getElementById('mini-settings-status').textContent.includes('сессий: 0')");assert state['mini']['enabled'];widths(p);p.screenshot(path=str(out/'mini-consent-web-fixture.png'),full_page=True);p.locator('#mini-disable').click();p.locator('#mini-consent-form').wait_for();assert not state['mini']['enabled'];p.evaluate("show('requests')");p.locator('#request-incoming').wait_for()
    state['deny']=True;p.evaluate(f"location.hash='request={R}'");p.wait_for_function("document.getElementById('linked-request-info').textContent.includes('недоступна')");assert p.locator('#linked-request-actions button').count()==0;p.locator('[data-view=profile]').click();p.locator('#logout').click();p.locator('#auth').wait_for();assert p.locator('#receipt-fields').inner_text()=='' and p.locator('#linked-request-info').inner_text()=='';assert not errors,errors
    p.close();ctx.close();p=browser.new_page(viewport={'width':390,'height':844});p.set_default_timeout(5000);p.on('pageerror',lambda e:errors.append(str(e)));p.on('dialog',lambda d:d.accept());p.set_content(source(ui/'index.html'));p.add_style_tag(content=(ui/'mobile.css').read_text());p.add_script_tag(content=MOBILE_FIXTURE);p.add_script_tag(content=(ui/'mobile.js').read_text());p.locator('#username').fill('demo');p.locator('#password').fill('fixture');p.locator('#login-button').click();p.wait_for_function("document.getElementById('balance').textContent.includes('VLR')")
    def nav(view):p.locator('[data-mobile-view='+view+']').click();p.wait_for_function('(v)=>document.querySelector(`[data-mobile-view=${v}]`).getAttribute("aria-current")==="page"',arg=view)
    nav('contacts');p.get_by_role('button',name='Перевести',exact=True).last.click();assert p.locator('#mobile-transfer-recipient').input_value()==B
    nav('templates');p.get_by_role('button',name='Использовать').click();assert p.locator('#mobile-transfer-amount').input_value()=='12.00';p.locator('#mobile-transfer-form .primary').click();p.locator('#mobile-transfer-confirm').wait_for();assert p.evaluate('mobileCounts()')==[0,0];p.locator('#mobile-transfer-cancel').click();p.locator('#mobile-transfer-form').wait_for();nav('templates');p.get_by_role('button',name='Использовать').click();p.locator('#mobile-transfer-form .primary').click();p.locator('#mobile-transfer-confirm').wait_for();widths(p);p.screenshot(path=str(out/'native-transfer-confirm-fixture.png'),full_page=True);p.locator('#mobile-transfer-send').click();p.locator('#mobile-transfer-warning').wait_for();assert p.locator('#mobile-transfer-cancel').is_disabled() and p.evaluate('mobileCounts()')==[1,1];p.locator('#mobile-transfer-send').click();p.wait_for_function("document.getElementById('message').textContent.includes('Перевод проведён')");assert p.evaluate('mobileCounts()')==[2,1]
    nav('history');p.get_by_role('button',name='Квитанция').click();p.locator('#mobile-detail').wait_for();assert J in p.locator('#mobile-detail-fields').inner_text();nav('requests');p.wait_for_function("document.getElementById('mobile-extra-items').textContent.includes('luma_player')")
    nav('markets');p.get_by_role('button',name='Стакан').first.click();p.locator('#mobile-detail').wait_for();assert '1,95' in p.locator('#mobile-detail-fields').inner_text();p.get_by_role('button',name='В избранное').first.click();nav('watchlist');p.get_by_role('button',name='Убрать').click();p.wait_for_function("document.getElementById('mobile-extra-items').textContent.includes('Нет данных')")
    nav('orders');p.wait_for_function("document.getElementById('mobile-extra-items').textContent.includes('исполнено 2 из 5')");nav('sessions');p.get_by_role('button',name='Завершить').click();p.wait_for_function("!document.getElementById('mobile-extra-items').textContent.includes('Другая сессия')")
    nav('notifications');p.get_by_role('button',name='Прочитано',exact=True).click();p.wait_for_function("!document.getElementById('mobile-extra-items').textContent.includes('Прочитано')");nav('cards');p.get_by_role('button',name='Заморозить').click();p.get_by_role('button',name='Разморозить').wait_for();p.get_by_role('button',name='Разморозить').click();p.get_by_role('button',name='Заморозить').wait_for();p.locator('#mobile-theme').click();widths(p);p.screenshot(path=str(out/'native-card-action-dark-fixture.png'),full_page=True);p.evaluate('expire()');p.locator('#refresh').click();p.locator('#login-view').wait_for();assert not errors,errors;browser.close()
print('PASS: web templates, safe prefill, watchlist, receipt download, request fragment and authorization fixture, mobile preview/cancel/retry, views/actions, 5 widths and themes')
