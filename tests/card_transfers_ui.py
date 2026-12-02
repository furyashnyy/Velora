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

from playwright.sync_api import sync_playwright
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
                    context=chromium.new_context(viewport={'width':390,'height':844},device_scale_factor=1,is_mobile=True,has_touch=True,locale='ru-RU')
                    context.add_cookies([{'name':'__Host-velora_session','value':sender,'url':'https://'+host+'/','httpOnly':True,'secure':True,'sameSite':'Lax'}])
                    page=context.new_page()
                    page.add_init_script("localStorage.setItem('velora-lang','ru')")
                    page.goto(base+'/bank')
                    page.locator('#dashboard:not([hidden])').wait_for()
                    page.locator('[data-view=payments]:visible').first.click()
                    page.locator('#recipient').wait_for()
                    assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
                    page.screenshot(path=str(OUT/'01-card-transfer-mobile.png'),full_page=False)
                    page.locator('#recipient').fill(card['number'])
                    page.locator('#sum').fill('12,50')
                    page.locator('#review').click()
                    page.locator('#confirm-box:not([hidden])').wait_for()
                    bank_choices=page.locator('#payment-confirm-bank option')
                    assert bank_choices.count()==2
                    assert page.locator('#payment-confirm-recipient').inner_text()=='•••• '+card['number'][-4:]
                    assert page.locator('#recipient').input_value()==''
                    page.locator('#payment-confirm-bank').select_option(label=bank_card['bank_name'])
                    page.locator('#confirm-box').scroll_into_view_if_needed()
                    page.screenshot(path=str(OUT/'02-confirm-recipient-bank-mobile.png'),full_page=False)
                    page.locator('#send').click()
                    page.locator('#transfer-message').get_by_text('Перевод проведён.').wait_for()
                    page.screenshot(path=str(OUT/'03-transfer-complete-mobile.png'),full_page=False)
                    page.evaluate("show('cards')")
                    page.locator('.card-tile').first.click()
                    page.locator('#card-detail-reveal:not([disabled])').wait_for()
                    page.screenshot(path=str(OUT/'04-card-details-mobile.png'),full_page=False)
                    page.evaluate("show('card-new')")
                    page.locator('#card-multicurrency').check()
                    page.screenshot(path=str(OUT/'05-multicurrency-issue-mobile.png'),full_page=False)
                    page.evaluate("show('settlements')")
                    page.locator('#rtgs-destination option').last.wait_for(state='attached')
                    page.locator('#rtgs-destination').select_option(index=2)
                    page.screenshot(path=str(OUT/'06-own-bank-transfer-mobile.png'),full_page=False)
                    chromium.close()
                print('PASS: real mobile Chromium + SQLite bank transfer, picker, click-to-settle, issue and account transfer screens')
            finally:
                proc.terminate()
                proc.wait(timeout=15)

if __name__=='__main__':main()
