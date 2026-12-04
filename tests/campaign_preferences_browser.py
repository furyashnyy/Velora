"""Bank customer opt-ins via real HTTP + Chromium; loopback, disposable DB, no external adapters."""
import os
from pathlib import Path
import secrets
import socket
import sqlite3
import subprocess
import tempfile
from urllib.parse import urlsplit
from playwright.sync_api import expect, sync_playwright
from control_center_live import ROOT, BANK_SESSION, api, ok, run

ROUTE = '/api/v1/notifications/campaign-preferences'


def main():
    binary = Path(os.getenv('VELORA_HOST_TEST_BINARY', ROOT/'target/debug/velora-server'))
    with tempfile.TemporaryDirectory(prefix='velora-qa-campaign-pref-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        host = f'localhost:{port}'
        base = f'http://{host}'
        db_path = str(Path(tmp)/'qa.sqlite3')
        env = dict(PATH=os.environ['PATH'], APP_ENV='development', APP_BIND=f'127.0.0.1:{port}',
                   SQLITE_PATH=db_path, ALLOWED_HOSTS=host, VELORA_LOG_HTTP='false',
                   VELORA_TELEGRAM_POLLING='0')
        subprocess.run([binary, '--init'], env=env, check=True, timeout=30)
        with run(binary, env), sync_playwright() as pw:
            assert api(port, ROUTE, host=host)[0] == 401
            token = ok(api(port, '/api/v1/auth/register', {'username':'fixture_campaign', 'password':secrets.token_hex(18)}, host=host))['token']
            with sqlite3.connect(db_path) as db:
                db.execute('PRAGMA foreign_keys=ON')
                uid = db.execute("SELECT id FROM users WHERE username='fixture_campaign'").fetchone()[0]
                db.execute("UPDATE users SET email='local@example.invalid',email_verified=1 WHERE id=?", (uid,))
                db.execute("INSERT INTO telegram_links(user_id,telegram_id) VALUES(?,123456)", (uid,))
            auth = {'Authorization': 'Bearer '+token}
            state = ok(api(port, ROUTE, headers=auth, host=host))
            assert all(i['available'] and not i['enabled'] for i in state['channels'])
            initial = next(i['version'] for i in state['channels'] if i['channel']=='email')
            with pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox','--disable-background-networking']) as browser:
                context = browser.new_context(viewport={'width': 1366, 'height': 850})
                context.route('**/*',lambda route:route.continue_() if urlsplit(route.request.url).netloc==host else route.abort())
                context.add_cookies([dict(name=BANK_SESSION,value=token,domain='localhost',path='/',secure=True,httpOnly=True,sameSite='Strict')])
                page = context.new_page()
                page.goto(base+'/bank#notifications')
                section = page.locator('details').filter(has_text='Рассылки за пределами банка')
                section.locator('summary').click(timeout=15000)
                enable = section.get_by_role('button',name='Включить рассылку: Email',exact=True)
                expect(enable).to_be_visible()
                enable.click()
                disable = section.get_by_role('button',name='Отключить рассылку: Email',exact=True)
                expect(disable).to_be_visible()
                expect(section.get_by_role('button',name='Включить рассылку: Telegram',exact=True)).to_be_visible()
                if target:=os.getenv('VELORA_CAMPAIGN_PREF_SCREENSHOT'):
                    section.screenshot(path=target)
                page.reload()
                section.locator('summary').click()
                disable.click()
                expect(enable).to_be_visible()
                assert api(port, ROUTE, {'channel':'email','enabled':True,'version':initial}, headers=auth,host=host)[0]==409
                assert not any(i['enabled'] for i in ok(api(port,ROUTE,headers=auth,host=host))['channels'])
            # A maintenance writer using SQLite's default FK=OFF must not transfer consent.
            current=ok(api(port, ROUTE, headers=auth,host=host))['channels']
            for row in current:
                ok(api(port,ROUTE,{'channel':row['channel'],'enabled':True,'version':row['version']},headers=auth,host=host))
            with sqlite3.connect(db_path) as db:
                db.execute('PRAGMA foreign_keys=OFF')
                db.execute("UPDATE users SET email='replacement@example.invalid' WHERE id=?",(uid,))
                db.execute('UPDATE telegram_links SET telegram_id=123457 WHERE user_id=?',(uid,))
                assert db.execute('SELECT count(*) FROM campaign_channel_consents WHERE user_id=?',(uid,)).fetchone()[0]==0
            assert not any(i['enabled'] for i in ok(api(port,ROUTE,headers=auth,host=host))['channels'])
            print('PASS: authenticated bank settings; both opt-ins default off, per-channel save on reload, revocation invalidates stale requests. All traffic loopback.')


if __name__ == '__main__':
    main()
