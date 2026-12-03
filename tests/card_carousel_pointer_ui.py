"""Chromium pointer/input checks for the real bank carousel and masked fixture cards."""
from pathlib import Path
import os

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / 'apps' / 'web'
SECTION = (WEB / 'bank.html').read_text().split('<section data-panel="cards" hidden>', 1)[1]
SECTION = SECTION.split('</section>', 1)[0]


def capture(page, label):
    if directory := os.getenv('VELORA_CARD_DRAG_SHOTS'):
        path = Path(directory)
        path.mkdir(exist_ok=True, parents=True)
        page.screenshot(path=path / (label + '.png'))


def fixture(browser, mobile=False, rtl=False, reduced=False, width=None):
    page = browser.new_page(viewport={'width': width or (390 if mobile else 1280), 'height': 850},
                            has_touch=mobile, is_mobile=mobile, device_scale_factor=1,
                            reduced_motion='reduce' if reduced else 'no-preference')
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    direction = 'rtl' if rtl else 'ltr'
    page.set_content(f"""<!doctype html><html dir="{direction}"><head>
      <meta name="viewport" content="width=device-width, initial-scale=1"></head>
      <body class="bank dark" data-view="cards"><section>{SECTION}</section><output id="opened"></output>
      <div hidden><select id="move-direction"></select><select id="move-company"></select>
      <form id="company-move-form"></form><form id="bank-form"></form></div></body></html>""")
    page.add_style_tag(path=WEB / 'style.css')
    page.add_script_tag(content="""const $=id=>document.getElementById(id);
      const errors={},epoch=1;
      const msg=()=>{};let currentAccountUsername='anna.preview';
      const transferAccounts=[{id:'account-2',bank:'orbit',bank_name:'Орбита Банк',currency:'SIM:VLR'}];
      const cards=['azure','midnight','lilac'].map((design,i)=>({design,id:'card-'+(i+1),
        account_id:'account-'+(i+1),bank:['velora','orbit','unknown'][i],bank_name:i===0?'Velora Bank':'',
        last_four:'120'+(i+1),status:'active',network:'velora',currency:'SIM:VLR',
        expires_at:'2029-12-01'}));
      let fixtureCount=3;
      const api=async path=>({items:cards.slice(0,fixtureCount)});
      const show=()=>$('opened').textContent=activeCardId;""")
    page.add_script_tag(path=WEB / 'products.js')
    assert not errors, errors
    page.evaluate('loadCards()')
    expect(page.locator('.card-tile')).to_have_count(3)
    return page, errors


def desktop(browser):
    page, errors = fixture(browser)
    rail = page.locator('#card-list')
    first = rail.locator('.card-tile').first
    item = first.bounding_box()
    count = page.locator('#card-count')
    assert first.evaluate("el=>getComputedStyle(el).cursor") == 'grab'
    capture(page, 'cards-desktop-before')
    y, x = item['y'] + item['height'] / 2, item['x'] + item['width'] * .83
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x - item['width'] * .66, y, steps=8)
    expect(rail).to_have_class('card-grid vx-card-list has-multiple-cards is-card-dragging')
    assert rail.evaluate('el => el.scrollLeft') > item['width'] / 2
    assert rail.evaluate('el => getComputedStyle(el).scrollSnapType') == 'none'
    assert rail.evaluate('el => el.hasPointerCapture(1)')
    capture(page, 'cards-desktop-drag')
    page.mouse.up()
    expect(count).to_have_text('2 / 3')
    page.wait_for_function("""() => Math.abs(document.querySelectorAll('.card-tile')[1]
      .getBoundingClientRect().left-document.querySelector('#card-list')
      .getBoundingClientRect().left)<2""")
    assert not page.locator('#opened').inner_text()
    second = rail.locator('.card-tile').nth(1)
    capture(page, 'cards-desktop-snapped')
    box = second.bounding_box()
    page.mouse.move(box['x'] + 100, y)
    page.mouse.down()
    page.mouse.move(box['x'] + 104, y)
    page.mouse.up()
    expect(page.locator('#opened')).to_have_text('card-2')
    second.focus()
    page.keyboard.press('ArrowRight')
    expect(count).to_have_text('3 / 3')
    expect(rail.locator('.card-tile').last).to_be_focused()
    page.keyboard.press('Enter')
    expect(page.locator('#opened')).to_have_text('card-3')
    rail.focus()
    page.keyboard.press('Home')
    expect(count).to_have_text('1 / 3')
    expect(page.get_by_role('button', name='Предыдущая карта')).to_have_attribute('aria-disabled', 'true')
    page.get_by_role('button', name='Следующая карта').click()
    expect(count).to_have_text('2 / 3')
    assert not errors, errors
    page.close()


def alternate_inputs(browser):
    rtl, errors = fixture(browser, rtl=True, reduced=True)
    rtl.locator('#card-list').focus()
    rtl.keyboard.press('ArrowLeft')
    expect(rtl.locator('#card-count')).to_have_text('2 / 3')
    assert rtl.locator('#card-list').evaluate('el => el.scrollLeft') < 0
    rtl.get_by_role('button', name='Карта 3', exact=True).click()
    expect(rtl.locator('#card-count')).to_have_text('3 / 3')
    rtl.evaluate('fixtureCount=1; loadCards()')
    expect(rtl.locator('#card-pager')).to_be_hidden()
    assert not errors, errors
    rtl.close()

    mobile, errors = fixture(browser, mobile=True)
    expect(mobile.locator('.vc-drag-hint')).to_be_hidden()
    mobile.set_viewport_size({'width': 320, 'height': 720})
    assert mobile.evaluate('document.documentElement.scrollWidth <= innerWidth')
    mobile.set_viewport_size({'width': 390, 'height': 850})
    session = mobile.context.new_cdp_session(mobile)
    box = mobile.locator('.card-tile').first.bounding_box()
    x, y = box['x'] + box['width'] * .84, box['y'] + box['height'] / 2
    session.send('Input.dispatchTouchEvent', {'type': 'touchStart', 'touchPoints': [{'x': x, 'y': y}]})
    for step in range(1, 13):
        session.send('Input.dispatchTouchEvent', {'type': 'touchMove',
                     'touchPoints': [{'x': x - step * box['width'] * .06, 'y': y}]})
    session.send('Input.dispatchTouchEvent', {'type': 'touchEnd', 'touchPoints': []})
    expect(mobile.locator('#card-count')).to_have_text('2 / 3')
    assert 'is-card-dragging' not in mobile.locator('#card-list').get_attribute('class')
    mobile.locator('.card-tile').nth(1).tap()
    expect(mobile.locator('#opened')).to_have_text('card-2')
    capture(mobile, 'cards-mobile-touch')
    assert not errors, errors
    mobile.close()


def artwork(browser):
    for width in (320, 390, 1280):
        page, errors = fixture(browser, mobile=width < 700, reduced=True, width=width)
        faces = page.locator('#card-list .velcard-face')
        expect(faces.locator('.card-issuer')).to_have_text(['Velora Bank', 'Орбита Банк', 'Эмитент не указан'])
        expect(faces.locator('.card-network-mark strong')).to_have_text(['Velora Pay'] * 3)
        expect(faces.locator('.card-holder')).to_have_text(['anna.preview'] * 3)
        expect(faces.locator('.card-simulation-mark')).to_have_text(['SIMULATION ONLY'] * 3)
        reference = faces.first.bounding_box()
        for i in range(3):
            page.evaluate('(index)=>{scrollToCard(cardTiles()[index]);return new Promise(r=>requestAnimationFrame(r));}', i)
            face = faces.nth(i)
            dims = face.bounding_box()
            assert abs(dims['width'] / dims['height'] - 1.586) < .02, (width, dims)
            assert abs(dims['width'] - reference['width']) < 1 and abs(dims['height'] - reference['height']) < 1, (width, i, reference, dims)
            holder = face.locator('.card-holder').bounding_box()
            expiry = face.locator('.card-expiry').bounding_box()
            network = face.locator('.card-network-mark').bounding_box()
            assert holder['x'] + holder['width'] <= expiry['x'] < network['x'], (width, holder, expiry, network)
            assert network['x'] + network['width'] <= dims['x'] + dims['width']
            if width != 390 or i == 0:
                capture(page, f'velcard-{width}px-finish-{i+1}')
        page.evaluate("""() => {
          const sample=element('section',undefined,'vc-screen');
          const detail=element('div',undefined,'vc-detail-visual');
          const stage=element('div',undefined,'vx-card-stage');stage.id='card-detail-card';
          stage.append(flipCard(cards[0]));detail.append(stage);sample.append(detail);
          document.querySelector('#card-list').closest('section').hidden=true;
          document.body.append(sample);
        }""")
        dims = page.locator('#card-detail-card .velcard-face').bounding_box()
        assert abs(dims['width'] - reference['width']) <= 1 and abs(dims['height'] - reference['height']) <= 1, (width, reference, dims)
        if width == 320:
            page.evaluate("""() => {
              const sample=document.querySelector('#card-list').closest('section');
              sample.hidden=false;currentAccountUsername='a.very.long.preview.cardholder';
              cards[0]={...cards[0],bank_name:'Длинное официальное название финансовой организации'};
              return loadCards();
            }""")
            expect(faces.first.locator('.card-issuer')).to_have_attribute('title','Длинное официальное название финансовой организации')
            expect(faces.first.locator('.card-holder')).to_have_attribute('title','a.very.long.preview.cardholder')
            expect(page.locator('.card-tile').first).to_have_attribute('aria-label',
                'Открыть карту ···· 1201 · Длинное официальное название финансовой организации · VLR')
            assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
        assert not errors, errors
        page.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
        desktop(browser)
        alternate_inputs(browser)
        artwork(browser)
        browser.close()
    print('PASS: desktop carousel drag, click threshold, keyboard, RTL, reduced motion and native mobile swipe')
