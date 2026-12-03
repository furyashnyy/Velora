#!/usr/bin/env python3
"""Local owner-recovery integration with synthetic Telegram initData; no real accounts."""
import hashlib
import hmac
import json
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.parse import urlencode

from playwright.sync_api import sync_playwright

BIN = Path(__file__).resolve().parents[1] / "target/debug/velora-server"
BOT = "555555:" + "fixture-not-a-real-telegram-bot-secret"
EMAIL = "owner@example.test"


def mini_init(tid):
    data = {"auth_date": str(int(time.time())),
            "user": json.dumps({"id": tid, "first_name": "Fixture"})}
    check = "\n".join(f"{key}={value}" for key, value in sorted(data.items()))
    key = hmac.new(b"WebAppData", BOT.encode(), hashlib.sha256).digest()
    data["hash"] = hmac.new(key, check.encode(), hashlib.sha256).hexdigest()
    return urlencode(data)


def run():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    authority = f"127.0.0.1:{port}"
    origin = f"http://{authority}"
    with TemporaryDirectory(prefix="velora-owner-login-") as directory, sync_playwright() as pw:
        db = Path(directory) / "fixture.sqlite3"
        env = {"PATH": os.environ.get("PATH", ""), "APP_ENV": "development", "SQLITE_PATH": str(db),
               "APP_BIND": authority, "ALLOWED_HOSTS": authority, "TELEGRAM_MINI_ORIGIN": f"https://{authority}",
               "TELEGRAM_OWNER_IDS": "123456789", "TELEGRAM_ADMIN_IDS": "987654321",
               "TELEGRAM_BOT_TOKEN": BOT, "VELORA_OWNER_RECOVERY": "1"}
        subprocess.run([BIN, "--init"], cwd=directory, env=env, check=True, stdout=subprocess.DEVNULL)
        with subprocess.Popen([BIN], cwd=directory, env=env, stdout=subprocess.DEVNULL) as server:
            try:
                exercise(pw, origin, db, server)
            finally:
                server.terminate()
    print("Owner recovery: actual admin UI, scoped code, web sign-in, same-origin and no replay.")


def exercise(pw, origin, db, server):
    api = pw.request.new_context(base_url=origin)
    for _ in range(100):
        assert server.poll() is None
        try:
            if api.get("/healthz", timeout=250).ok:
                break
        except Exception:
            pass
        time.sleep(.05)
    else:
        raise RuntimeError("Server did not start")

    username = "fixture_owner"
    r = api.post("/api/v1/auth/register", data={"username": username, "password": "a fixture-only password"})
    assert r.ok, r.text()
    with sqlite3.connect(db) as conn:
        conn.execute("UPDATE users SET email=?, email_verified=1 WHERE username=?", (EMAIL, username))
        conn.execute("INSERT INTO telegram_links(user_id,telegram_id) SELECT id,123456789 FROM users WHERE username=?", (username,))
    delegated = api.post("/api/v1/mini/admin/exchange", data={"init_data": mini_init(987654321)})
    assert delegated.ok, delegated.text()
    recovery = "/api/v1/mini/admin/recovery"
    assert api.post(recovery, data={"confirm": True}).status == 401
    assert api.post(recovery, data={"confirm": True},
                    headers={"Authorization": "Bearer " + delegated.json()["token"]}).status == 403
    browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM_PATH"), args=["--no-sandbox"])
    context = browser.new_context(viewport={"width": 390, "height": 844}, reduced_motion="reduce")
    context.route("https://telegram.org/js/telegram-web-app.js", lambda route: route.fulfill(
        content_type="application/javascript",
        body="window.Telegram={WebApp:{initData:"+json.dumps(mini_init(123456789))+",ready(){},expand(){}}};"))
    admin = context.new_page()
    admin.goto(origin + "/mini?view=admin")
    button = admin.get_by_role("button", name="Создать код")
    button.wait_for()
    out = os.environ.get("RECOVERY_SCREENSHOTS")
    if out:
        Path(out).mkdir(parents=True, exist_ok=True)
        admin.screenshot(path=str(Path(out) / "admin-recovery-mobile.png"))
    page = context.new_page()
    page.goto(origin + "/bank")
    page.locator('#auth .rev-screen[data-screen="welcome"] [data-auth-go="login"]').click()
    page.locator("#login-email").fill(EMAIL)
    page.locator('[data-auth-action="login-email"]').click()
    page.locator("#owner-recovery-tab").click()
    page.locator("#owner-recovery-code").wait_for()
    if out:
        page.screenshot(path=str(Path(out) / "bank-recovery-mobile.png"))
    with admin.expect_response(lambda response: response.url.endswith(recovery)) as issued:
        button.click()
    assert issued.value.ok, issued.value.text()
    response = issued.value.json()
    assert response["expires_in"] == 30
    code = response["code"]
    data = {"email": EMAIL, "recovery_code": code}
    sign_in = "/api/v1/auth/browser/recovery"
    assert api.post(sign_in, data=data, headers={"Origin": "https://other.example.test"}).status == 403
    assert api.post(sign_in, data={**data, "email": "wrong@example.test"}, headers={"Origin": origin}).status == 401
    page.locator("#owner-recovery-code").fill(code)
    with page.expect_response(lambda response: response.url.endswith(sign_in)) as signed:
        page.locator('#auth .rev-screen[data-screen="owner-recovery"] button[type=submit]').click()
    assert signed.value.ok, signed.value.text()
    page.locator("#dashboard").wait_for()
    cookies = [c for c in context.cookies() if c["name"] == "__Host-velora_session"]
    assert len(cookies) == 1 and cookies[0]["httpOnly"] and cookies[0]["secure"]
    # Fetch through Chromium: Playwright APIRequestContext applies different
    # Secure-cookie rules than Chrome on an HTTP loopback origin.
    me = page.evaluate("async () => { const r = await fetch('/api/v1/me'); return [r.status, await r.json()]; }")
    assert me[0] == 200 and me[1]["username"] == username, me
    assert api.post(sign_in, data=data, headers={"Origin": origin}).status == 401
    with sqlite3.connect(db) as conn:
        actions = conn.execute("SELECT action FROM owner_recovery_events ORDER BY seq").fetchall()
        assert actions == [("owner_recovery_issued",), ("owner_recovery_used",)]
    browser.close()


if __name__ == "__main__":
    run()
