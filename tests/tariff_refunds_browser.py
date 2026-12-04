"""Merchant sees real virtual tariff collections/returns through the production router."""
import http.client
import json
import os
from pathlib import Path
import secrets
import sqlite3
import time
from urllib.parse import urlsplit
from uuid import uuid4

from playwright.sync_api import expect, sync_playwright

from control_center_live import TEST_TELEGRAM
from control_center_live import BANK, PREFIX, SESSION, admin_step_up, api, attach_test_telegram, bank_cookie, ok, signed_telegram
from mfa_smoke import totp
from subscription_renewals_live import DAY, MERCHANT, ROOT, environment, merchant, run


def proxy_loopback(context, port, wanted_host):
    def handle(route):
        request = route.request
        url = urlsplit(request.url)
        if wanted_host == BANK and request.url == "https://telegram.org/js/telegram-web-app.js":
            route.fulfill(content_type="application/javascript",
                          body="window.Telegram={WebApp:{ready(){},initData:"+json.dumps(signed_telegram())+"}};")
            return
        assert url.hostname == wanted_host, "unexpected external network destination"
        headers = {k: v for k, v in request.all_headers().items()
                   if k not in ("accept-encoding", "connection", "content-length", "host")}
        headers.update({"Host": wanted_host, "Accept-Encoding": "identity"})
        conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
        try:
            conn.request(request.method, url.path + ("?" + url.query if url.query else ""),
                         body=request.post_data_buffer, headers=headers)
            response = conn.getresponse()
            route.fulfill(status=response.status, body=response.read(), headers={
                k: v for k, v in response.getheaders()
                if k.lower() not in ("content-length", "connection", "transfer-encoding")})
        finally:
            conn.close()
    context.route("**/*", handle)


def check():
    binary = Path(os.environ.get("VELORA_HOST_TEST_BINARY", ROOT / "target/debug/velora-server"))
    profile = {"username": "qa_refunds_browser", "password": secrets.token_hex(18)}
    with environment(binary) as env:
        with run(binary, env) as port:
            token = ok(api(port, "/api/v1/auth/register", profile))["token"]
            auth = {"Authorization": "Bearer " + token}
            setup = ok(api(port, "/api/v1/security/mfa/begin", {"password": profile["password"]}, headers=auth))
            used = int(time.time()) // 30
            ok(api(port, "/api/v1/security/mfa/confirm", {"code": totp(setup["secret"], used)}, headers=auth))
        owner = attach_test_telegram(env["SQLITE_PATH"], profile["username"])
        with sqlite3.connect(env["SQLITE_PATH"], isolation_level=None) as db:
            db.execute("PRAGMA foreign_keys=ON")
            db.execute("PRAGMA recursive_triggers=ON")
            now = int(time.time())
            oldest_end = now + DAY - 26*7*DAY
            seller = merchant(db, 101, 1500, oldest_end)
            actor, = db.execute(
                "SELECT actor_id FROM tariff_subscription_charges WHERE subscription_id=?", (seller["sub"],)
            ).fetchone()
            for index in range(26):
                due = oldest_end + index*7*DAY
                db.create_function("unixepoch", 0, lambda value=due: value)
                charge = str(uuid4())
                db.execute(
                    "INSERT INTO tariff_subscription_charges(id,subscription_id,actor_id,idempotency_key,due_at,"
                    "amount_minor,paid_from,paid_until,reason) VALUES(?,?,?,?,?,1500,?,?,?)",
                    (charge, seller["sub"], actor, str(uuid4()), due, due, due + 7*DAY, "Тестовый взнос"),
                )
            db.create_function("unixepoch", 0, lambda: now)
        with run(binary, {**env, "TELEGRAM_OWNER_ID": str(TEST_TELEGRAM)}) as port:
            status, _, cookie = admin_step_up(port, {
                "password": profile["password"], "code": totp(setup["secret"], used+1),
                "init_data": signed_telegram(),
            })
            assert status == 200 and cookie, status
            admin = cookie.split(";", 1)[0].split("=", 1)[1]
            why = "Служебное основание тестового возврата"
            with sync_playwright() as runtime:
                browser = runtime.chromium.launch(executable_path=os.environ.get("VELORA_CHROMIUM_BINARY"),
                                                  args=["--no-sandbox", "--disable-background-networking"])
                console = browser.new_context(viewport={"width":1366,"height":920})
                proxy_loopback(console, port, BANK)
                console.add_cookies([{"name": SESSION, "value": admin, "domain": BANK, "path": "/",
                                      "secure": True, "httpOnly": True, "sameSite": "None"}])
                ctrl = console.new_page()
                ctrl.goto("https://" + BANK + "/mini?view=control")
                ctrl.get_by_role("button", name="Экономика", exact=True).click()
                ctrl.get_by_role("button", name="Подписки на тарифы", exact=True).click()
                ctrl.get_by_text("Test 101", exact=True).click()
                ctrl.get_by_role("button", name="Вернуть взнос подписки", exact=True).click()
                ctrl.get_by_role("combobox", name="Взнос для возврата").select_option(charge)
                ctrl.get_by_label("Сумма возврата, VLR", exact=True).fill("3,75")
                ctrl.get_by_label("Основание", exact=True).fill(why)
                ctrl.get_by_role("button", name="Проверить действие", exact=True).click()
                expect(ctrl.get_by_text("3,75 SIM:VLR", exact=True)).to_be_visible()
                ctrl.get_by_role("button", name="Подтвердить и выполнить", exact=True).click()
                expect(ctrl.locator("#notice")).to_contain_text("Выполнено")
                console.close()
                meta = ok(api(port, f"/api/v1/network/merchants/{seller['merchant']}/subscriptions",
                              headers=bank_cookie(seller["token"]), host=MERCHANT))
                assert why not in json.dumps(meta, ensure_ascii=False)
                for width, height in ((1440, 900), (390, 844)):
                    context = browser.new_context(viewport={"width": width, "height": height})
                    proxy_loopback(context, port, MERCHANT)
                    context.add_cookies([{"name": "__Host-velora_session", "value": seller["token"],
                                          "domain": MERCHANT, "path": "/", "secure": True, "httpOnly": True}])
                    page = context.new_page()
                    errors = []
                    page.on("pageerror", lambda e: errors.append(str(e)))
                    page.goto("https://" + MERCHANT + "/#terminals")
                    page.get_by_role("button", name="Подписки на тарифы", exact=True).click()
                    page.get_by_text("История взносов (27)", exact=True).click()
                    expect(page.get_by_text("Возвращено: 3,75 VLR", exact=True)).to_be_visible()
                    expect(page.get_by_text("15,00 VLR", exact=True)).to_have_count(25)
                    expect(page.get_by_text("Ручной взнос", exact=True)).to_have_count(25)
                    older = page.get_by_role("button", name="Показать более ранние взносы", exact=True)
                    older.click()
                    expect(page.get_by_text("Все взносы загружены.", exact=True)).to_be_attached()
                    expect(page.get_by_text("Ручной взнос", exact=True)).to_have_count(27)
                    expect(older).to_be_hidden()
                    assert page.get_by_role("dialog").evaluate("(d)=>d.scrollWidth<=d.clientWidth+1")
                    assert not errors, errors
                    if folder := os.environ.get("VELORA_REFUND_SHOTS"):
                        destination = Path(folder)
                        destination.mkdir(parents=True, exist_ok=True)
                        page.get_by_text("Возвращено: 3,75 VLR", exact=True).scroll_into_view_if_needed()
                        page.screenshot(path=str(destination / f"tariff-refund-{width}.png"))
                    context.close()
                browser.close()
    print("PASS: tariff partial refund and all 27 installments visible in Merchant on PC/phone, no internal reason")


if __name__ == "__main__":
    check()
