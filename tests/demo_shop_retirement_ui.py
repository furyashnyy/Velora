"""Bank and Telegram Mini share the retired-demo-shop shell; exercise current assets."""
import os
from playwright.sync_api import expect, sync_playwright
from bank_header_ui import WEB, set_page

with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH'), args=['--no-sandbox'])
    for site in ('bank','mini'):
        page = browser.new_page(viewport={'width':1366 if site=='bank' else 390,'height':850})
        errors=[]
        page.on('pageerror',lambda error:errors.append(str(error)))
        set_page(page,site)
        page.evaluate("""() => {
          document.querySelector('[data-panel="sessions"]').hidden=true;
          document.querySelector('[data-panel="economy"]').hidden=false;
        }""")
        page.add_script_tag(content="""
          const $=id=>document.getElementById(id),errors={},token='fixture',epoch=0;
          const seen=[];async function api(path){seen.push(path);throw Error(path);}
          const msg=(id,text='')=>$(id).textContent=text;
        """)
        for js in ('economy.js','engagement.js','extensions.js'):
            page.add_script_tag(path=WEB / js)
        page.evaluate("""async () => {
          resetEconomy();resetEngagement();resetExtensions();
          await loadEconomyView('shop');
          await loadEngagementView('loyalty');
          await loadExtensionView('protection');
          if(seen.length)throw Error(seen.join(','));
        }""")
        expect(page.locator('[data-panel="economy"] [data-go="jobs"]')).to_be_visible()
        expect(page.locator('[data-panel="economy"] [data-go="fx"]')).to_be_visible()
        expect(page.locator('[data-go="shop"],[data-panel="shop"],[data-go="loyalty"],[data-panel="loyalty"],[data-go="protection"],[data-panel="protection"]')).to_have_count(0)
        assert not errors,errors
        page.close()
    admin=(WEB/'mini-admin.js').read_text()
    assert 'catalogPanels.store' not in admin and 'catalogPanels.protection' not in admin
    browser.close()
print('PASS: no retired shop, rewards or protection screens/network calls in Bank and Mini; active economy remains')
