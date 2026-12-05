"""Real terminal UI assets with a read-only mocked device history."""
import os
import re
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / 'apps/web'
ORIGIN = 'https://terminal.velora.test'
PAYMENTS = [
    dict(id='11111111-1111-4111-8111-111111111111', description='Оплата фотокниги',
         status='pending', amount_minor='4250'),
    dict(id='22222222-2222-4222-8222-222222222222', description='Аренда студии',
         status='authorized', amount_minor='119000'),
]


def run(browser, mobile):
    page = browser.new_page(viewport={'width': 390 if mobile else 1280, 'height': 850},
                            is_mobile=mobile, has_touch=mobile)
    calls, errors = [], []
    page.on('pageerror', lambda error: errors.append(str(error)))

    def respond(route):
        path = urlsplit(route.request.url).path
        if not path.startswith('/api/'):
            name = 'terminal-management.html' if path == '/' else path.rsplit('/', 1)[-1]
            assert name.startswith('terminal') or name == 'interaction.css'
            mime = {'.html': 'text/html', '.css': 'text/css', '.js': 'application/javascript'}[Path(name).suffix]
            route.fulfill(content_type=mime, body=(WEB / name).read_bytes())
            return
        assert route.request.method == 'GET'
        calls.append(path)
        if path.endswith('/device/info'):
            result = {'merchant': 'Студия Форма', 'terminal': 'Онлайн-заказы', 'currency': 'SIM:VLR'}
        elif path.endswith('/device/payments'):
            result = {'items': PAYMENTS}
        else:
            result = next(payment for payment in PAYMENTS if path.endswith(payment['id']))
        route.fulfill(json=result)

    page.route(ORIGIN + '/**', respond)
    page.goto(ORIGIN)
    scene = page.locator('#device-login .pos-card-scene')
    assert scene.get_attribute('aria-hidden') == 'true'
    expect(scene.locator('.pos-scene-card')).to_have_count(4)
    assert scene.evaluate("node => getComputedStyle(node).pointerEvents") == 'none'
    assert len(set(scene.locator('.pos-scene-card').evaluate_all(
        'cards => cards.map(card => card.style.getPropertyValue("--x") || getComputedStyle(card).getPropertyValue("--x"))'
    ))) == 4
    canonical_pay = re.search(r'd="([^"]+)" fill="currentColor"/><path d="([^"]+)" fill="currentColor"',
                              (WEB/'products.js').read_text().split('function cardNetworkMark',1)[1]).groups()
    all_cards = page.locator('.pos-card-scene .pos-scene-card')
    expect(all_cards).to_have_count(12)
    assert all_cards.evaluate_all(
        '''(cards, canonical) => cards.every(card => {
            const issuer = card.querySelector('.pos-card-issuer');
            const lockup = card.querySelector('.pos-card-network');
            const paths = [...lockup.querySelectorAll('svg path')].map(path => path.getAttribute('d'));
            return issuer.textContent === 'velora.' && lockup.textContent === 'Velora Pay' &&
              paths.length === 2 && paths.every((path,index) => path === canonical[index]);
        })''', list(canonical_pay))
    assert scene.locator('.pos-scene-card').evaluate_all(
        '''cards => cards.every(card => {
            const issuer = card.querySelector('.pos-card-issuer');
            const lockup = card.querySelector('.pos-card-network');
            return issuer.offsetParent === card && issuer.offsetLeft < card.clientWidth * .12 &&
              issuer.offsetTop < card.clientHeight * .15 && lockup.offsetLeft > issuer.offsetLeft &&
              lockup.offsetTop > card.clientHeight * .6;
        })''')
    page.emulate_media(reduced_motion='reduce')
    assert scene.locator('.pos-scene-card').first.evaluate('node => getComputedStyle(node).animationName') == 'none'
    page.emulate_media(reduced_motion='no-preference')
    if directory := os.getenv('VELORA_TERMINAL_HISTORY_SHOTS'):
        path = Path(directory)
        path.mkdir(exist_ok=True, parents=True)
        for width in ([320, 390] if mobile else [1280]):
            page.set_viewport_size({'width':width,'height':850})
            assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
            if width != 320:
                page.screenshot(path=path / ('terminal-connect-' + ('mobile' if mobile else 'desktop') + '.png'),
                                animations='disabled')
    page.locator('#device-key').fill('vpos_' + '0' * 64)
    page.locator('#device-form button[type=submit]').click()
    expect(page.locator('#pos-menu')).to_be_visible()
    page.locator('#pos-menu [data-pos-menu=amount]').first.click()
    expect(page.locator('#invoice-amount')).to_be_focused()
    assert page.locator('#invoice-form .pos-scene-card').count() == 0
    if directory:
        page.screenshot(path=path / ('terminal-amount-' + ('mobile' if mobile else 'desktop') + '.png'),
                        animations='disabled')
    page.locator('#terminal-menu').click()
    page.locator('#pos-menu [data-pos-menu=history]').first.click()
    expect(page.locator('#pos-history')).to_be_focused()
    expect(page.locator('#payment-list button')).to_have_count(2)
    if directory := os.getenv('VELORA_TERMINAL_HISTORY_SHOTS'):
        path = Path(directory)
        path.mkdir(exist_ok=True, parents=True)
        page.locator('#pos-history').screenshot(path=path / ('terminal-history-' + ('mobile' if mobile else 'desktop') + '.png'))
    search = page.locator('#history-search')
    search.fill('22222222')
    expect(page.locator('#payment-list button')).to_have_count(1)
    expect(page.locator('#payment-list button')).to_contain_text('Аренда студии')
    search.fill('отсутствующий счёт')
    expect(page.locator('#payment-list [role=status]')).to_have_text('Нет платежей по этому запросу.')
    assert calls == ['/api/v1/device/info', '/api/v1/device/payments'], 'filter must be local'
    search.fill('фотокниги')
    page.locator('#payment-list button').click()
    expect(page.locator('#payment-card')).to_be_visible()
    expect(page.locator('#payment-list button')).to_have_attribute('aria-current', 'true')
    page.locator('#device-exit').click()
    expect(page.locator('#history-search')).to_have_value('')
    expect(page.locator('#payment-list button')).to_have_count(0)
    assert not errors, errors
    page.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
        for mobile in (False, True):
            run(browser, mobile)
        browser.close()
    print('PASS: terminal history focus, local filter, payment selected and device state cleared')
