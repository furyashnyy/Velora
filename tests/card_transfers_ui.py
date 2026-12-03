#!/usr/bin/env python3
"""Real browser + Rust HTTP server; test data and rendered mobile pages only."""
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import tempfile
import time
from uuid import uuid4

from playwright.sync_api import expect, sync_playwright
import smoke
from smoke import make, ok, receive_card

ROOT=Path(__file__).resolve().parents[1]
OUT=Path(os.environ.get('VELORA_TRANSFER_SCREENSHOTS', '/tmp/velora-transfer-screenshots'))
BIN=Path(os.environ.get('VELORA_BIN', ROOT/'target/debug/velora-server')).resolve()

def build_fixture(db):
    sender, wallet, _ = make()
    recipient, _, _ = make()
    owner, _, _ = make()
    reviewer, _, reviewer_data = make()

    with sqlite3.connect(db, timeout=15) as conn:
        for key, value in (('bank_fee_minor',1000),('bank_capital_minor',2000),('bank_collateral_minor',3000)):
            conn.execute('UPDATE settings SET value=? WHERE key=?',(value,key))
        conn.execute("INSERT INTO regulator_members(user_id) SELECT id FROM users WHERE username=?",(reviewer_data['username'],))
    quote=ok('/bank-applications/quote',token=owner)
    app=ok('/bank-applications',{'name':'North Bank','tariff_version':quote['version']},owner,str(uuid4()))
    bank=ok('/regulator/applications/'+app['id']+'/decision',{'decision':'approve','reason':'Disposable browser QA fixture'},reviewer)['institution_id']
    ok('/accounts',{'bank':bank},recipient)
    ok('/accounts',{'bank':bank},sender)
    card=receive_card(recipient)
    bank_card=receive_card(recipient,bank)
    sender_card=receive_card(sender)
    return sender, wallet, card, bank_card, sender_card

def verify_transfer(browser, base, host, sender, card, bank_card, mobile):
    label = 'mobile' if mobile else 'desktop'
    context = browser.new_context(viewport={'width': 390 if mobile else 1280, 'height': 850},
                                  device_scale_factor=1, is_mobile=mobile, has_touch=mobile, locale='ru-RU',
                                  reduced_motion='reduce' if mobile else 'no-preference')
    context.add_cookies([{'name':'__Host-velora_session','value':sender,'url':'https://'+host+'/',
                          'httpOnly':True,'secure':True,'sameSite':'Lax'}])
    page = context.new_page()
    errors = []
    page.on('pageerror', lambda error: errors.append(str(error)))
    page.add_init_script("localStorage.setItem('velora-lang','ru')")
    attempts = []

    def lost_response(route):
        assert route.request.method == 'POST'
        attempts.append((route.request.headers.get('idempotency-key'), route.request.post_data_json))
        if not mobile and len(attempts) == 1:
            assert route.fetch().ok
            route.abort()
        else:
            route.continue_()

    page.route('**/api/v1/transfers', lost_response)
    page.goto(base+'/bank')
    expect(page.locator('#dashboard')).to_be_visible(timeout=15_000)
    page.locator('[data-view=payments]:visible').first.click()
    expect(page.locator('#recipient')).to_be_visible()
    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
    if mobile:
        page.set_viewport_size({'width':320,'height':750})
        assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
        page.set_viewport_size({'width':390,'height':850})
    else:
        pane = page.locator('.vpay-transfer').bounding_box()
        tools = page.locator('.vtransfer-side').bounding_box()
        assert pane['x'] + pane['width'] < tools['x']
        contacts = page.locator('.vtransfer-side .vpay-contacts').bounding_box()
        services = page.locator('.vtransfer-side .vpay-services').bounding_box()
        assert contacts['y'] + contacts['height'] < services['y']
    page.locator('#review').click()
    expect(page.locator('#sum')).to_be_focused()
    expect(page.locator('#sum')).to_have_attribute('aria-invalid','true')
    page.locator('#sum').fill('12,50')
    assert page.locator('#sum').get_attribute('aria-invalid') is None
    expect(page.locator('#transfer-message')).to_be_empty()
    page.locator('#recipient').fill(card['number'])
    page.screenshot(path=str(OUT/f'01-card-transfer-{label}.png'), animations='disabled')
    page.locator('#review').click()
    expect(page.locator('#confirm-box')).to_be_visible()
    expect(page.locator('#payment-confirm-heading')).to_be_focused()
    assert page.locator('#transfer-form').get_attribute('aria-busy') is None
    assert page.locator('#confirm-box').evaluate('el => getComputedStyle(el).animationName') == ('none' if mobile else 'vtransfer-review-in')
    expect(page.locator('#payment-confirm-bank option[value=""]')).to_have_count(1)
    expect(page.locator('#payment-confirm-bank option:not([value=""])')).to_have_count(2)
    expect(page.locator('#send')).to_be_disabled()
    assert not attempts, 'a quote must not send money'
    expect(page.locator('#payment-confirm-recipient')).to_have_text('•••• '+card['number'][-4:])
    assert page.locator('#recipient').input_value() == ''
    expect(page.locator('#payment-confirm-source')).to_contain_text('Velora Bank · VLR')
    page.locator('#payment-confirm-bank').select_option(label=bank_card['bank_name'])
    expect(page.locator('#send')).to_be_enabled()
    page.locator('#payment-confirm-bank').select_option('')
    expect(page.locator('#send')).to_be_disabled()
    page.locator('#payment-confirm-bank').select_option(label=bank_card['bank_name'])
    page.screenshot(path=str(OUT/f'02-confirm-recipient-bank-{label}.png'), animations='disabled')
    page.locator('#send').click()
    if not mobile:
        expect(page.locator('#transfer-message')).to_contain_text('Повтор использует тот же запрос.')
        expect(page.locator('#confirm-box')).to_be_visible()
        expect(page.locator('#cancel')).to_be_disabled()
        page.locator('#send').click()
    expect(page.locator('#transfer-message')).to_have_text('Перевод проведён.')
    assert len(attempts) == (1 if mobile else 2) and attempts[0][0]
    if not mobile:
        assert attempts[0] == attempts[1], 'a lost response must retry the same payload and key'
    page.screenshot(path=str(OUT/f'03-transfer-complete-{label}.png'), animations='disabled')
    if mobile:
        page.evaluate("show('cards')")
        page.locator('.card-tile').first.click()
        expect(page.locator('#card-detail-card .card-face-toggle')).to_be_enabled()
        expect(page.locator('#card-detail-meta')).to_contain_text('Банк-эмитент')
        expect(page.locator('#card-detail-meta')).to_contain_text('Держатель карты')
        page.screenshot(path=str(OUT/'04-card-details-mobile.png'), animations='disabled')
        page.evaluate("show('card-new')")
        page.locator('#card-multicurrency').check()
        page.screenshot(path=str(OUT/'05-multicurrency-issue-mobile.png'), animations='disabled')
        page.evaluate("show('settlements')")
        page.locator('#rtgs-destination option').last.wait_for(state='attached')
        page.locator('#rtgs-destination').select_option(index=2)
        page.screenshot(path=str(OUT/'06-own-bank-transfer-mobile.png'), animations='disabled')
    assert not errors, errors
    context.close()


def main():
    OUT.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='velora-card-ui-') as tmp:
        db=Path(tmp)/'test.sqlite3'
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port=sock.getsockname()[1]
        host=f'127.0.0.1:{port}'; base='http://'+host
        smoke.BASE=base
        env={k:v for k,v in os.environ.items() if k in ('PATH','HOME','LANG','LC_ALL')}
        env.update(APP_ENV='development',SQLITE_PATH=str(db),APP_BIND=host,ALLOWED_HOSTS=host,VELORA_PASSWORD_SLOTS='1',VELORA_MFA_KEY=secrets.token_hex(32))
        subprocess.run([BIN,'--init'],env=env,check=True)
        with subprocess.Popen([BIN],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.STDOUT) as proc:
            try:
                for _ in range(100):
                    try:
                        import urllib.request
                        if urllib.request.urlopen(base+'/healthz',timeout=.3).status==200:break
                    except OSError:time.sleep(.1)
                else:raise RuntimeError('development server did not start')
                sender, wallet, card, bank_card, sender_card=build_fixture(db)
                with sync_playwright() as pw:
                    chromium=pw.chromium.launch(headless=True,executable_path=os.environ.get('CHROMIUM_BIN','/usr/bin/chromium'),args=['--no-sandbox'])
                    for mobile in (False, True):
                        verify_transfer(chromium, base, host, sender, card, bank_card, mobile)
                    chromium.close()
                print('PASS: desktop/mobile Chromium + SQLite transfer validation, review, picker, same-request retry, cards and RTGS')
            finally:
                proc.terminate()
                proc.wait(timeout=15)

if __name__=='__main__':main()
