"""Bank search/filters and card continuity with real HTTP/SQLite and browser rendering."""
import os
from pathlib import Path
import socket
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.request import urlopen
from uuid import uuid4

from playwright.sync_api import expect, sync_playwright
import smoke


ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(os.getenv('VELORA_BIN', ROOT / 'target/debug/velora-server')).resolve()


def capture(page, label):
    if directory := os.getenv('VELORA_BANK_SEARCH_SHOTS'):
        path = Path(directory)
        path.mkdir(exist_ok=True, parents=True)
        page.screenshot(path=path / (label + '.png'), animations='disabled')


def run(browser, origin, sender, card_id, mobile):
    context = browser.new_context(viewport={'width': 390 if mobile else 1280, 'height': 850},
                                  locale='ru-RU', is_mobile=mobile, has_touch=mobile)
    context.add_cookies([{'name': '__Host-velora_session', 'value': sender,
                          'url': 'https://' + origin.removeprefix('http://') + '/',
                          'httpOnly': True, 'secure': True, 'sameSite': 'Lax'}])
    page = context.new_page()
    page.add_init_script("localStorage.setItem('velora-lang','ru')")
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    page.goto(origin + '/bank')
    expect(page.locator('#dashboard')).to_be_visible(timeout=15_000)
    expect(page.locator('#recent .row')).to_have_count(2)
    expect(page.locator('.va-scene')).to_be_hidden()
    home = page.locator('.vx-home-stage')
    if not mobile:
        assert home.evaluate('el => getComputedStyle(el).display') == 'grid'
        feed = page.locator('.vx-home-feed')
        assert len(feed.evaluate("el => getComputedStyle(el).gridTemplateColumns.split(' ')")) == 2
    capture(page, 'bank-home-' + ('mobile' if mobile else 'desktop'))
    if not mobile:
        page.locator('#search').fill('нет такой операции')
        expect(page.locator('#recent [role=status]')).to_be_visible()
        page.locator('#recent button').click()
        expect(page.locator('#search')).to_be_focused()
        expect(page.locator('#recent .row')).to_have_count(2)

    page.locator('.nav[data-view=history]').click()
    expect(page.locator('.nav[data-view=history]')).to_have_attribute('aria-current', 'page')
    search = page.locator('#history-search')
    capture(page, 'bank-history-' + ('mobile' if mobile else 'desktop'))
    search.fill('325.80')
    expect(page.locator('#history .row')).to_have_count(1)
    page.locator('[data-history-filter=in]').click()
    expect(page.locator('#history [role=status]')).to_be_visible()
    capture(page, 'history-no-results-' + ('mobile' if mobile else 'desktop'))
    page.locator('#history button').click()
    expect(page.locator('[data-history-filter=all]')).to_have_attribute('aria-pressed', 'true')
    expect(page.locator('#history .row')).to_have_count(2)
    expect(search).to_be_focused()

    page.locator('.nav[data-view=payments]').click()
    expect(page.locator('.nav[data-view=payments]')).to_have_attribute('aria-current', 'page')
    if not mobile:
        transfer = page.locator('.vpay-transfer').bounding_box()
        services = page.locator('.vpay-services').bounding_box()
        assert transfer['x'] + transfer['width'] < services['x']
    capture(page, 'bank-payments-' + ('mobile' if mobile else 'desktop'))
    search = page.locator('#payments-search')
    search.fill('нет такого способа')
    expect(page.locator('#payments-search-empty')).to_be_visible()
    expect(page.locator('#transfer-form')).to_be_visible()
    capture(page, 'payments-no-results-' + ('mobile' if mobile else 'desktop'))
    search.fill('шаблоны')
    expect(page.locator('#payments-search-empty')).to_be_hidden()
    expect(page.locator('.vpay-services .vpay-service:visible')).to_have_count(1)

    page.locator('.nav[data-view=cards]').click()
    tile = page.locator('[data-card-id="' + card_id + '"]')
    expect(tile).to_be_visible()
    pending = []
    page.route('**/api/v1/cards/' + card_id, lambda route: pending.append(route))
    tile.click()
    expect(page.locator('#card-detail-card .card-face-front')).to_be_visible()
    expect(page.locator('#card-detail-card .card-face-toggle')).to_be_disabled()
    assert pending
    pending.pop().continue_()
    expect(page.locator('#card-detail-card .card-face-toggle')).to_be_enabled()
    capture(page, 'bank-card-detail-' + ('mobile' if mobile else 'desktop'))
    page.go_back()
    expect(tile).to_be_focused()
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    assert not errors, errors
    context.close()


def main():
    with TemporaryDirectory(prefix='velora-bank-search-') as tmp, socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        authority = f'127.0.0.1:{sock.getsockname()[1]}'
        sock.close()
        origin = 'http://' + authority
        env = dict(PATH=os.environ['PATH'], APP_ENV='development', APP_BIND=authority,
                   SQLITE_PATH=str(Path(tmp) / 'test.db'), ALLOWED_HOSTS=authority)
        subprocess.run([BINARY, '--init'], cwd=tmp, env=env, check=True)
        with subprocess.Popen([BINARY], cwd=tmp, env=env, stdout=subprocess.DEVNULL) as server:
            try:
                for _ in range(100):
                    try:
                        with urlopen(origin + '/healthz', timeout=.3):
                            break
                    except OSError:
                        time.sleep(.05)
                else:
                    raise RuntimeError('development server did not start')
                smoke.BASE = origin
                sender, source, _ = smoke.make()
                recipient, _, _ = smoke.make()
                card = smoke.receive_card(sender)
                for design in ('midnight', 'lilac'):
                    smoke.ok('/cards', {'design': design, 'network': 'velora',
                                       'currency': 'SIM:VLR', 'bank': 'velora'},
                             sender, str(uuid4()))
                smoke.send_to_card(sender, source['id'], recipient, 32_580)
                with sync_playwright() as pw:
                    browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
                    for mobile in (False, True):
                        run(browser, origin, sender, card['id'], mobile)
                    browser.close()
            finally:
                server.terminate()
    print('PASS: bank search, reset with returned focus, service empty state and cached card details')


if __name__ == '__main__':
    main()
