"""Browser interactions against the real Rust router and a disposable SQLite DB."""
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time

from playwright.sync_api import expect, sync_playwright

from control_center_live import TEST_TELEGRAM
from control_center_live import ROOT, SESSION, TEST_BOT, api, attach_test_telegram, ok, run, signed_telegram
from mfa_smoke import totp


def main():
    binary = Path(os.getenv('VELORA_HOST_TEST_BINARY', ROOT/'target/debug/velora-server'))
    chromium = os.getenv('CHROMIUM_PATH')
    with tempfile.TemporaryDirectory(prefix='velora-qa-control-browser-') as tmp:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0))
            port = sock.getsockname()[1]
        host = f'localhost:{port}'
        base = f'http://{host}'
        db_path = str(Path(tmp)/'control.sqlite3')
        env = dict(PATH=os.environ['PATH'],APP_ENV='development',APP_BIND=f'127.0.0.1:{port}',
                   SQLITE_PATH=db_path,ALLOWED_HOSTS=host,VELORA_LOG_HTTP='false',
                   VELORA_MFA_KEY=secrets.token_hex(32),TELEGRAM_BOT_TOKEN=TEST_BOT,
                   TELEGRAM_MINI_ORIGIN='https://'+host,VELORA_TELEGRAM_POLLING='0')
        subprocess.run([binary,'--init'],env=env,check=True,timeout=30)
        owner = {'username':'owner_console_browser','password':secrets.token_hex(18)}
        visitor = {'username':'visitor_console_browser','password':secrets.token_hex(18)}
        with run(binary,env):
            initial = ok(api(port,'/api/v1/auth/register',owner,host=host))['token']
            ok(api(port,'/api/v1/auth/register',visitor,host=host))
            auth = {'Authorization':'Bearer '+initial}
            source = ok(api(port,'/api/v1/me',headers=auth,host=host))['accounts'][0]['id']
            enrollment = ok(api(port,'/api/v1/security/mfa/begin',{'password':owner['password']},headers=auth,host=host))
            counter = int(time.time())//30
            secret = enrollment['secret']
            first = totp(secret,counter)
            ok(api(port,'/api/v1/security/mfa/confirm',{'code':first},headers=auth,host=host))
        owner_id=attach_test_telegram(db_path,owner['username'])

        with run(binary,{**env,'TELEGRAM_OWNER_ID': str(TEST_TELEGRAM)}), sync_playwright() as pw:
            with pw.chromium.launch(executable_path=chromium, headless=True, args=['--no-sandbox']) as browser:
                context = browser.new_context(viewport={'width':1366,'height':920}, device_scale_factor=1)
                page = context.new_page()
                errors = []
                page.on('pageerror', lambda error: errors.append(str(error)))
                sdk='https://telegram.org/js/telegram-web-app.js'
                assert page.request.get(base+'/control').status==404
                page.route(sdk,lambda route:route.fulfill(body="window.Telegram={WebApp:{initData:''}}",content_type="application/javascript"))
                assert page.goto(base+'/mini/control').status == 404
                expect(page.get_by_role('heading',name='Страница не найдена')).to_be_visible()
                expect(page.locator('#access')).not_to_be_attached()
                page.unroute(sdk)
                init=signed_telegram()
                page.route(sdk,lambda route:route.fulfill(body="window.Telegram={WebApp:{ready(){},initData:"+json.dumps(init)+"}}",content_type="application/javascript"))
                # Start in the read-only Mini App and open the server-authorized entry.
                page.goto(base+'/mini?view=read')
                menu=page.get_by_role('button',name='Админ-панель')
                expect(menu).to_be_visible(timeout=7000)
                menu.click()
                expect(page.locator('#access')).to_be_visible(timeout=7000)
                root_page=page
                frame_mode=os.getenv('VELORA_CONTROL_TEST_TELEGRAM_FRAME')=='1'
                if frame_mode:
                    host_page='https://web.telegram.org/velora-local-fixture'
                    root_page.route(host_page,lambda route:route.fulfill(
                        content_type='text/html',body='<iframe style="width:100%;height:100vh;border:0" id="velora-frame" src="'+base+'/mini?view=control"></iframe>'))
                    root_page.goto(host_page)
                    expect(root_page.frame_locator('#velora-frame').locator('#access')).to_be_visible(timeout=7000)
                    page=root_page.frame(url=base+'/mini/control')
                    assert page is not None
                else:
                    page.goto(base+'/mini/control')
                expect(page.locator('#access')).to_be_visible(timeout=5000)
                page.locator('#access-password').fill(owner['password'])
                fresh = totp(secret,counter+1)
                if fresh == first:
                    time.sleep(31)
                    fresh = totp(secret,counter+2)
                page.locator('#access-code').fill(fresh)
                page.locator('#authorize').click()
                expect(page.locator('#actor-name')).to_have_text(owner['username'],timeout=6000)
                auth_cookie=next((c for c in context.cookies() if c['name']==SESSION),{})
                assert auth_cookie.get('httpOnly') and auth_cookie.get('secure') and auth_cookie.get('sameSite')=='None'
                if frame_mode:
                    assert auth_cookie.get('partitionKey') in ('https://telegram.org','https://web.telegram.org')
                assert init not in page.url
                assert init not in str(page.evaluate('({...localStorage,...sessionStorage})'))
                nav=page.locator('#nav')
                section=nav.get_by_role('button',name='Пользователи',exact=True)
                if not section.is_visible():
                    nav.get_by_role('button',name='Участники').click()
                section.click()
                expect(page.locator('#title')).to_have_text('Пользователи')
                row = page.get_by_text(visitor['username'], exact=True)
                expect(row).to_be_visible()
                row.click()
                expect(page.locator('#drawer')).to_be_visible()
                expect(page.locator('#detail').get_by_text(visitor['username'], exact=True).first).to_be_visible()
                page.locator('#close-detail').click()
                expect(page.locator('#drawer')).not_to_be_visible()
                shots = os.environ.get('VELORA_CONTROL_SHOTS')
                if shots:
                    Path(shots).mkdir(parents=True,exist_ok=True)
                    root_page.screenshot(path=str(Path(shots)/'control-live-desktop.png'), full_page=True)
                # Go through the actual expense UI: maker's request is pending,
                # not an instantaneous adjustment, and the maker cannot review it.
                expense = nav.get_by_role('button',name='Операционные расходы',exact=True)
                if not expense.is_visible():
                    nav.get_by_role('button',name='Эксплуатация',exact=True).click()
                expense.click()
                page.get_by_role('button',name='Пополнить бюджет из своих средств',exact=True).click()
                fields=page.locator('#detail')
                fields.get_by_label('ID своего депозитного счёта для взноса').fill(source)
                fields.get_by_label('Сумма в минимальных единицах валюты счёта').fill('1200')
                fields.get_by_label('Номер документа',exact=False).fill('UI-TEST-1')
                fields.get_by_label('Основание',exact=True).fill('Проверка интерфейса на тестовом счёте')
                fields.get_by_role('button',name='Проверить действие').click()
                expect(fields.get_by_text('UI-TEST-1',exact=True)).to_be_visible()
                fields.get_by_role('button',name='Отправить на проверку').click()
                expect(page.locator('#drawer')).not_to_be_visible()
                expect(page.locator('#notice')).to_have_text('Заявка ожидает подтверждения другого администратора. Средства не перемещены.')
                expect(page.get_by_text('UI-TEST-1',exact=True)).to_be_visible()
                if shots:
                    root_page.screenshot(path=str(Path(shots)/'control-pending-notice-desktop.png'), full_page=True)
                page.get_by_text('UI-TEST-1',exact=True).click()
                expect(fields.get_by_text('UI-TEST-1',exact=True)).to_be_visible()
                assert not fields.locator('button').all(), 'maker should not see review actions'
                if shots:
                    root_page.screenshot(path=str(Path(shots)/'control-operating-request-desktop.png'), full_page=True)
                page.locator('#close-detail').click()
                nav.get_by_role('button',name='Отчётность',exact=True).click()
                expect(page.locator('#list-body')).to_contain_text('Это не полная прибыль бизнеса.')
                expect(page.get_by_role('button',name='Скачать CSV')).to_be_visible()
                root_page.set_viewport_size({'width':390,'height':844})
                expect(page.locator('#open-nav')).to_be_visible()
                page.locator('#open-nav').click()
                expect(page.locator('#nav-dialog')).to_be_visible()
                page.locator('#close-nav').click()
                expect(page.locator('#nav-dialog')).not_to_be_visible()
                assert page.evaluate('document.documentElement.scrollWidth <= window.innerWidth')
                if shots:
                    root_page.screenshot(path=str(Path(shots)/'control-live-mobile.png'), full_page=True)
                assert not errors, errors
    print('PASS: real Chromium with password+TOTP, participant drilldown, maker-only expense request and narrow navigation')


if __name__ == '__main__':
    main()
