"""Optional Chromium end-to-end for desktop/phone consent; all browser traffic is loopback."""
import http.client
import os
from pathlib import Path
import sqlite3
import time
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright
from subscription_renewals_live import DAY, MERCHANT, ROOT, environment, merchant, run


def check():
    binary=Path(os.environ.get('VELORA_HOST_TEST_BINARY',ROOT/'target/debug/velora-server'))
    with environment(binary) as env:
        with sqlite3.connect(env['SQLITE_PATH'],isolation_level=None) as db:
            db.execute('PRAGMA foreign_keys=ON');db.execute('PRAGMA recursive_triggers=ON')
            seller=merchant(db,98,1500,int(time.time())+DAY)
        with run(binary,env) as port,sync_playwright() as pw:
            browser=pw.chromium.launch(executable_path=os.environ.get('VELORA_CHROMIUM_BINARY'),args=['--disable-background-networking'])
            for width,height in [(1440,900),(390,844)]:
                ctx=browser.new_context(viewport={'width':width,'height':height})
                def loopback(route):
                    req=route.request; url=urlsplit(req.url)
                    if url.hostname!=MERCHANT:raise AssertionError('unexpected network destination')
                    h={k:v for k,v in req.all_headers().items() if k not in ('accept-encoding','connection','content-length','host')}
                    h.update({'Host':MERCHANT,'Accept-Encoding':'identity'})
                    conn=http.client.HTTPConnection('127.0.0.1',port,timeout=10)
                    try:
                        conn.request(req.method,url.path+('?' + url.query if url.query else ''),body=req.post_data_buffer,headers=h)
                        resp=conn.getresponse();data=resp.read()
                        route.fulfill(status=resp.status,body=data,headers={k:v for k,v in resp.getheaders() if k.lower() not in ('content-length','connection','transfer-encoding')})
                    finally:conn.close()
                ctx.route('**/*',loopback)
                ctx.add_cookies([dict(name='__Host-velora_session',value=seller['token'],domain=MERCHANT,path='/',secure=True,httpOnly=True,sameSite='Lax')])
                page=ctx.new_page();errors=[]
                page.on('pageerror',lambda e:errors.append(str(e)))
                page.goto('https://'+MERCHANT+'/#terminals')
                page.get_by_role('button',name='Подписки на тарифы',exact=True).click(timeout=10000)
                page.get_by_role('button',name='Настроить автопродление',exact=True).click()
                confirm=page.get_by_role('button',name='Разрешить автопродление',exact=True)
                check=page.get_by_role('checkbox');assert not check.is_checked() and confirm.is_disabled()
                check.check();page.get_by_role('combobox').select_option('2')
                assert not check.is_checked() and confirm.is_disabled()
                assert '30,00 VLR' in page.get_by_role('dialog').inner_text()
                assert page.get_by_role('dialog').evaluate('(d)=>d.scrollWidth<=d.clientWidth+1')
                screenshot=os.getenv('VELORA_RENEWAL_SCREENSHOTS')
                if screenshot:
                    dest=Path(screenshot);dest.mkdir(parents=True,exist_ok=True)
                    page.screenshot(path=str(dest/('renewal-consent-'+str(width)+'.png')))
                check.check();confirm.click()
                page.get_by_role('button',name='Отключить автопродление',exact=True).click()
                page.get_by_role('button',name='Отключить автопродление',exact=True).click()
                page.get_by_text('Автопродление: Отключено владельцем',exact=True).wait_for()
                assert not errors,errors
                ctx.close()
            browser.close()
        with sqlite3.connect(env['SQLITE_PATH']) as db:
            assert db.execute('SELECT count(*) FROM tariff_subscription_charges').fetchone()==(1,)
            assert db.execute("SELECT count(*) FROM subscription_renewal_ends WHERE status='revoked'").fetchone()==(2,)
    print('PASS: real desktop and phone owner consent, amount cap, reconfirmation on change, no immediate debit, revoke')


if __name__=='__main__':check()
