"""Browser test on a guarded disposable database. No payment is confirmed.

Run against a local test instance with sqlite_fixture's disposable environment.
Set VELORA_SCREENSHOTS to save synthetic screenshots. For configured Fast Pay,
install zxing-cpp and Pillow to decode the browser-rendered QR.
"""
import hashlib
import io
import os
import re
import secrets
from pathlib import Path
from uuid import uuid4

from playwright.sync_api import expect, sync_playwright

from smoke import BASE, make, ok, send_to_card, receive_card
from sqlite_fixture import connect, target


def seed():
    target()
    owner, _, _ = make()
    buyer, _, login = make()
    receive_card(buyer)
    for _ in range(2):
        donor, account, _ = make()
        send_to_card(donor, account['id'], owner, account['balance_minor'])
    q = ok('/companies/quote', token=owner)
    cid = ok('/companies', {'name': 'Мастерская Луна', 'tariff_version': q['version']}, owner, str(uuid4()))['id']
    q = ok('/network/quote', token=owner)
    mid = ok('/network/merchants', {'company_id': cid, 'tariff_version': q['version']}, owner, str(uuid4()))['id']
    tid = ok('/network/terminals', {'merchant_id': mid, 'name': 'Касса 01', 'tariff_version': q['version']}, owner, str(uuid4()))['id']
    with connect(True) as db:
        db.execute('UPDATE users SET email=?,email_verified=1 WHERE username=?', ('buyer@example.test', login['username']))
    return owner, tid, login


def shot(page, name):
    if directory := os.getenv('VELORA_SCREENSHOTS'):
        out = Path(directory)
        out.mkdir(parents=True, exist_ok=True)
        page.screenshot(path=str(out / (name + '.png')), full_page=True)


def sales(tid):
    with connect() as db:
        return db.execute('SELECT id,status,amount FROM payment_intents WHERE terminal_id=?', (tid,)).fetchall()


def check_qr(page, pid):
    from PIL import Image
    import zxingcpp

    qr = page.locator('#qr')
    expect(qr).to_be_visible()
    for scheme in ('light', 'dark'):
        page.emulate_media(color_scheme=scheme)
        for size in (147, 196, 245):
            qr.evaluate('(img, n) => img.style.width = n + "px"', size)
            raster = Image.open(io.BytesIO(qr.screenshot()))
            assert abs(raster.width - size) <= 1, (raster.size, size, qr.bounding_box())
            decoded = zxingcpp.read_barcode(raster)
            assert decoded and decoded.text == 'velora-fast-pay:v1:' + pid, (scheme, size)
        shot(page, 'checkout-mobile-' + scheme)
    print('PASS ZXing-C++ decoded the exact Fast Pay v1 payload at 147, 196 and 245 px in light and dark')
    qr.evaluate("img => img.style.removeProperty('width')")
    page.set_viewport_size({'width': 1280, 'height': 800})
    shot(page, 'checkout-desktop')
    page.set_viewport_size({'width': 390, 'height': 844})


def run():
    owner, tid, login = seed()
    credential_path = '/network/terminals/' + tid + '/credential'
    issued = ok(credential_path, {}, owner)
    key = issued['device_key']
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH', '/usr/bin/chromium'), args=['--no-sandbox'])
        ctx = browser.new_context(viewport={'width': 390, 'height': 844}, locale='ru-RU', color_scheme='dark')
        page = ctx.new_page()
        page.set_default_timeout(8000)
        writes, urls = [], []
        page.on('request', lambda r: urls.append(r.url))
        page.on('request', lambda r: writes.append(r.headers.get('idempotency-key')) if r.url.endswith('/web/invoice') else None)
        page.goto(BASE + '/terminal')
        expect(page.locator('#pair')).to_be_visible()
        assert page.locator('input:visible').count() == 1
        shot(page, 'terminal-pair')
        page.locator('#device-key').fill(key)
        page.locator('#pair-form button').click()
        expect(page.locator('#sale')).to_be_visible()
        page.reload()
        expect(page.locator('#sale')).to_be_visible()
        assert page.locator('button:visible').all_text_contents() == ['Принять оплату']
        cookie = next(c for c in ctx.cookies() if c['name'] == '__Host-velora_terminal')
        assert cookie['value'] != key and cookie['httpOnly'] and cookie['secure']
        assert key not in page.content()
        assert key not in page.evaluate("JSON.stringify([localStorage,sessionStorage,document.cookie])")
        page.locator('#amount').press_sequentially('1250,50')
        assert not writes and not sales(tid)
        shot(page, 'terminal-amount')
        # Lose only the response. SQLite must already contain the invoice on retry.
        def lose_response(route):
            assert route.fetch().ok
            route.abort()
        page.route('**/device/web/invoice', lose_response, times=1)
        page.locator('#amount').press('Enter')
        expect(page.locator('#submit-sale')).to_have_text('Повторить запрос')
        assert len(sales(tid)) == 1
        shot(page, 'terminal-retry')
        page.reload()
        expect(page.locator('#amount')).to_have_value('1250,50')
        expect(page.locator('#amount')).not_to_be_editable()
        # A rapid second submit in the same document must observe the in-flight lock.
        page.locator('#sale-form').evaluate('form => { form.requestSubmit(); form.requestSubmit(); }')
        page.wait_for_url(re.compile('/pay/[0-9a-f-]{36}$'))
        pid = page.url.rsplit('/', 1)[-1]
        assert len(ctx.pages) == 1 and len(writes) == 2 and writes[0] == writes[1]
        assert sales(tid) == [(pid, 'pending', 125050)]
        expect(page.locator('#methods')).to_be_visible()
        if ok('/pay/checkout/' + pid)['fast_pay']:
            check_qr(page, pid)
        else:
            expect(page.locator('#fast-pay')).to_be_hidden()
        page.get_by_role('link', name='Виртуальная карта').click()
        page.locator('.rev-actions [data-auth-go="login"]:visible').click()
        page.locator('#login-email').fill('buyer@example.test')
        page.locator('[data-auth-action="login-email"]').click()
        page.locator('#login-password').fill(login['password'])
        page.locator('.rev-screen[data-screen="login-password"] > [type="submit"]:visible').click()
        expect(page.locator('#payment-review')).to_be_visible()
        if not page.locator('#payment-card').is_visible():
            page.locator('#payment-card-mode').click()
        assert '••••' in page.locator('#payment-card option:checked').inner_text()
        page.once('dialog', lambda dialog: dialog.dismiss())
        page.locator('#authorize-button').click()
        page.locator('#payment-card-mode').click()
        expect(page.locator('#payment-number')).to_be_visible()
        expect(page.locator('#payment-cvv')).to_have_value('')
        expect(page.locator('#authorize-button')).to_be_disabled()
        page.locator('#payment-number').fill('01234567890123457')
        page.locator('#payment-cvv').fill('000')
        page.once('dialog', lambda dialog: dialog.dismiss())
        page.locator('#authorize-button').click()
        assert sales(tid) == [(pid, 'pending', 125050)]
        assert all('/authorize' not in url and key not in url for url in urls)
        page.goto(BASE + '/terminal')
        expect(page.locator('#sale')).to_be_visible()
        page.locator('#amount').fill('18.75')
        page.locator('#amount').press('Enter')
        page.wait_for_url(re.compile('/pay/[0-9a-f-]{36}$'))
        assert len(ctx.pages) == 1 and len(writes) == 3 and writes[-1] != writes[0]
        assert sorted((state, amount) for _, state, amount in sales(tid)) == [('pending', 1875), ('pending', 125050)]
        page.goto(BASE + '/terminal')
        expect(page.locator('#sale')).to_be_visible()
        with connect(True) as db:
            db.execute('UPDATE terminal_web_sessions SET expires_at=unixepoch()-1 WHERE token_hash=?',
                       (hashlib.sha256(cookie['value'].encode()).digest(),))
        page.reload()
        expect(page.locator('#pair')).to_be_visible()
        page.locator('#device-key').fill(key)
        page.locator('#pair-form button').click()
        expect(page.locator('#sale')).to_be_visible()
        ok(credential_path + '/revoke', {'expected_id': issued['id']}, owner)
        page.locator('#amount').fill('7,00')
        page.locator('#submit-sale').click()
        expect(page.locator('#pair')).to_be_visible()
        assert len(sales(tid)) == 2
        page.reload()
        expect(page.locator('#pair')).to_be_visible()
        # Seed an already expired credential with a still-live derivative session.
        # The live API must enforce the credential deadline independently.
        expired_key = 'vpos_' + secrets.token_hex(32)
        token = secrets.token_hex(32)
        with connect(True) as db:
            kid = str(uuid4())
            db.execute("""INSERT INTO terminal_credentials(id,terminal_id,token_hash,issued_by,issued_at,expires_at)
                SELECT ?,terminal_id,?,issued_by,unixepoch()-2592001,unixepoch()-1 FROM terminal_credentials WHERE id=?""",
                (kid, hashlib.sha256(expired_key.encode()).digest(), issued['id']))
            db.execute('INSERT INTO terminal_web_sessions VALUES(?,?,unixepoch()+600)',
                       (hashlib.sha256(token.encode()).digest(), kid))
        ctx.add_cookies([{**cookie, 'value': token}])
        page.reload()
        expect(page.locator('#pair')).to_be_visible()
        page.locator('#device-key').fill(expired_key)
        page.locator('#pair-form button').click()
        expect(page.locator('#message')).to_contain_text('Ключ недействителен')
        assert len(sales(tid)) == 2
        browser.close()
    print('PASS pairing, reload, one invoice, lost response, same-tab checkout, card login and cancellation, expiry and revocation')


if __name__ == '__main__':
    run()
