#!/usr/bin/env python3
"""Exercise sandbox artwork, mock-only payment outcomes, and the production CSP."""
import os
import re
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

WEB = Path(__file__).resolve().parents[1] / "apps/web"
OUT = Path(os.environ.get("VELORA_SCREENSHOTS", "/tmp/velora-pay-sandbox-shots"))
ORIGIN = "https://pay.velora.test"
CSP = ("default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; "
       "connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'")
ID = "9a04cc39-c9d2-4858-8374-4af3ec3dfd52"
CONFIRM = f"/api/v1/pay/test/sessions/{ID}/confirm"
ORDER = dict(id=ID, checkout_path=f"/test/{ID}", test_mode=True, status="pending",
             description="Тестовый заказ", amount_minor="2500")


def exercise(browser, mobile):
    context = browser.new_context(
        viewport={"width": 390 if mobile else 1280, "height": 850},
        is_mobile=mobile, has_touch=mobile, reduced_motion="reduce",
    )
    page = context.new_page()
    seen = []
    unexpected = []
    errors = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("console", lambda message: errors.append(message.text) if message.type == "error" else None)
    page.add_init_script("""window.policyErrors = [];
      document.addEventListener('securitypolicyviolation', e => policyErrors.push({
        directive: e.violatedDirective, blocked: e.blockedURI, source: e.sourceFile
      }));""")

    def serve(route):
        req = route.request
        parsed = urlsplit(req.url)
        path = parsed.path
        if not req.url.startswith(ORIGIN + "/"):
            unexpected.append(req.url)
            return route.abort()
        if path in ["/test", f"/test/{ID}"]:
            return route.fulfill(content_type="text/html", body=(WEB / "pay-test.html").read_bytes(),
                                 headers={"content-security-policy": CSP})
        assets = {"/assets/interaction.css": "text/css", "/assets/pay-checkout.css": "text/css",
                  "/assets/pay-test.js": "text/javascript"}
        if path in assets:
            return route.fulfill(content_type=assets[path], body=(WEB / path.rsplit("/", 1)[-1]).read_bytes())
        if path == "/favicon.ico":
            return route.fulfill(status=204)
        if path == "/api/v1/pay/test/sessions":
            assert req.method == "POST"
            assert req.post_data_json == dict(amount_minor="2500", description="Тестовый заказ")
            assert re.fullmatch(r"[a-f\d-]{36}", req.headers["idempotency-key"])
            seen.append(path)
            return route.fulfill(json=ORDER)
        if path == CONFIRM:
            assert req.method == "POST"
            assert req.post_data_json == {"test_card": "VELORA-TEST-0002" if mobile else "VELORA-TEST-0001"}
            seen.append(path)
            return route.fulfill(json={**ORDER, "status": "declined" if mobile else "captured"})
        unexpected.append(req.url)
        route.abort()

    page.route("**/*", serve)
    page.goto(ORIGIN + "/test")
    page.get_by_role("button", name="Создать тестовый счёт").click()
    expect(page.locator("#pay-total")).to_have_text("25,00")
    expect(page.locator(".pay-card-network")).to_have_text("Velora Pay")
    canonical = re.search(r'd="([^"]+)" fill="currentColor"/><path d="([^"]+)" fill="currentColor"',
                          (WEB / "products.js").read_text().split("function cardNetworkMark", 1)[1]).groups()
    assert page.locator(".pay-card-network svg path").evaluate_all(
        'paths => paths.map(path => path.getAttribute("d"))') == list(canonical)
    expect(page.locator(".pay-card small")).to_contain_text("PUBLIC SANDBOX")
    expect(page.locator(".pay-card small")).to_contain_text("Не настоящая карта")
    expect(page.locator(".simulation")).to_have_text("ТЕСТОВЫЙ РЕЖИМ")
    for width in ([320, 390] if mobile else [1280]):
        page.set_viewport_size({"width": width, "height": 850})
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        assert page.locator(".pay-card").evaluate("el => el.scrollWidth <= el.clientWidth")
    page.screenshot(path=OUT / f"pay-sandbox-card-{'mobile' if mobile else 'desktop'}.png", full_page=True)
    if mobile:
        page.locator("#pay-card-select").select_option("VELORA-TEST-0002")
        expect(page.locator(".pay-card strong")).to_have_text("VELORA-TEST-0002")
    page.get_by_role("button", name="Оплатить тестовой картой").click()
    expect(page.locator("#pay-result-title")).to_have_text("Оплата отклонена" if mobile else "Оплата успешна")
    assert page.evaluate("policyErrors") == [], page.evaluate("policyErrors")
    assert not errors, errors
    assert not unexpected, unexpected
    assert seen == ["/api/v1/pay/test/sessions", CONFIRM]
    context.close()


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True, parents=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM_PATH"),
                                     args=["--no-sandbox", "--disable-extensions"])
        for mobile in (False, True):
            exercise(browser, mobile)
        browser.close()
    print("PASS: public Pay sandbox logo and labels, both mocked outcomes, and no CSP violations without extensions")
