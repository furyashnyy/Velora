"""Browser regression for the terminal's virtual receipt; no services contacted."""
import os
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / "apps/web"
OUT = os.environ.get("VELORA_RECEIPT_SCREENSHOTS")
PAYMENT_ID = "c089832e-329f-482a-80c5-3442832e1418"
PAYMENT = {
    "id": PAYMENT_ID,
    "status": "captured",
    "amount_minor": "22500",
    "fee_minor": "450",
    "description": "Оплата по счёту",
    "changed_at": "2026-12-03T10:00:00Z",
    "currency": "SIM:VLR",
    "bank": {"id": "velora", "name": "Velora Bank"},
}
CONTEXT = {"merchant": "Торговая точка Velora", "terminal": "Касса № 2", "currency": "VLR"}


def row(page, label):
    return page.locator("#pos-result .vpr-row").filter(has=page.get_by_text(label, exact=True)).locator("dd")


def render(page, payment, context=None):
    page.evaluate(
        """([payment, context]) => {
          window.VeloraReceipt.render(payment, {
            ...context, onPrint: () => { window.virtualPrints++; },
          });
        }""",
        [payment, {**CONTEXT, **(context or {})}],
    )


def capture(page, name):
    if OUT:
        path = Path(OUT)
        path.mkdir(parents=True, exist_ok=True)
        page.locator("#pos-result").screenshot(path=str(path / name), animations="disabled")


def main():
    with sync_playwright() as browser_api:
        browser = browser_api.chromium.launch(
            executable_path=os.environ.get("CHROMIUM_PATH"), args=["--no-sandbox"]
        )
        page = browser.new_page(viewport={"width": 390, "height": 844}, reduced_motion="no-preference")
        page.set_content("""<!doctype html><html lang="ru"><body style="background:#111018;font:16px system-ui;margin:12px">
          <style>* { box-sizing: border-box }</style>
          <section id="pos-result" hidden></section><div id="print-only"></div>
          <script>window.virtualPrints = 0;</script></body></html>""")
        page.add_style_tag(path=WEB / "terminal-receipt.css")
        page.add_script_tag(path=WEB / "terminal-receipt.js")
        render(page, PAYMENT)
        expect(page.get_by_role("heading", name="Оплачено")).to_be_visible()
        expect(page.locator(".vpr-bank-name")).to_have_text("Velora Bank")
        expect(page.locator(".vpr-bank-symbol")).to_have_count(1)
        expect(row(page, "Сумма")).to_have_text("225,00 VLR")
        expect(row(page, "Комиссия")).to_have_text("4,50 VLR")
        expect(row(page, "ID платежа")).to_have_text(PAYMENT_ID)
        assert page.locator(".vpr-paper").evaluate("el => getComputedStyle(el).animationName") == "vpr-feed"
        assert page.locator(".vpr-paper").evaluate("el => el.clientWidth") < 300
        assert page.evaluate("window.virtualPrints") == 0
        capture(page, "thermal-paid-mobile.png")
        page.get_by_role("button", name="Распечатать").click()
        assert page.evaluate("window.virtualPrints") == 1

        # The print projection reuses the actual paper structure and facts.
        page.evaluate(
            """([payment, context]) => {
               document.querySelector('#print-only').append(window.VeloraReceipt.buildPaper(payment, context));
               const a = document.querySelector('#pos-result .vpr-paper');
               const b = document.querySelector('#print-only .vpr-paper');
               if (!a.isEqualNode(b)) throw new Error('printed paper differs from screen paper');
               b.remove();
            }""",
            [PAYMENT, CONTEXT],
        )

        page.emulate_media(reduced_motion="reduce")
        render(page, {**PAYMENT, "status": "authorized", "fee_minor": None})
        expect(page.get_by_role("heading", name="Средства в резерве")).to_be_visible()
        expect(page.get_by_role("button", name="Распечатать")).to_have_count(0)
        expect(row(page, "Комиссия")).to_have_text("—")
        assert page.locator(".vpr-paper").evaluate("el => getComputedStyle(el).animationName") == "none"
        render(page, {**PAYMENT, "status": "cancelled", "fee_minor": None,
                      "bank": {"id": "test-bank", "name": "Северный Банк"}, "currency": "SIM:LND"})
        expect(page.get_by_role("heading", name="Отменено")).to_be_visible()
        expect(row(page, "ID платежа")).to_have_text(PAYMENT_ID)
        expect(row(page, "Сумма")).to_have_text("225,00 LND")
        expect(page.locator(".vpr-bank-name")).to_have_text("Северный Банк")
        expect(page.locator(".vpr-bank-initials")).to_have_text("СБ")
        capture(page, "thermal-cancelled-mobile.png")

        render(page, None, {"uncertain": True, "message": "<b>Сервер не ответил</b>", "amount_minor": "22500"})
        expect(page.get_by_role("heading", name="Результат не подтверждён")).to_be_visible()
        expect(row(page, "Запрошено")).to_have_text("225,00 VLR")
        expect(row(page, "Комиссия")).to_have_text("—")
        expect(row(page, "ID платежа")).to_have_text("—")
        expect(page.locator(".vpr-note")).to_have_text("<b>Сервер не ответил</b>")
        expect(page.locator(".vpr-note b")).to_have_count(0)
        expect(page.get_by_role("button", name="Распечатать")).to_have_count(0)
        capture(page, "thermal-unconfirmed-mobile.png")
        render(page, None, {"offline": True})
        expect(page.get_by_role("heading", name="Нет связи с сервером")).to_be_visible()
        page.get_by_role("button", name="Закрыть").click()
        expect(page.locator("#pos-result")).to_be_hidden()
        page.set_viewport_size({"width": 1280, "height": 860})
        render(page, PAYMENT)
        capture(page, "thermal-paid-desktop.png")
        render(page, {**PAYMENT, "status": "unrecognized"})
        expect(page.get_by_role("heading", name="Результат не подтверждён")).to_be_visible()
        expect(page.get_by_role("button", name="Распечатать")).to_have_count(0)
        page.set_viewport_size({"width": 320, "height": 640})
        render(page, PAYMENT)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        browser.close()
    print("Thermal receipt passes: status truth, dynamic bank/currency, fee, shared print layout and reduced motion.")


if __name__ == "__main__":
    main()
