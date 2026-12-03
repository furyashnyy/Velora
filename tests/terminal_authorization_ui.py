"""Simulated terminal manual card authorization and partial capture on real assets."""
import os
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / 'apps/web'
ORIGIN = 'https://terminal.velora.test'
PID = '11111111-1111-4111-8111-111111111111'


def run(browser, width):
    page = browser.new_page(viewport={'width': width, 'height': 850}, is_mobile=width < 700, has_touch=width < 700)
    errors, writes = [], []
    page.on('pageerror', lambda error: errors.append(str(error)))
    configured = True
    payment = {'id': PID, 'status': 'pending', 'description': 'Аренда', 'amount_minor': '3200',
               'card_authorization': True, 'captured_amount_minor': None, 'currency': 'SIM:VLR'}

    def route_handler(route):
        path = urlsplit(route.request.url).path
        if not path.startswith('/api/'):
            name = 'terminal-management.html' if path == '/' else path.rsplit('/', 1)[-1]
            mime = {'.html':'text/html', '.css':'text/css', '.js':'application/javascript'}
            route.fulfill(content_type=mime[Path(name).suffix], body=(WEB / name).read_bytes())
            return
        if path.endswith('/device/info'):
            result = {'merchant': 'Студия Форма', 'terminal': 'Онлайн-заказы', 'currency': 'SIM:VLR',
                      'authorization_amount_minor': '2500' if configured else None}
        elif path == '/api/v1/device/payments':
            if route.request.method == 'POST':
                writes.append((path,route.request.post_data_json,route.request.headers.get('idempotency-key')))
                result = {'id': PID}
            else:
                result = {'items': [payment] if writes else []}
        elif path.endswith('/capture'):
            writes.append((path,route.request.post_data_json,None))
            payment.update(status='captured', captured_amount_minor='1800')
            result = {'id': PID,'status':'captured','captured_amount_minor':'1800'}
        elif path.endswith(PID):
            result = payment
        else:
            raise AssertionError(path)
        route.fulfill(json=result)

    def shot(name):
        if directory := os.getenv('VELORA_TERMINAL_AUTH_SHOTS'):
            path = Path(directory)
            path.mkdir(parents=True, exist_ok=True)
            page.screenshot(path=path / f'{width}-{name}.png', animations='disabled')

    def login():
        page.locator('#device-key').fill('vpos_' + '0' * 64)
        page.locator('#device-form button[type=submit]').click()
        expect(page.locator('#pos-menu')).to_be_visible()
        page.locator('#pos-menu [data-pos-menu=amount]').first.click()

    page.route(ORIGIN + '/**', route_handler)
    page.goto(ORIGIN)
    page.emulate_media(reduced_motion='reduce')
    login()
    expect(page.locator('#invoice-mode-sale')).to_have_attribute('aria-pressed','true')
    page.locator('#invoice-amount').fill('10,00')
    page.locator('#invoice-mode-auth').click()
    expect(page.locator('#invoice-amount')).to_have_value('25,00')
    page.locator('#invoice-amount').fill('32,00')
    page.locator('#invoice-mode-sale').click()
    expect(page.locator('#invoice-amount')).to_have_value('10,00')
    page.locator('#invoice-mode-auth').click()
    expect(page.locator('#invoice-amount')).to_have_value('32,00')
    page.locator('#invoice-desc').fill('Аренда')
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    shot('create')
    page.locator('#invoice-submit').click()
    expect(page.locator('#payment-amount')).to_have_text('До 32,00 VLR')
    expect(page.locator('#capture-amount')).to_be_hidden()
    assert len(writes)==1 and writes[0][1] == {'amount_minor':'3200','description':'Аренда','card_authorization':True}
    assert writes[0][2]
    import time
    payment.update(status='authorized',hold_expires_at=int(time.time()) - 1)
    page.locator('#payment-refresh').click()
    expect(page.locator('#capture')).to_be_disabled()
    expect(page.locator('#capture-amount')).to_be_hidden()
    payment.update(hold_expires_at=int(time.time()) + 600)
    page.locator('#payment-refresh').click()
    expect(page.locator('#capture-amount')).to_be_visible()
    page.locator('#capture-amount').fill('32,01')
    expect(page.locator('#capture')).to_be_disabled()
    expect(page.locator('#capture-amount-note')).to_contain_text('превышает максимум')
    assert len(writes)==1
    page.locator('#capture-amount').fill('18,00')
    expect(page.locator('#capture')).to_be_enabled()
    shot('final-amount')
    page.once('dialog', lambda dialog: dialog.dismiss())
    page.locator('#capture').click()
    assert len(writes)==1
    page.once('dialog', lambda dialog: dialog.accept())
    page.locator('#capture').click()
    expect(page.locator('#payment-amount')).to_have_text('18,00 VLR')
    expect(page.locator('#payment-list button strong')).to_have_text('18,00 VLR')
    expect(page.locator('#pos-result .vpr-total dd')).to_have_text('18,00 VLR')
    assert writes[1][:2] == ('/api/v1/device/payments/'+PID+'/capture', {'amount_minor':'1800'})
    shot('captured')
    page.locator('#pos-result .vpr-close').click()
    page.locator('#device-exit').click()
    configured=False
    login()
    expect(page.locator('#invoice-mode')).to_be_hidden()
    expect(page.locator('#invoice-amount')).to_have_value('')
    assert not errors, errors
    page.close()


if __name__ == '__main__':
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
        for width in (320,390,1280):
            run(browser,width)
        browser.close()
    print('PASS: optional terminal authorization mode, editable default, explicit partial capture and actual receipt')
