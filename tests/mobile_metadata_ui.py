#!/usr/bin/env python3
"""Actual local HTML/JS with fake Tauri responses; no native build."""
import os,re,json
from pathlib import Path
from playwright.sync_api import sync_playwright
root=Path(__file__).resolve().parents[1];ui=root/'apps/mobile/ui';out=root/'docs/screenshots'
A='a1111111-1111-4111-8111-111111111111';B='b2222222-2222-4222-8222-222222222222';J='c3333333-3333-4333-8333-333333333333';T='e5555555-5555-4555-8555-555555555555';NOW='2026-11-29T15:00:00Z'
FIXTURE=f'const A={json.dumps(A)},B={json.dumps(B)},J={json.dumps(J)},T={json.dumps(T)},NOW={json.dumps(NOW)};'+'''
let data={contacts:[],templates:[],budgets:[]};let calls=[];let signed=false;let attempts=0;
const acct={id:A,bank:'velora',currency:'SIM:VLR',balance_minor:'124000'},posting={id:J,account_id:A,bank:'velora',currency:'SIM:VLR',type:'transfer',amount_minor:'-5800',created_at:NOW};
window.__TAURI__={core:{invoke:async(n,a={})=>{if(n==='configured')return true;if(n==='login'){signed=true;return;}if(!signed)throw 'unauthorized';if(n==='snapshot')return {me:{username:'demo',accounts:[acct]},history:{items:[posting]}};if(n==='personal_view'){if(a.view==='history')return {items:[posting],next_cursor:J+':'+A};return {...data,month:'2026-11'};}if(n==='history_page'){if(a.cursor!==J+':'+A)throw 'invalid_report_cursor';return {items:[{...posting,id:T,type:'grant',amount_minor:'100000'}],next_cursor:null};}if(n==='personal_metadata'){calls.push(a);switch(a.action){case 'contact_set':data.contacts=[{account_id:a.reference,label:a.label}];break;case 'contact_delete':data.contacts=[];break;case 'template_set':data.templates=[{id:T,recipient:a.recipient,label:a.label,amount_minor:a.amountMinor}];break;case 'template_delete':data.templates=[];break;case 'budget_set':data.budgets=[{id:T,label:a.label,currency:a.currency,event_type:a.eventType,limit_minor:a.amountMinor,used_minor:'100'}];break;case 'budget_delete':data.budgets=[];break;default:throw 'invalid_action';}return {ok:true};}if(n==='prepare_transfer')return {source:A,recipient:B,label:'Контакт',amount_minor:'1200'};if(n==='confirm_transfer'){attempts++;if(attempts===1)throw 'Нет связи с сервером';if(attempts===2)throw 'insufficient_funds';return {id:T,status:'settled'};}if(n==='logout'){signed=false;return;}throw Error(n);}}};window.metaCalls=()=>calls;
'''
with sync_playwright() as pw:
    browser=pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox']);p=browser.new_page(viewport={'width':390,'height':844});p.set_default_timeout(5000);errors=[];p.on('pageerror',lambda e:errors.append(str(e)));p.on('dialog',lambda d:d.accept());p.set_content(re.sub(r'<script[^>]+src=[^>]+></script>|<link[^>]+rel="stylesheet"[^>]+>','',(ui/'index.html').read_text()));p.add_style_tag(content=(ui/'mobile.css').read_text());p.add_script_tag(content=FIXTURE);p.add_script_tag(content=(ui/'mobile.js').read_text());p.locator('#username').fill('demo');p.locator('#password').fill('fixture');p.locator('#login-button').click();p.wait_for_function("document.getElementById('balance').textContent.includes('VLR')")
    def nav(v):p.locator('[data-mobile-view='+v+']').click();p.wait_for_function('(v)=>document.querySelector(`[data-mobile-view=${v}]`).getAttribute("aria-current")==="page"',arg=v)
    def wait_text(t):p.wait_for_function('(t)=>document.getElementById("mobile-extra-items").textContent.includes(t)',arg=t)
    def save():p.locator('#mobile-meta-form .primary').click()
    for v in ['contacts','templates','budgets']:
        nav(v);p.locator('#mobile-meta-new').click();p.locator('#mobile-meta-label').fill('Первая запись')
        if v!='budgets':p.locator('#mobile-meta-recipient').fill(B)
        if v!='contacts':p.locator('#mobile-meta-amount').fill('12.34')
        save();wait_text('Первая запись');p.locator('#mobile-extra-items').get_by_role('button',name='Изменить').click();p.locator('#mobile-meta-label').fill('Вторая запись <script>')
        if v=='contacts':assert p.locator('#mobile-meta-recipient').is_disabled()
        if v=='budgets':assert p.locator('#mobile-meta-currency').is_disabled()
        save();wait_text('Вторая запись <script>');assert p.locator('#mobile-extra-items script').count()==0
        for w in [320,360,390,768,1366]:p.set_viewport_size({'width':w,'height':844});assert p.evaluate('document.documentElement.scrollWidth<=innerWidth'),w
        p.set_viewport_size({'width':390,'height':844});p.screenshot(path=str(out/f'native-{v}-edit-fixture.png'),full_page=True);p.locator('#mobile-extra-items').get_by_role('button',name='Удалить').click();wait_text('Нет данных')
    assert len(p.evaluate('metaCalls()'))==9
    nav('history');p.locator('#mobile-history-more').wait_for();p.locator('#mobile-history-more').click();wait_text('grant');assert p.locator('#mobile-history-more').is_hidden()
    nav('transfer');p.locator('#mobile-transfer-recipient').fill(B);p.locator('#mobile-transfer-amount').fill('12');p.locator('#mobile-transfer-form .primary').click();p.locator('#mobile-transfer-confirm').wait_for();p.locator('#mobile-transfer-send').click();p.locator('#mobile-transfer-warning').wait_for();p.locator('#mobile-transfer-send').click();p.wait_for_function("document.getElementById('message').textContent.includes('Недостаточно средств')");assert p.locator('#mobile-transfer-warning').is_visible() and p.locator('#mobile-transfer-cancel').is_disabled();p.locator('#mobile-transfer-send').click();p.wait_for_function("document.getElementById('message').textContent.includes('Перевод проведён')");assert not errors,errors;browser.close()
print('PASS: Tauri UI fixture CRUD contacts/templates/budgets, pagination, uncertain transfer retry guard, 5 widths')
