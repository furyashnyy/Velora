"""Fine-pointer bank scrollbar is visual only; mobile and scroll containers are unchanged."""
import os

from playwright.sync_api import expect, sync_playwright
from bank_header_ui import WEB, set_page


# Run the actual external asset's scrollbar bootstrap, while the imported fixture
# controls signed-in markup without creating bank sessions or loading real data.
BANK_JS = (WEB / 'bank.js').read_text()
BOOTSTRAP = BANK_JS[BANK_JS.index('function installBankScrollIndicator()'):]


def verify(browser, site, width, touch):
    page = browser.new_page(viewport={'width':width,'height':850}, has_touch=touch, is_mobile=touch, reduced_motion='reduce')
    page.set_default_timeout(5000)
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    set_page(page, site)
    page.evaluate("""() => {
      const spacer=document.createElement('div');
      spacer.id='scroll-fixture-spacer';
      spacer.style.height='1400px';
      document.querySelector('#dashboard [data-panel=sessions]').append(spacer);
      const edge=document.createElement('button');
      edge.type='button';edge.id='edge-fixture';
      edge.style.cssText='position:fixed;right:0;top:0;width:12px;height:90px;z-index:30';
      edge.onclick=()=>{window.edgeClicks=(window.edgeClicks||0)+1;};
      document.body.append(edge);
    }""")
    port = 'document.body' if site=='mini' else 'document.scrollingElement'
    before = page.evaluate(f"getComputedStyle({port}).scrollbarWidth")
    page.add_script_tag(content='const $=id=>document.getElementById(id);\n'+BOOTSTRAP)
    indicator = page.locator('.bank-scroll-indicator')
    thumb = indicator.locator('rect')
    expect(indicator).to_have_attribute('aria-hidden','true')
    expect(indicator).to_have_attribute('focusable','false')
    if touch:
        expect(indicator).to_be_hidden()
        assert page.evaluate(f"getComputedStyle({port}).scrollbarWidth") == before
        page.evaluate(f'{port}.scrollTop=300')
        page.wait_for_function(f'{port}.scrollTop>0')
    else:
        expect(indicator).to_be_visible()
        expect(thumb).to_have_attribute('visibility','visible')
        assert page.evaluate(f"getComputedStyle({port}).scrollbarWidth") == 'none'
        assert page.evaluate(f"{port}.clientWidth===innerWidth&&document.documentElement.scrollWidth<=innerWidth")
        bounds = indicator.bounding_box()
        assert abs(bounds['x'] + bounds['width'] - (width - 2)) < 1 and bounds['width'] == 2
        assert indicator.evaluate('el=>getComputedStyle(el).pointerEvents') == 'none'
        page.mouse.click(width-3,20)
        assert page.evaluate('window.edgeClicks') == 1
        assert float(thumb.get_attribute('y')) == 0
        page.mouse.move(width//2,250)
        page.mouse.wheel(0,450)
        page.wait_for_function("parseFloat(document.querySelector('.bank-scroll-indicator rect').getAttribute('y'))>0")
        assert page.evaluate(f'{port}.scrollTop') > 0
        # Existing keyboard scrolling does not depend on the thumb either.
        page.locator("#scroll-fixture-spacer").evaluate("el=>{el.tabIndex=-1;el.focus({preventScroll:true});}")
        before_key = page.evaluate(f'{port}.scrollTop')
        page.keyboard.press('PageDown')
        page.wait_for_function(f'y=>{port}.scrollTop>y', arg=before_key)
        page.evaluate(f'{port}.scrollTop={port}.scrollHeight')
        page.wait_for_function("""() => {
          const bar=document.querySelector('.bank-scroll-indicator');
          const rect=bar.querySelector('rect');
          return Math.abs(parseFloat(rect.getAttribute('y'))+parseFloat(rect.getAttribute('height'))-bar.clientHeight)<1;
        }""")
        if width > 700:
            assert page.locator('header.top').bounding_box()['y'] == 0
        page.evaluate("""() => {
          const spacer=document.getElementById('scroll-fixture-spacer');
          Array.from(spacer.parentElement.children).forEach(node=>{if(node!==spacer)node.hidden=true;});
          spacer.style.height='100px';
        }""")
        expect(thumb).to_have_attribute('visibility','hidden')
        page.evaluate("document.getElementById('scroll-fixture-spacer').style.height='1100px'")
        expect(thumb).to_have_attribute('visibility','visible')
        page.evaluate("""() => {
          document.getElementById('dashboard').hidden=true;
        }""")
        expect(indicator).to_be_hidden()
        assert page.evaluate(f"getComputedStyle({port}).scrollbarWidth") == before
    assert not errors, errors
    page.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'),
                                     args=['--no-sandbox','--disable-features=OverlayScrollbar'],
                                     ignore_default_args=['--hide-scrollbars'])
        for site in ('bank','mini'):
            for width,touch in ((2048,False),(390,False),(390,True)):
                verify(browser,site,width,touch)
        browser.close()
    print('PASS: no desktop gutter or pointer capture, native scroll works, phone/auth unchanged')
