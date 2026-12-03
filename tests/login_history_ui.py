"""Chromium tests real security markup, CSS and JS with local API fixtures."""
from pathlib import Path
import os
from datetime import datetime, timezone
from playwright.sync_api import sync_playwright, expect

web=Path(__file__).resolve().parents[1]/'apps/web'
html=(web/'bank.html').read_text().split('<section data-panel="sessions" hidden>',1)[1].split('</section>',1)[0]
html+='<form id="key-form"></form><button id="key-refresh"></button>'
fixture=r"""
const $=id=>document.getElementById(id),errors={},token='fixture',epoch=0;
const dateLabel=x=>x,err=x=>String(x),msg=(id,s='')=>$(id).textContent=s;
const row=(el,title,subtitle)=>{const n=document.createElement('div');n.textContent=title+' '+subtitle;el.append(n);};
let standaloneMini=false;
let live=Array.from({length:12},(_,i)=>({id:String(i),current:i===0,created_at:'Login '+i,expires_at:'Expiry '+i}));
const logins=Array.from({length:12},(_,i)=>({session_id:String(i),created_at:'Login '+i,kind:'login'}));
const seen=[];
async function api(path,method='GET'){
 seen.push(path);
 if(path==='/security/sessions')return {items:live,events:[],has_others:live.length>1||standaloneMini};
 if(path==='/security/sessions/revoke-others'&&method==='POST'){live=live.slice(0,1);standaloneMini=false;return {revoked:11};}
 if(path.startsWith('/security/login-history')){
  const m=path.match(/before=(\d+)/);const i=m?Number(m[1]):0;
  return {items:logins.slice(i,i+5),next_cursor:i+5<logins.length?String(i+5):null};
 }
 throw Error(path);
}
"""
with sync_playwright() as p:
 browser=p.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'),args=['--no-sandbox'])
 for width in [390,1366]:
  page=browser.new_page(viewport={'width':width,'height':800})
  errors=[];page.on('pageerror',lambda e:errors.append(str(e)))
  page.set_content(html)
  page.add_style_tag(content=(web/'style.css').read_text())
  page.add_script_tag(content=fixture)
  page.add_script_tag(content=(web/'access.js').read_text())
  page.clock.install(time=datetime.fromtimestamp(page.evaluate('Date.now()')/1000,timezone.utc))
  page.evaluate("accessView('sessions')")
  expect(page.locator('#session-list .application-item')).to_have_count(5)
  expect(page.locator('#session-list .application-item').first).to_contain_text('Текущая сессия')
  expect(page.locator('#session-events > div')).to_have_count(5)
  expect(page.locator('#login-pager [data-prev]')).to_be_disabled()
  assert page.locator('#session-refresh').count()==0
  page.evaluate("""live[0].expires_at='Updated expiry';logins[0].created_at='Updated login';""")
  page.clock.fast_forward(31_000)
  expect(page.locator('#session-list .application-item').first).to_contain_text('Updated expiry')
  expect(page.locator('#session-events > div').first).to_contain_text('Updated login')
  # Hidden tabs don't poll. Returning syncs stale lists without a manual button.
  page.evaluate("Object.defineProperty(document,'hidden',{configurable:true,value:true});document.dispatchEvent(new Event('visibilitychange'))")
  before=page.evaluate('seen.length')
  page.clock.fast_forward(31_000)
  assert page.evaluate('seen.length')==before
  page.evaluate("live[0].expires_at='Return expiry';delete document.hidden;document.dispatchEvent(new Event('visibilitychange'))")
  expect(page.locator('#session-list .application-item').first).to_contain_text('Return expiry')
  page.locator('#login-pager [data-next]').click()
  expect(page.locator('#login-pager output')).to_have_text('Страница 2')
  expect(page.locator('#session-events > div').first).to_contain_text('Login 5')
  page.locator('#login-pager [data-next]').click()
  expect(page.locator('#session-events > div')).to_have_count(2)
  expect(page.locator('#login-pager [data-next]')).to_be_disabled()
  page.locator('#login-pager [data-prev]').click()
  expect(page.locator('#login-pager output')).to_have_text('Страница 2')
  for _ in range(2): page.locator('#session-pager [data-next]').click()
  expect(page.locator('#session-list .application-item')).to_have_count(2)
  page.once('dialog',lambda d:d.accept())
  page.locator('#revoke-others').click()
  expect(page.locator('#session-list .application-item')).to_have_count(1)
  expect(page.locator('#session-list .application-item').first).to_contain_text('Текущая сессия')
  expect(page.locator('#revoke-others')).to_be_disabled()
  page.evaluate("standaloneMini=true;loadAccessView('sessions')")
  expect(page.locator('#revoke-others')).to_be_enabled()
  page.once('dialog',lambda d:d.accept())
  page.locator('#revoke-others').click()
  expect(page.locator('#revoke-others')).to_be_disabled()
  assert page.evaluate("seen.includes('/security/login-history?before=10')")
  page.evaluate("accessView('profile')")
  before=page.evaluate('seen.length')
  page.clock.fast_forward(31_000)
  assert page.evaluate('seen.length')==before
  assert not errors,errors
  page.close()
 browser.close()
print('PASS: security pagination (5 + 5 + 2) and bulk revoke at desktop/mobile widths')
