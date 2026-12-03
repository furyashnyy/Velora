#!/usr/bin/env python3
"""Exercise virtual-only burn through the real HTTP server and disposable SQLite."""
import os
import socket
import sqlite3
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.request import urlopen
from uuid import uuid4

import smoke
from smoke import make, ok, req, transfer_body

NUMBER = '00000000000000001'
ROOT = Path(__file__).resolve().parents[1]
BIN = Path(os.environ.get('VELORA_BIN', ROOT/'target/debug/velora-server')).resolve()


def balance(token, account):
    return int(next(a for a in ok('/me', token=token)['accounts'] if a['id'] == account)['balance_minor'])


def check_browser(chromium_path):
    from playwright.sync_api import expect, sync_playwright
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=chromium_path, args=['--no-sandbox'])
        for width in (1440,390):
            token,wallet,_=make()
            account=wallet['id']
            ctx=browser.new_context(viewport={'width':width,'height':900},is_mobile=width==390,has_touch=width==390)
            ctx.add_cookies([{'name':'__Host-velora_session','value':token,'url':smoke.BASE.replace('http://','https://')+'/',
                              'httpOnly':True,'secure':True,'sameSite':'Lax'}])
            page=ctx.new_page()
            js_errors=[]
            page.on('pageerror',lambda e: js_errors.append(str(e)))
            page.add_init_script("localStorage.setItem('velora-lang','ru')")
            page.goto(smoke.BASE+'/bank')
            expect(page.locator('#dashboard')).to_be_visible(timeout=15_000)
            page.locator('[data-view=payments]:visible').first.click()
            page.locator('#transfer-source').select_option(account)
            page.locator('#transfer-burn-shortcut').click()
            expect(page.locator('#recipient')).to_have_value(NUMBER)
            expect(page.locator('#sum')).to_be_focused()
            page.locator('#sum').fill('1,25')
            start=balance(token,account)
            page.locator('#review').click()
            expect(page.locator('#payment-confirm-heading')).to_have_text('Подтвердите сжигание')
            expect(page.locator('#payment-confirm-bank-field')).to_be_hidden()
            expect(page.locator('#payment-confirm-note')).to_contain_text('Возврат невозможен')
            expect(page.locator('#send')).to_have_text('Сжечь без возврата')
            assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
            assert balance(token,account)==start
            page.locator('#cancel').click()
            expect(page.locator('#recipient')).to_have_value(NUMBER)
            assert balance(token,account)==start
            page.locator('#review').click()
            expect(page.locator('#send')).to_have_text('Сжечь без возврата')
            if out:=os.environ.get('VELORA_BURN_SCREENSHOTS'):
                Path(out).mkdir(parents=True,exist_ok=True)
                page.screenshot(path=str(Path(out)/f'burn-{width}.png'),animations='disabled')
            page.locator('#send').click()
            expect(page.locator('#transfer-message')).to_contain_text('Сожжено')
            assert balance(token,account)==start-125
            assert not js_errors,js_errors
            ctx.close()
        browser.close()


def run(db, enabled):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        addr = f'127.0.0.1:{sock.getsockname()[1]}'
    smoke.BASE = f'http://{addr}'
    env = {**os.environ, 'APP_BIND':addr, 'SQLITE_PATH':str(db), 'APP_ENV':'development',
           'ALLOWED_HOSTS':addr, 'VELORA_CURRENCY_BURN':str(int(enabled))}
    subprocess.run([str(BIN),'--init'],env=env,check=True,stdout=subprocess.DEVNULL)
    proc = subprocess.Popen([str(BIN)], cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        for _ in range(200):
            try:
                if urlopen(smoke.BASE+'/healthz', timeout=1).status == 200:
                    break
            except OSError:
                if proc.poll() is not None:
                    raise RuntimeError(proc.stdout.read().decode())
                time.sleep(.05)
        else:
            raise AssertionError('Server failed to start')
        a, wallet, creds = make()
        b, b_wallet, _ = make()
        aid = wallet['id']

        def quote(account=aid, amount='2500', card=NUMBER):
            return req('/transfers/quote', {'from_id':account,'card_number':card,'amount_minor':amount}, a)

        page = urlopen(smoke.BASE+'/bank').read().decode()
        assert f'id="transfer-form" data-currency-burn="{int(enabled)}"' in page
        if not enabled:
            assert 'id="transfer-burn-shortcut" hidden' in page
            assert quote() == (409, {'error':'currency_burn_disabled'})
            assert quote(card='00000000000000002') == (400, {'error':'recipient_unavailable'})
            assert req('/transfers',{'quote_id':str(uuid4()),'confirm_burn':True},a,str(uuid4())) == (409, {'error':'currency_burn_disabled'})
            assert balance(a,aid) == int(wallet['balance_minor'])
            with sqlite3.connect(db) as conn:
                for table in ('currency_burn_quotes','currency_burn_receipts','currency_burn_totals'):
                    assert conn.execute(f'SELECT count(*) FROM {table}').fetchone()[0] == 0
            ordinary = transfer_body(a,aid,b,1)
            assert ok('/transfers',ordinary,a,str(uuid4()))['status']=='settled'
            return

        assert 'id="transfer-burn-shortcut" hidden' not in page
        assert quote(b_wallet['id'])[0] == 404
        assert quote(amount='9223372036854775808')[1]['error'] == 'invalid_amount'
        assert quote(amount='9000000000000000000')[1]['error'] == 'insufficient_funds'
        assert quote(card='00000000000000002')[1]['error'] == 'recipient_unavailable'
        r = quote(card='00000 0000 0000 0001')[1]
        assert r['kind'] == 'currency_burn' and r['currency'] == 'SIM:VLR'
        before = balance(a,aid)
        with sqlite3.connect(db) as conn:
            ids = conn.execute("SELECT asset,liability,equity FROM currency_burn_routes WHERE book='velora' AND currency='SIM:VLR'").fetchone()
            before_legs = [conn.execute("SELECT balance FROM account_balances WHERE id=?",(i,)).fetchone()[0] for i in ids]
        key = str(uuid4())
        normal = {'quote_id':r['quote_id']}
        body = {**normal, 'confirm_burn':True}
        other_session = ok('/auth/login',creds)['token']
        assert req('/transfers',normal,a,key)[0] == 400
        assert req('/transfers',body,b,key)[0] == 400
        assert req('/transfers',body,other_session,key)[0] == 400
        assert balance(a,aid) == before
        first = ok('/transfers',body,a,key)
        assert first['status']=='burned' and first['total_burned_minor']=='2500' and not first['replayed']
        assert ok('/transfers',body,a,key) == {**first, 'replayed':True}
        assert req('/transfers',body,a,str(uuid4()))[0] == 400
        assert balance(a,aid) == before-2500
        history = ok('/history',token=a)['items']
        assert any(x['type']=='currency_burn' and x['amount_minor']=='-2500' for x in history)
        with sqlite3.connect(db) as conn:
            assert conn.execute("SELECT count(*) FROM currency_burn_receipts").fetchone()[0] == 1
            after_legs = [conn.execute("SELECT balance FROM account_balances WHERE id=?",(i,)).fetchone()[0] for i in ids]
            assert [end-start for start,end in zip(before_legs,after_legs)] == [2500,-2500,2500]
        next_id = quote(amount='100')[1]['quote_id']
        assert req('/transfers',{'quote_id':next_id,'confirm_burn':True},a,key)[0] == 409
        ordinary = transfer_body(a,aid,b,123)
        assert req('/transfers',ordinary,a,key)[0] == 409
        assert ok('/transfers',ordinary,a,str(uuid4()))['status']=='settled'

        foreign = ok('/fx/wallets', {'currency':'SIM:NVA'}, a)['id']
        ok('/fx/orders', {'market':'NVA-VLR','side':'buy','tif':'IOC','price_minor':'205','lots':'10'}, a, str(uuid4()))
        foreign_before = balance(a,foreign)
        q = quote(foreign,'100')[1]
        assert q['currency'] == 'SIM:NVA'
        result = ok('/transfers',{'quote_id':q['quote_id'],'confirm_burn':True},a,str(uuid4()))
        assert result['currency']=='SIM:NVA' and result['total_burned_minor']=='100'
        assert balance(a,foreign) == foreign_before-100
        expired = quote(amount='75')[1]['quote_id']
        with sqlite3.connect(db) as conn:
            conn.execute('UPDATE currency_burn_quotes SET expires_at=0 WHERE id=?',(expired,))
            assert conn.execute("SELECT total_minor FROM currency_burn_totals WHERE currency='SIM:VLR'").fetchone()[0]=='2500'
        assert req('/transfers',{'quote_id':expired,'confirm_burn':True},a,str(uuid4()))[0]==400
        if chromium:=os.environ.get('CHROMIUM_BIN'):
            check_browser(chromium)
    finally:
        proc.terminate()
        try:
            proc.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.communicate()


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as d:
        for enabled in [False,True]:
            run(Path(d)/f'burn-{enabled}.sqlite3', enabled)
    print('PASS: disabled mode, quote/session/owner scope, explicit confirmation, immutable reserve movement, idempotency, ordinary transfer and independent VLR/NVA totals.')
