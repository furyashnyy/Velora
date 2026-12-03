"""Bank and Mini App currency symbols with shared production assets and disposable fixtures."""
import os
from pathlib import Path
from urllib.parse import urlsplit
from uuid import UUID

from playwright.sync_api import expect, sync_playwright

WEB = Path(__file__).resolve().parents[1] / 'apps/web'
ORIGIN = 'http://localhost:8765'
TOKEN = 'b' * 64
NAMES = {'VLR': 'Велора', 'NVA': 'Назар', 'ELN': 'Элион', 'XYZ': 'Новая валюта'}
AMOUNTS = ('48290030', '47522', '551009', '4999')
ACCOUNTS = [
    {'id': str(UUID(int=i + 1)), 'bank': 'velora', 'currency': 'SIM:' + code, 'balance_minor': AMOUNTS[i],
     'reserved_minor': '1200' if code == 'VLR' else '0'}
    for i, code in enumerate(NAMES)
]
ME = {'username': 'demo', 'accounts': ACCOUNTS}
CATALOG = {
    'currencies': [{'code': 'SIM:' + code, 'name': name} for code, name in NAMES.items()],
    'institutions': [{'id': 'velora', 'name': 'Velora Bank', 'kind': 'commercial_bank', 'currency': 'SIM:VLR'}],
}


def exercise(browser, mini):
    filename = 'mini-390' if mini else 'bank-1366'
    submits = []
    burn_enabled = True

    def serve(route):
        pathname = urlsplit(route.request.url).path
        if pathname in ('/bank', '/mini/bank'):
            html = (WEB / 'bank.html').read_text()
            if mini:
                html = html.replace('<body class="bank">', '<body class="bank mini-bank">').replace(
                    '<section id="auth" class="auth rev-auth">', '<section id="auth" class="auth rev-auth" hidden inert>'
                ).replace(
                    '<main><div id="dashboard"',
                    '<section id="mini-bank-gate" hidden><p id="mini-bank-message"></p><form id="mini-bank-proof" hidden>'
                    '<input id="mini-bank-code"></form></section><div id="mini-admin-link" hidden></div><main><div id="dashboard"'
                )
            route.fulfill(status=200, content_type='text/html', body=html)
        elif pathname.startswith('/assets/'):
            asset = WEB / Path(pathname).name
            mime = {'.js': 'application/javascript', '.css': 'text/css', '.svg': 'image/svg+xml'}
            if asset.is_file():
                route.fulfill(status=200, content_type=mime[asset.suffix], body=asset.read_bytes())
            else:
                route.fulfill(status=404)
        elif pathname.startswith('/api/v1/'):
            endpoint = pathname.removeprefix('/api/v1')
            payload = {
                '/mini/bank-session': {'token': TOKEN, 'me': ME},
                '/me': ME,
                '/catalog': CATALOG,
                '/companies/quote': {'fee_minor': '0', 'capital_minor': '0', 'total_minor': '0', 'version': 1},
                '/transfers/quote': {'amount_minor': '1550', 'fee_minor': '0', 'currency': 'SIM:NVA',
                                     'last_four': '8890', 'options': [
                                         {'quote_id': str(UUID(int=123)), 'bank_name': 'Velora Bank'}
                                     ]},
            }.get(endpoint, {'items': [], 'events': [], 'unread': 0})
            if endpoint == '/transfers/quote':
                data = route.request.post_data_json
                assert data['from_id'] == ACCOUNTS[1]['id']
                if data['card_number'] == '00000000000000001':
                    if not burn_enabled:
                        route.fulfill(status=409, json={'error': 'currency_burn_disabled'})
                        return
                    payload = {'kind': 'currency_burn', 'quote_id': str(UUID(int=124)), 'currency': 'SIM:NVA',
                               'amount_minor': data['amount_minor'], 'fee_minor': '0'}
            elif endpoint == '/transfers':
                submits.append(route.request.post_data_json)
                payload = {'status': 'burned', 'amount_minor': '1550', 'total_burned_minor': '1550'}
            route.fulfill(status=200, json=payload)
        else:
            route.fulfill(status=404)

    page = browser.new_page(viewport={'width': 390 if mini else 1366, 'height': 880},
                            has_touch=mini, is_mobile=mini, locale='ru-RU', reduced_motion='reduce')
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    page.route('**/*', serve)
    page.add_init_script("""localStorage.setItem('velora-lang','ru');
      window.Telegram={WebApp:{initData:'user=%7B%22id%22%3A6789%7D',ready(){},expand(){}}};
      window.VeloraMiniStore={
        async read(key){return key.startsWith('velora.mini.session.')?JSON.stringify({token:'vmini_'+'a'.repeat(64),deadline:Date.now()+3600000}):''},
        async put(){},async clear(){}
      };""")
    page.goto(ORIGIN + ('/mini/bank' if mini else '/bank'))
    expect(page.locator('#dashboard')).to_be_visible()
    marks = page.locator('#home-balance-rail .vx-amount .currency-mark')
    expect(marks).to_have_count(3)
    assert len(set(marks.locator('path').evaluate_all('(paths)=>paths.map(path=>path.getAttribute("d"))'))) == 3
    for code in ('VLR', 'NVA', 'ELN'):
        slide = page.locator(f'#home-balance-rail [data-currency="SIM:{code}"]')
        expect(slide.locator('.vx-amount').get_by_role('img', name=NAMES[code] + ' · ' + code)).to_have_count(1)
        expect(slide.locator('.vx-amount .currency-mark svg')).to_be_visible()
    unknown = page.locator('#home-balance-rail [data-currency="SIM:XYZ"] i')
    expect(unknown).to_have_text('XYZ')
    expect(unknown.locator('svg')).to_have_count(0)
    if out := os.environ.get('VELORA_CURRENCY_SIGN_SHOTS'):
        out = Path(out)
        out.mkdir(parents=True, exist_ok=True)
        page.screenshot(path=out / (filename + '-home-VLR.png'), animations='disabled')
        for code in ('NVA', 'ELN'):
            page.locator(f'#home-balance-dots [aria-label="{code}"]').click()
            expect(page.locator(f'#home-balance-dots [aria-label="{code}"]')).to_have_attribute('aria-pressed', 'true')
            page.screenshot(path=out / (filename + '-home-' + code + '.png'), animations='disabled')
    page.evaluate("show('payments')")
    page.locator('#transfer-source').select_option(ACCOUNTS[1]['id'])
    expect(page.locator('#review')).to_have_text('Перевести')
    expect(page.locator('#transfer-review-hint')).to_contain_text('после подтверждения')
    assert page.locator('#transfer-source').bounding_box()['y'] <= page.locator('#recipient').bounding_box()['y']
    assert page.locator('#recipient').bounding_box()['y'] < page.locator('#sum').bounding_box()['y']
    expect(page.locator('#transfer-currency').get_by_role('img', name='Назар · NVA')).to_be_visible()
    assert 'NVA' in page.locator('#transfer-source option:checked').text_content()
    page.locator('#sum').fill('15,50')
    page.locator('#recipient').fill('00000000000008890')
    if out:
        page.screenshot(path=out / (filename + '-transfer-draft.png'), animations='disabled')
    page.locator('#recipient').press('Enter')
    assert not submits
    expect(page.locator('#payment-confirm-amount').get_by_role('img', name='Назар · NVA')).to_be_visible()
    expect(page.locator('#payment-confirm-fee').get_by_role('img', name='Назар · NVA')).to_be_visible()
    if out:
        page.screenshot(path=out / (filename + '-review.png'), animations='disabled')
    page.locator('#cancel').click()
    expect(page.locator('#recipient')).to_have_value('00000000000008890')
    expect(page.locator('#recipient')).to_be_focused()
    expect(page.locator('#transfer-burn-shortcut')).to_have_count(0)
    page.locator('#recipient').fill('00000 0000 0000 0001')
    expect(page.locator('#review')).to_have_text('Перевести')
    expect(page.locator('#transfer-form')).not_to_contain_text('сжигание', ignore_case=True)
    if out:
        page.screenshot(path=out / (filename + '-burn-draft.png'), animations='disabled')
    page.locator('#review').click()
    expect(page.locator('#payment-confirm-heading')).to_have_text('Проверьте перевод')
    expect(page.locator('#payment-confirm-recipient')).to_have_text('•••• 0001')
    expect(page.locator('#payment-confirm-note')).to_contain_text('без возврата')
    expect(page.locator('#send')).to_have_text('Отправить')
    expect(page.locator('#payment-confirm-bank-field')).to_be_hidden()
    assert not submits
    if out:
        page.screenshot(path=out / (filename + '-burn-review.png'), animations='disabled')
    page.locator('#send').click()
    expect(page.locator('#transfer-message')).to_contain_text('Сожжено')
    assert submits == [{'quote_id': str(UUID(int=124)), 'confirm_burn': True}]
    expect(page.locator('#review')).to_have_text('Перевести')
    burn_enabled = False
    page.reload()
    expect(page.locator('#dashboard')).to_be_visible()
    page.evaluate("show('payments')")
    expect(page.locator('#transfer-burn-shortcut')).to_have_count(0)
    page.locator('#transfer-source').select_option(ACCOUNTS[1]['id'])
    page.locator('#recipient').fill('00000000000000001')
    page.locator('#sum').fill('15,50')
    page.locator('#review').click()
    expect(page.locator('#transfer-message')).to_contain_text('Сжигание валюты отключено.')
    expect(page.locator('#confirm-box')).to_be_hidden()
    assert len(submits) == 1
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    assert not errors, errors
    page.close()


if __name__ == '__main__':
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH'), args=['--no-sandbox'])
        exercise(browser, False)
        exercise(browser, True)
        browser.close()
    print('PASS: VLR, NVA, ELN and dynamic fallback in desktop bank, mobile Mini App transfer confirmation and optional burn with separate confirmation')
