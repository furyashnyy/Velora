"""Disposable Rust/SQLite and Chromium test for chartering and issuing a currency."""
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.request import urlopen
from uuid import uuid4

from playwright.sync_api import sync_playwright
import smoke
from smoke import make, ok, req

ROOT = Path(__file__).resolve().parents[1]
SERVER = Path(os.environ.get("VELORA_BIN", str(ROOT / "target/debug/velora-server"))).resolve()


def key():
    return str(uuid4())


def exercise(base, host, db):
    smoke.BASE = base
    regulator, _, regulator_data = make()
    proposer, _, proposer_data = make()
    reviewer, _, reviewer_data = make()
    beneficiary, _, beneficiary_data = make()
    with sqlite3.connect(db) as conn:
        conn.execute("INSERT INTO regulator_members(user_id) SELECT id FROM users WHERE username=?",
                     (regulator_data["username"],))
    code = "AUR"
    currency = "SIM:" + code
    body = {"code": code, "currency_name": "Аур", "bank_name": "ЦБ Аурии", "proposer": proposer_data["username"],
            "reviewer": reviewer_data["username"], "daily_issue_cap_minor": "10000"}
    assert req("/central-banks", body, proposer, key())[0] == 403
    screenshot_dir = os.environ.get("VELORA_CURRENCY_SCREENSHOTS")
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM_PATH"))
        ctx = browser.new_context(viewport={"width": 390, "height": 844}, has_touch=True, is_mobile=True,
                                  reduced_motion="reduce")
        ctx.add_cookies([{"name": "__Host-velora_session", "value": regulator, "url": f"https://{host}/",
                          "httpOnly": True, "secure": True, "sameSite": "Lax"}])
        page = ctx.new_page()
        page.set_default_timeout(10000)
        page.add_init_script("localStorage.setItem('velora-lang','ru')")
        page.on("dialog", lambda dialog: dialog.accept())
        page.goto(base + "/bank")
        page.locator("#dashboard:not([hidden])").wait_for()
        page.locator("#dashboard [data-go=economy]:visible").first.click()
        page.locator("[data-go=monetary]:visible").first.click()
        panel = page.locator("#cb-registry")
        panel.wait_for()
        panel.locator("summary").click()
        values = {**body, "cap": "100,00"}
        for k, v in values.items():
            if k != "daily_issue_cap_minor":
                panel.locator(f'input[name="{k}"]').fill(v)
        with page.expect_response(lambda r: r.url.endswith("/api/v1/central-banks") and r.request.method == "POST") as result:
            panel.get_by_role("button", name="Создать валюту и ЦБ").click()
        response = result.value
        assert response.ok, response.text()
        assert response.request.post_data_json == body
        created = response.json()
        assert created["currency"] == currency and not created["replayed"]
        assert ok("/central-banks", body, regulator, response.request.headers["idempotency-key"])["replayed"]
        page.locator("#cb-summary").get_by_text("Денежная база", exact=True).wait_for()
        assert page.locator("#cb-select").input_value() == created["cb"]
        if screenshot_dir:
            out = Path(screenshot_dir)
            out.mkdir(parents=True, exist_ok=True)
            page.screenshot(path=str(out / "currency-charter-mobile.png"), full_page=True)
        page.evaluate("show('fx')")
        page.locator("#fx-wallets").get_by_text("Аур · AUR", exact=True).wait_for()
        ctx.close()
        browser.close()

    assert any(item["code"] == currency for item in ok("/catalog")["currencies"])
    cb = created["cb"]
    assert ok("/central-banks/" + cb)["summary"]["can_issue_to_wallet"]
    assert ok("/central-banks/" + cb)["summary"]["monetary_base_minor"] == "0"
    beneficiary_wallet = ok("/fx/wallets", {"currency": currency}, beneficiary)["id"]
    proposal = {"kind": "issue", "expected_version": 1, "amount_minor": "2500",
                "reason": "Тестовый выпуск в новый валютный счёт", "recipient": beneficiary_data["username"]}
    governance = "/central-banks/" + cb + "/governance"
    item = ok(governance, proposal, proposer, key())
    assert ok(governance, token=reviewer)["items"][0]["recipient"] == beneficiary_data["username"]
    decision = "/central-banks/" + cb + "/proposals/" + item["id"] + "/decision"
    yes = {"decision": "approve", "reason": "Проверен новый счёт"}
    assert req(decision, yes, proposer)[0] >= 400
    ok(decision, yes, reviewer)

    def balance(token):
        return next(int(a["balance_minor"]) for a in ok("/me", token=token)["accounts"] if a["currency"] == currency)

    assert balance(beneficiary) == 2500
    assert ok("/central-banks/" + cb)["summary"]["issued_minor"] == "2500"
    ok("/fx/wallets", {"currency": currency}, reviewer)
    card_id = ok("/cards", {"design": "lilac", "network": "velora", "currency": "SIM:VLR", "bank": "velora",
                           "multicurrency": True}, reviewer, key())["id"]
    number = ok("/cards/" + card_id, token=reviewer)["card"]["number"]
    quote = ok("/transfers/quote", {"from_id": beneficiary_wallet, "card_number": number, "amount_minor": "400"}, beneficiary)
    assert quote["currency"] == currency
    ok("/transfers", {"quote_id": quote["options"][0]["quote_id"]}, beneficiary, key())
    assert balance(beneficiary) == 2100 and balance(reviewer) == 400
    with urlopen(base) as r:
        html = r.read().decode()
        assert "<strong>AUR</strong>" in html and "ЦБ Аурии" in html
    print("PASS: browser charter, regulator check, replay, new wallet, two-person issue, card transfer, public registry")


def run():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    host = f"127.0.0.1:{port}"
    base = f"http://{host}"
    with TemporaryDirectory(prefix="velora-currency-ui-") as directory:
        db = Path(directory) / "currency.sqlite3"
        env = dict(PATH=os.environ.get("PATH", ""), APP_ENV="development", SQLITE_PATH=str(db),
                   APP_BIND=host, ALLOWED_HOSTS=host)
        subprocess.run([SERVER, "--init"], cwd=directory, env=env, check=True)
        with subprocess.Popen([SERVER], cwd=directory, env=env, stdout=subprocess.DEVNULL) as proc:
            try:
                for _ in range(100):
                    assert proc.poll() is None
                    try:
                        with urlopen(base + "/healthz", timeout=.2) as r:
                            if r.status == 200:
                                break
                    except OSError:
                        time.sleep(.05)
                else:
                    raise RuntimeError("local server did not start")
                exercise(base, host, db)
            finally:
                proc.terminate()


if __name__ == "__main__":
    run()
