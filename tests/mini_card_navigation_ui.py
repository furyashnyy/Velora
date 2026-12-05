"""Mini bank in Chromium with a disposable server and a simulated Telegram session handoff."""
import os
import re
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import uuid
from urllib.request import urlopen

from playwright.sync_api import expect, sync_playwright

import smoke

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.environ.get('VELORA_BIN', ROOT / 'target/debug/velora-server')).resolve()


def capture(page, label):
    if directory := os.environ.get('VELORA_MINI_CARD_SHOTS'):
        path = Path(directory)
        path.mkdir(exist_ok=True, parents=True)
        page.screenshot(path=path / (label + '.png'))


def inspect(browser, origin, token, card_id, mobile):
    label = 'mobile' if mobile else 'desktop'
    page = browser.new_page(viewport={'width': 390 if mobile else 1280, 'height': 844 if mobile else 800},
                            is_mobile=mobile, has_touch=mobile, locale='ru-RU')
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    page.route('https://telegram.org/js/telegram-web-app.js',
               lambda route: route.fulfill(content_type='application/javascript',
                   body="window.Telegram={WebApp:{initData:'user=%7B%22id%22%3A123%7D',ready(){},expand(){}}}"))
    page.add_init_script("""localStorage.setItem('velora-lang','ru');
        sessionStorage.setItem('velora.mini.session.123',JSON.stringify({token:'vmini_'+'a'.repeat(64),deadline:Date.now()+900000}));""")
    page.route('**/api/v1/mini/bank-session', lambda route: route.fulfill(json={'token': token}))
    page.goto(origin + '/mini/bank')
    expect(page.locator('body.mini-bank #velora-preloader')).to_have_class(re.compile('is-done'))
    expect(page.locator('#dashboard')).to_be_visible()
    assert page.evaluate("getComputedStyle(document.body).scrollbarWidth") == 'none'
    indicator = page.locator('.bank-scroll-indicator')
    if mobile:
        expect(indicator).to_be_hidden()
    else:
        expect(indicator).to_be_visible()
    capture(page, 'mini-home-' + label)
    assert page.evaluate("""() => {
      document.body.scrollTop=128;
      const scrolls=document.body.scrollTop>0 && window.scrollY===0;
      document.body.scrollTop=0; return scrolls;
    }""")
    page.locator('.nav[data-view=cards]:visible').first.click()
    cards = page.locator('.card-tile')
    expect(cards).to_have_count(2)
    tile = page.locator('.card-tile[data-card-id="' + card_id + '"]')
    # Use the rightmost position regardless of SQL's symmetric same-time ID order.
    if tile.evaluate('(el)=>el===el.parentElement.firstElementChild'):
        tile = cards.last
        card_id = tile.get_attribute('data-card-id')
    page.evaluate("document.getElementById('card-list').scrollTo({left:9999,behavior:'instant'})")
    rail = page.locator('#card-list')
    page.wait_for_function("document.getElementById('card-list').scrollLeft>0")
    rail_offset = rail.evaluate('el=>el.scrollLeft')
    order = cards.evaluate_all('(tiles)=>tiles.map(t=>t.dataset.cardId)')
    capture(page, 'mini-cards-' + label)
    pending = []
    page.route('**/api/v1/cards/' + card_id, lambda route: pending.append(route))
    tile.click()
    page.wait_for_function("document.body.dataset.view==='card-detail'")
    expect(page.locator('#card-detail-card .card-face-front')).to_be_visible()
    expect(page.locator('#card-detail-card .card-face-toggle')).to_be_disabled()
    assert 'Загрузка' not in page.locator('#card-detail-card').inner_text()
    if os.environ.get('VELORA_MINI_CARD_SHOTS'):
        capture(page, 'mini-card-opening-' + label)
    assert pending
    pending.pop().continue_()
    expect(page.locator('#card-detail-card .card-face-toggle')).to_be_enabled()
    page.locator('#card-detail-card').evaluate('el=>Promise.all(el.getAnimations().map(a=>a.finished))')
    capture(page, 'mini-card-detail-' + label)
    page.go_back()
    expect(tile).to_be_focused()
    assert abs(rail.evaluate('el=>el.scrollLeft') - rail_offset) < 1
    assert cards.evaluate_all('(tiles)=>tiles.map(t=>t.dataset.cardId)') == order
    assert not tile.locator('.card-preview').evaluate('el=>el.getAnimations().some(a=>a.effect.getKeyframes().some(k=>k.transform))')
    page.emulate_media(reduced_motion='reduce')
    tile.click()
    expect(page.locator('#card-detail-card')).to_be_visible()
    assert page.locator('#card-detail-card').evaluate('e=>e.getAnimations().length===0')
    pending.pop().continue_()
    page.locator('#card-detail-back').click()
    expect(tile).to_be_focused()
    assert not errors, errors
    page.close()


def main():
    with tempfile.TemporaryDirectory(prefix='velora-mini-') as tmp, socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        host = f'127.0.0.1:{sock.getsockname()[1]}'
        sock.close()
        origin = 'http://' + host
        env = dict(PATH=os.environ['PATH'], APP_ENV='development', APP_BIND=host,
                   SQLITE_PATH=str(Path(tmp) / 'test.db'), ALLOWED_HOSTS=host + ',bank.example.test',
                   TELEGRAM_MINI_ORIGIN='https://bank.example.test', TELEGRAM_BOT_TOKEN='1:' + 'x' * 32)
        subprocess.run([BINARY, '--init'], cwd=tmp, env=env, check=True)
        with subprocess.Popen([BINARY], cwd=tmp, env=env, stdout=subprocess.DEVNULL) as server:
            try:
                for _ in range(100):
                    try:
                        with urlopen(origin + '/healthz', timeout=.3):
                            break
                    except OSError:
                        time.sleep(.05)
                smoke.BASE = origin
                token, _, _ = smoke.make()
                card = smoke.receive_card(token)
                smoke.ok('/cards',{'design':'midnight','network':'velora','currency':'SIM:VLR','bank':'velora'},
                         token,str(uuid.uuid4()))
                with sync_playwright() as pw:
                    browser = pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH'), args=['--no-sandbox'])
                    for mobile in (False, True):
                        inspect(browser, origin, token, card['id'], mobile)
                    browser.close()
            finally:
                server.terminate()
    print('PASS: Mini bank internal scrolling, cached selected card, back navigation and reduced motion')


if __name__ == '__main__':
    main()
