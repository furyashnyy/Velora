"""Desktop /bank and /mini/bank header shell with real CSS and synthetic page state."""
import os
from pathlib import Path
import re

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / 'apps/web'
BANK = re.sub(r'<script\b[^>]*>.*?</script>', '', (WEB / 'bank.html').read_text(), flags=re.S)
LAYERS = ('interaction.css', 'style.css', 'auth-ui.css')


def set_page(page, site):
    # mini::bank_page uses this bank HTML with the extra mini-bank body class.
    page.set_content(BANK)
    for css in LAYERS:
        page.add_style_tag(path=WEB / css)
    page.evaluate("""(site) => {
      document.body.classList.add('dark','va-ready','va-signed-visible');
      if(site==='mini')document.body.classList.add('mini-bank');
      document.body.dataset.view='sessions';
      document.getElementById('auth').hidden=true;
      document.getElementById('velora-preloader').classList.add('is-done');
      document.getElementById('dashboard').hidden=false;
      document.querySelector('[data-panel="overview"]').hidden=true;
      document.querySelector('[data-panel="sessions"]').hidden=false;
      document.getElementById('mfa-state').textContent='Двухфакторная защита включена';
      document.querySelector('.nav[data-view="profile"]')?.classList.add('active');
    }""", site)


def verify(browser, site, width):
    mobile = width < 701
    page = browser.new_page(viewport={'width': width, 'height': 1005},
                            is_mobile=mobile, has_touch=mobile, reduced_motion='reduce')
    set_page(page, site)
    header = page.locator('body > header.top')
    dashboard = page.locator('#dashboard')
    expect(dashboard).to_be_visible()
    end = page.locator('#theme')
    if mobile:
        expect(header).to_be_hidden()
        expect(page.locator('[data-panel="sessions"] h2').first).to_be_visible()
        expect(page.locator('.layout aside nav')).to_be_visible()
        assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
        page.evaluate("""() => {
          document.getElementById('dashboard').hidden=true;
          document.body.classList.add('va-auth-visible');
          if(!document.body.classList.contains('mini-bank'))document.getElementById('auth').hidden=false;
          else {
            const gate=document.createElement('section');
            gate.id='mini-bank-gate';gate.className='mini-bank-gate';gate.textContent='Demo gate';
            document.body.append(gate);
          }
        }""")
        assert header.locator('.brand').bounding_box()['x'] == 14
        if site == 'bank':
            expect(page.locator('#auth .rev-actions')).to_be_visible()
            expect(page.locator('#auth button[data-auth-go="login"]').first).to_be_visible()
        else:
            expect(page.locator('#mini-bank-gate')).to_be_visible()
            expect(page.locator('#auth')).to_be_hidden()
    else:
        expect(header).to_be_visible()
        dimensions = header.evaluate("""el => {
          const r=el.getBoundingClientRect(), brand=el.querySelector('.brand').getBoundingClientRect();
          const theme=el.querySelector('#theme').getBoundingClientRect(), inner=el.querySelector('.bank-top-inner');
          return {left:r.left,right:r.right,width:r.width,available:el.parentElement.clientWidth,
            brandLeft:brand.left,themeRight:theme.right,innerWidth:inner.getBoundingClientRect().width,
            innerPadding:parseFloat(getComputedStyle(inner).paddingLeft)};
        }""")
        expected_left = max(0,(dimensions['available'] - 1280) / 2) + 28
        assert abs(dimensions['left']) < 1, (site,width,dimensions)
        assert abs(dimensions['width'] - dimensions['available']) < 1, (site,width,dimensions)
        assert abs(dimensions['brandLeft'] - expected_left) < 1, (site,width,dimensions,expected_left)
        assert abs(dimensions['right'] - dimensions['themeRight'] - expected_left) < 1, (site,width,dimensions,expected_left)
        brand = header.locator('.brand')
        assert header.evaluate("""el => {
          const r=el.getBoundingClientRect(), y=r.top+r.height/2;
          return ['sticky'].includes(getComputedStyle(el).position)
            && getComputedStyle(el).borderBottomWidth === '1px'
            && document.elementFromPoint(r.left+2,y)?.closest('.top')===el
            && document.elementFromPoint(r.right-2,y)?.closest('.top')===el;
        }""")
        assert brand.get_attribute('href') == '/'
        brand.focus()
        page.keyboard.press('Tab')
        expect(page.locator('#lang-toggle')).to_be_focused()
        page.keyboard.press('Tab')
        expect(end).to_be_focused()
        assert end.evaluate("el=>el.matches(':focus-visible')")
        if width == 2048 and (directory := os.getenv('VELORA_BANK_HEADER_SHOTS')):
            end.blur()
            path = Path(directory)
            path.mkdir(parents=True, exist_ok=True)
            page.screenshot(path=path / f'{site}-2048-security.png', animations='disabled')
        if width == 2048:
            for view in ('overview','cards','history','payments','management'):
                page.evaluate("""view => {
                  document.body.dataset.view=view;
                  document.querySelectorAll('#dashboard section[data-panel]').forEach(node=>{
                    node.hidden=node.dataset.panel!==view;
                  });
                }""", view)
                expect(header).to_be_visible()
                assert header.evaluate("""el=>{
                  const rect=el.getBoundingClientRect();
                  return rect.left===0&&Math.abs(rect.width-el.parentElement.clientWidth)<1;
                }"""),(site,view)
            assert page.evaluate("""site=>{
              const spacer=document.createElement('div');
              spacer.style.height='1300px';
              document.body.append(spacer);
              const port=site==='mini'?document.body:document.scrollingElement;
              port.scrollTop=250;
              const top=document.querySelector('header.top').getBoundingClientRect().top;
              return port.scrollTop>0&&Math.abs(top)<1;
            }""",site)
        # Check the old max width and ordinary controls remain on the hidden-dashboard gate.
        page.evaluate("""() => {
          document.getElementById('dashboard').hidden=true;
          delete document.body.dataset.view;
        }""")
        assert header.evaluate("el=>getComputedStyle(el).maxWidth") == '1280px'
        assert abs(header.locator('.brand').bounding_box()['x'] - expected_left) < 1
    page.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
        for site in ('bank','mini'):
            for width in (390,1280,1920,2048,2560):
                verify(browser,site,width)
        browser.close()
    print('PASS: shared banking header spans desktop widths; controls, keyboard and mobile layout preserved')
