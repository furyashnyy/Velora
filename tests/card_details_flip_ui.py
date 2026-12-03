"""Card face/reveal on real bank assets with synthetic FictiPAN fixtures only."""
import os
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / 'apps/web'
SECTION = (WEB / 'bank.html').read_text().split('<section data-panel="card-detail" hidden>', 1)[1]
SECTION = SECTION.split('</section>', 1)[0]
PAN = '00000 0000 0000 1201'


def snapshot(page, name, selector='.vc-detail-visual'):
    if directory := os.getenv('VELORA_CARD_FLIP_SHOTS'):
        path = Path(directory)
        path.mkdir(exist_ok=True, parents=True)
        page.locator(selector).screenshot(path=path / (name + '.png'), animations='disabled')


def fixture(browser, width, mini, reduced, fake_clock=False):
    page = browser.new_page(viewport={'width': width, 'height': 820}, has_touch=mini,
                            is_mobile=mini, reduced_motion='reduce' if reduced else 'no-preference')
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    if fake_clock:
        page.clock.install()
    mode = 'mini-bank' if mini else ''
    page.set_content(f"""<!doctype html><meta name="viewport" content="width=device-width, initial-scale=1">
      <body class="bank dark {mode}" data-view="card-detail">
      <main id="dashboard"><section data-panel="card-detail">{SECTION}</section></main>
      <div hidden><div id="card-list"></div><select id="move-direction"></select><select id="move-company"></select>
      <form id="company-move-form"></form><form id="bank-form"></form></div>""")
    page.add_style_tag(path=WEB / 'interaction.css')
    page.add_style_tag(path=WEB / 'style.css')
    page.add_script_tag(content="""const $=id=>document.getElementById(id);
      const errors={},epoch=1,currentAccountUsername='fixture.owner';
      globalThis.syntheticCard = {
        id:'fixture-card',identifier:'FIXTURE VIRTUAL CARD',version:1,
        design:'azure',status:'active',network:'velora',currency:'SIM:VLR',
        bank:'velora',bank_name:'Velora Bank', number:'00000000000001201',
        expires_at:'2029-12-01'
      };
      globalThis.revealCalls=0;globalThis.challengeCalls=0;globalThis.delayReveal=false;globalThis.finishReveal=null;
      globalThis.mode='password';globalThis.wrongProof=false;
      const api=async (path,method,body)=>{
        if(path==='/cards/fixture-card/reveal/challenge'){
          if(method!=='POST'||JSON.stringify(body)!=='{}')throw Error('wrong challenge request');
          challengeCalls++;
          return {challenge_id:'00000000-0000-4000-8000-000000000001',method:mode,expires_in:300};
        }
        if(path==='/cards/fixture-card/reveal'){
          if(method!=='POST'||body.challenge_id!=='00000000-0000-4000-8000-000000000001'
             ||body.credential!==(mode==='password'?'fixture-password':'129459'))throw Error('wrong reveal request');
          revealCalls++;
          if(wrongProof)throw Error(mode==='totp'?'mfa_invalid':'password_incorrect');
          return delayReveal?new Promise(resolve=>{finishReveal=resolve;}):{cvv:'073'};
        }
        return {card:syntheticCard,history:[]};
      };
      const msg=()=>{},show=()=>{};""")
    page.add_script_tag(path=WEB / 'products.js')
    page.evaluate("""() => {
      activeCardId='fixture-card';
      cardsCache=[{...syntheticCard,number:undefined,last_four:'1201'}];
      return loadCardDetail();
    }""")
    return page, errors



def begin_code(page, mode='password'):
    page.get_by_role('button', name='Показать CVV', exact=True).click()
    dialog = page.get_by_role('dialog', name='Показать CVV')
    expect(dialog).to_be_visible()
    field = dialog.locator('input')
    expect(field).to_be_focused()
    assert field.get_attribute('type') == ('password' if mode == 'password' else 'text')
    assert field.get_attribute('autocomplete') == ('current-password' if mode == 'password' else 'one-time-code')
    return dialog, field


def submit_code(page, mode='password'):
    dialog, field = begin_code(page, mode)
    field.fill('fixture-password' if mode == 'password' else '129459')
    dialog.get_by_role('button', name='Подтвердить').click()
    return dialog, field

def verify(browser, width, mini, reduced):
    page, errors = fixture(browser, width, mini, reduced)
    stage = page.locator('#card-detail-card')
    inner = stage.locator('.card-single-side')
    reveal = page.locator('#card-detail-reveal')
    front = stage.locator('.card-face-front')
    reverse = stage.locator('.card-detail-reverse')
    tag = f'{width}px-' + ('mini' if mini else 'web')
    expect(reveal).to_be_enabled()
    expect(reveal).to_have_attribute('aria-expanded', 'false')
    expect(front).to_be_visible()
    expect(reverse).to_have_count(0)
    assert PAN not in stage.inner_text()
    assert PAN not in stage.inner_html()
    assert '073' not in stage.inner_html()
    assert page.evaluate('revealCalls') == 0
    expected = inner.bounding_box()
    if not mini:
        stage.get_by_role("button", name="Показать реквизиты карты").hover()
        expect(front).to_be_visible()
        assert page.evaluate('revealCalls') == 0
        assert inner.evaluate("el=>getComputedStyle(el).filter") == 'none'
        assert inner.evaluate("el=>getComputedStyle(el).transformStyle") == 'flat'
        snapshot(page, tag + '-front-hover')
    toggle = stage.get_by_role('button', name='Показать реквизиты карты')
    if mini:
        toggle.tap()
    else:
        toggle.focus()
        page.keyboard.press('Enter')
        expect(reveal).to_be_focused()
    expect(front).to_have_count(0)
    expect(reverse).to_be_visible()
    expect(reveal).to_have_attribute('aria-expanded','true')
    expect(reverse.get_by_text(PAN)).to_be_visible()
    expect(reverse.locator('.card-reverse-code strong')).to_have_text('•••')
    assert '073' not in stage.inner_html()
    assert page.evaluate('[challengeCalls,revealCalls]') == [0,0]
    assert reverse.evaluate("el=>getComputedStyle(el).transform") == 'none'
    assert reverse.evaluate("el=>getComputedStyle(el).backfaceVisibility") == 'visible'
    animations = reverse.evaluate('(el) => el.getAnimations().length')
    if reduced:
        assert not animations
    if not mini:
        reverse.hover()
        expect(reverse).to_be_visible()
        assert inner.evaluate("el=>getComputedStyle(el).filter") == 'none'
    assert abs(inner.bounding_box()['height'] - expected['height']) < 1
    assert stage.locator('.card-single-face').count() == 1
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    snapshot(page, tag + '-back')
    dialog, _ = submit_code(page)
    expect(dialog).to_have_count(0)
    expect(reverse.locator('.card-reverse-code strong')).to_have_text('073')
    assert page.evaluate('[challengeCalls,revealCalls]') == [1,1]
    snapshot(page, tag + '-cvv-visible')
    reverse.get_by_role('button', name='Скрыть CVV').click()
    expect(reverse.locator('.card-reverse-code strong')).to_have_text('•••')
    assert '073' not in stage.inner_html()
    if mini:
        reveal.tap()
    else:
        reverse.get_by_role('button', name='Копировать: Номер карты').focus()
        page.keyboard.press('Escape')
        expect(reveal).to_be_focused()
    expect(reveal).to_have_attribute('aria-expanded','false')
    expect(reverse).to_have_count(0)
    assert PAN not in stage.inner_html()
    assert '073' not in stage.inner_html()
    expect(front).to_be_visible()
    reveal.click()
    expect(reverse).to_be_visible()
    page.evaluate('closeCardDetails()')
    expect(front).to_be_visible()
    expect(reverse).to_have_count(0)
    assert PAN not in stage.inner_html() and '073' not in stage.inner_html() and not errors, errors
    page.close()


def secret_lifetime(browser):
    p, errors = fixture(browser, 390, True, True, fake_clock=True)
    reveal = p.locator('#card-detail-reveal')
    stage = p.locator('#card-detail-card')
    p.evaluate("mode='totp';wrongProof=true")
    reveal.click()
    dialog, field = submit_code(p, 'totp')
    expect(dialog.get_by_text('Код не подошёл.', exact=False)).to_be_visible()
    expect(field).to_have_value('')
    expect(stage.locator('.card-reverse-code strong')).to_have_text('•••')
    p.evaluate('wrongProof=false')
    field.fill('129459')
    dialog.get_by_role('button', name='Подтвердить').click()
    expect(stage.locator('.card-reverse-code strong')).to_have_text('073')
    p.clock.fast_forward(20_001)
    expect(stage.locator('.card-reverse-code strong')).to_have_text('•••')
    assert '073' not in stage.inner_html()
    p.clock.fast_forward(10_000)
    expect(stage.locator('.card-face-front')).to_be_visible()
    assert PAN not in stage.inner_html()

    p.evaluate("delayReveal=true;mode='email'")
    reveal.click()
    dialog, _ = submit_code(p, 'email')
    expect(dialog.get_by_text('Код отправлен на подтверждённую почту.')).to_be_visible()
    expect(stage.locator('.card-reverse-code strong')).to_have_text('•••')
    p.keyboard.press('Escape')
    expect(dialog).to_have_count(0)
    p.evaluate("finishReveal({cvv:'073'})")
    expect(stage.locator('.card-reverse-code strong')).to_have_text('•••')
    assert '073' not in stage.inner_html()
    reveal.click()

    p.evaluate("delayReveal=false;mode='password'")
    reveal.click()
    dialog, _ = submit_code(p)
    expect(stage.locator('.card-reverse-code strong')).to_have_text('073')
    p.evaluate("window.dispatchEvent(new Event('blur'))")
    expect(stage.locator('.card-reverse-code strong')).to_have_text('•••')
    dialog, _ = begin_code(p)
    snapshot(p, '390px-mini-cvv-verification', '.card-cvv-dialog')
    p.evaluate("syntheticCard.status='frozen';loadCardDetail()")
    expect(dialog).to_have_count(0)
    reveal.click()
    expect(stage.locator('.card-reverse-code strong')).to_have_text('Недоступен')
    assert p.evaluate('[challengeCalls,revealCalls]') == [4,4]  # frozen never requested
    p.evaluate("window.dispatchEvent(new PageTransitionEvent('pagehide'))")
    expect(stage.locator('.card-face-front')).to_be_visible()
    assert PAN not in stage.inner_html() and '073' not in stage.inner_html() and not errors, errors
    p.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
        for width, mini, reduced in ((1280, False, False), (390, True, False), (320, True, True)):
            verify(browser, width, mini, reduced)
        secret_lifetime(browser)
        browser.close()
    print('PASS: desktop hover, keyboard/touch reveal, masked defaults, no mirrored or duplicate face, reduced motion and concealment')
