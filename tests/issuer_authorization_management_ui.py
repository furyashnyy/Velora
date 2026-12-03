"""Owner-only issuer authorization management, scope, optimistic save, and conflict."""
import os
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / 'apps/web'
SECTION = '<section>' + (WEB / 'bank.html').read_text().split(
    '<section data-panel="management" hidden>', 1)[1].split('</section>', 1)[0] + '</section>'


def run(browser, width):
    p = browser.new_page(viewport={'width': width, 'height': 850})
    errors = []
    p.on('pageerror', lambda error: errors.append(str(error)))
    p.set_content('<meta name="viewport" content="width=device-width, initial-scale=1"><body class="bank dark">' + SECTION + '</body>')
    p.add_style_tag(path=WEB / 'style.css')
    p.add_script_tag(content="""
      const $=id=>document.getElementById(id), errors={};
      const err=error=>error.message, msg=(id,text='',error=false)=>{
        $(id).textContent=text;$(id).classList.toggle('error',error);
      };
      const element=(tag,text,klass)=>Object.assign(document.createElement(tag),{textContent:text??'',className:klass||''});
      const row=()=>{},action=()=>document.createElement('button'),mutate=async()=>false;
      let epoch=1,token='fixture',calls=[],delayBank=null,finishRead=null;
      let config={enabled:true,hold_seconds:900,version:0};
      async function api(path,method='GET',body){
        calls.push([path,method,body]);
        if(path==='/managed-banks')return {invitations:[],items:[
          {id:'fjord',name:'Фьорд Банк',role:'owner'},
          {id:'novara',name:'Новара',role:'analyst'},
          {id:'snow',name:'Снежный Банк',role:'owner'}
        ]};
        const [, , bank, op]=path.split('/');
        if(!op)return {name:bank,role:bank==='novara'?'analyst':'owner',capital_registry:null,
          licenses:[],report:null,staff:null,drafts:null,events:null};
        if(op!=='card-authorization'||bank==='novara')throw Error('forbidden');
        if(method==='POST'){
          if(body.version!==config.version)throw Object.assign(Error('state_changed'),{status:409});
          config={...body, version:config.version+1};
          return {...config};
        }
        if(bank===delayBank)return new Promise(resolve=>{finishRead=resolve;});
        return {...config};
      }
    """)
    p.add_script_tag(path=WEB / 'management.js')
    p.evaluate("loadManagementView('management')")
    panel = p.locator('#manage-issuer-authorization')
    option = p.locator('#manage-issuer-enabled')
    minutes = p.locator('#manage-issuer-minutes')
    save = p.locator('#manage-issuer-save')
    reload = p.locator('#manage-issuer-reload')
    expect(panel).to_be_visible()
    expect(option).to_be_checked()
    expect(minutes).to_have_value('15')
    expect(save).to_be_disabled()
    if directory := os.getenv('VELORA_ISSUER_UI_SHOTS'):
        path = Path(directory)
        path.mkdir(parents=True, exist_ok=True)
        panel.screenshot(path=path / f'{width}-issuer-owner.png', animations='disabled')
    assert p.evaluate('document.documentElement.scrollWidth <= innerWidth')
    minutes.fill('61')
    expect(save).to_be_disabled()
    minutes.fill('1.5')
    expect(save).to_be_disabled()
    minutes.fill('20')
    option.uncheck()
    save.click()
    expect(p.locator('#manage-issuer-message')).to_have_text('Настройки авторизации сохранены.')
    assert p.evaluate("calls.find(c=>c[1]==='POST')") == [
        '/managed-banks/fjord/card-authorization', 'POST', {'enabled':False,'hold_seconds':1200,'version':0}
    ]
    p.evaluate('config={enabled:true,hold_seconds:1800,version:2}')
    minutes.fill('21')
    save.click()
    expect(p.locator('#manage-issuer-message')).to_contain_text('уже изменились')
    expect(save).to_be_disabled()
    expect(minutes).to_have_value('21') # do not silently override or resend
    reload.click()
    expect(minutes).to_have_value('30')
    expect(option).to_be_checked()
    expect(save).to_be_disabled()
    current = p.locator('#manage-bank')
    p.evaluate("delayBank='snow'")
    current.select_option('snow')
    p.wait_for_function('finishRead !== null')
    current.select_option('novara')
    expect(panel).to_be_hidden()
    p.evaluate("finishRead({enabled:true,hold_seconds:900,version:0})")
    expect(panel).to_be_hidden()
    assert not p.evaluate("calls.some(c=>c[0]==='/managed-banks/novara/card-authorization')")
    assert not errors, errors
    p.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
        for width in (320,390,1280):
            run(browser,width)
        browser.close()
    print('PASS: owner-only authorization settings, defaults, bounds, stale-write recovery and bank change')
