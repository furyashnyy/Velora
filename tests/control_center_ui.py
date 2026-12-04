"""Isolated browser contract tests. Run python tests/control_center_ui.py [--screenshots DIR]."""

import argparse
import os
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from playwright.sync_api import expect, sync_playwright

WEB = Path(__file__).resolve().parents[1] / "apps" / "web"
ORIGIN = "https://velora.test"
API = "/api/v1/control"
EXACT = "90071992547409931234"
REVIEW_ID = "0b6c703f-94d0-4209-aba7-273109d46038"
STAMP = 1796360400
COLUMNS = [
    {"key": key, "label": label}
    for key, label in [
        ("id", "Операция"), ("merchant", "Мерчант"), ("amount_minor", "Сумма, мин. ед."),
        ("currency", "Валюта"), ("status", "Статус"), ("created_at", "Создана"),
    ]
]
ACTION = {
    "id": "capture", "label": "Подтвердить списание",
    "fields": [
        {"key": "amount_minor", "label": "Сумма", "type": "number", "required": True},
        {"key": "channel", "label": "Канал", "type": "select", "options": ["web", {"value": "pos", "label": "Терминал"}], "default": "pos"},
        {"key": "expected_version", "label": "Версия", "type": "integer", "required": True},
        {"key": "units", "label": "Количество", "type": "integer", "value": 2},
    ],
}
PAY = {
    "id": "transactions", "label": "Транзакции", "group": "payments", "columns": COLUMNS,
    "filters": [{"key": "status", "label": "Статус", "options": [{"value": "captured", "label": "Списано"}]}],
    "bulk_actions": [{"id": "review", "label": "Проверить выбранные"}],
}
OTHER = [
    ("participants", "users", "Пользователи"), ("participants", "banks", "Банки"),
    ("payments", "cards", "Карты"), ("payments", "fast-pay", "Velora Fast Pay"), ("payments", "acquiring", "Эквайринг"),
    ("payments", "receipts", "Квитанции"), ("payments", "payouts", "Выплаты"), ("payments", "refunds", "Возвраты"),
    ("economy", "treasury", "Казначейство"), ("operations", "incidents", "Инциденты"),
    ("operations", "reports", "Отчёты"), ("control", "settings", "Настройки"),
]
NAMES = ["Линия", "Маяк", "Садовая", "Полюс", "Лист", "Атлас", "Студия 17", "Переулок"]
ROWS = [
    {"id": f"TX-{2408+i:05}", "merchant": name, "amount_minor": str(147800 + i * 8340),
     "currency": "SIM:VLR", "status": ["captured", "authorized", "declined", "captured"][i % 4],
     "created_at": STAMP - i*187}
    for i, name in enumerate((NAMES * 3)[:19])
]
ROWS[-1]["amount_minor"] = EXACT
ROWS[0]["amount_minor"] = "150"


class Fixture:
    def __init__(self):
        self.posts = []
        self.queries = []
        self.boot_count = 0
        self.boot_error = None
        self.next_auth_error = None
        self.action_error = None
        self.list_error = None
        self.empty = False
        self.export = API + "/resources/reports/export"
        self.detail_actions = True
        self.empty_attention = False
        self.review_card = False

    def descriptor(self):
        sections = [PAY]
        for group, key, label in OTHER:
            item = {"id": key, "label": label, "group": group, "columns": COLUMNS[:2]}
            if key == "incidents":
                item["actions"] = [{"id": "register", "label": "Зарегистрировать инцидент"}]
            if key == "reports":
                item["export_url"] = self.export
            sections.append(item)
        return {
            "actor": {"label": "Оператор теста"}, "csrf": "fixture-csrf", "sections": sections,
            "currency_units": {"SIM:VLR": 2},
            "overview": [
                {"label": "Оборот", "value": "248735610", "unit": "minor", "currency": "SIM:VLR", "hint": "За 24 часа"},
                {"label": "Комиссии", "value": "192700", "unit": "minor", "currency": "SIM:RUB", "hint": "За 24 часа"},
                {"label": "Открытые инциденты", "value": 3},
            ],
            "attention": [] if self.empty_attention else [
                {"section": "transactions", "id": REVIEW_ID if self.review_card else ROWS[0]["id"], "label": "Проверка списания", "status": "major", "created_at": STAMP},
                {"section": "incidents", "id": "OPS-816", "label": "Задержка выплаты", "status": "open", "created_at": STAMP-230},
                {"section": "hidden", "id": "h", "label": "Недоступная запись", "status": "pending", "created_at": STAMP},
            ],
        }

    def route(self, route):
        req = route.request
        url = urlsplit(req.url)
        assert url.netloc == "velora.test", req.url
        path = url.path
        if path == "/control" or path.startswith("/assets/"):
            name = "control-center.html" if path == "/control" else path.split("/")[-1]
            assert name in {"control-center.html", "control-center.js", "control-center.css", "velora-mark.svg"}
            kind = {"html": "text/html", "js": "text/javascript", "css": "text/css", "svg": "image/svg+xml"}[name.rsplit(".", 1)[1]]
            return route.fulfill(body=(WEB / name).read_bytes(), content_type=kind)
        assert path.startswith(API), req.url
        path = path[len(API):]
        query = {k: v[0] for k, v in parse_qs(url.query, keep_blank_values=True).items()}
        self.queries.append((path, query))
        if req.method == "POST":
            body = req.post_data_json
            self.posts.append((path, body, req.headers))
            if path == "/step-up":
                if self.next_auth_error:
                    code, self.next_auth_error = self.next_auth_error, None
                    return route.fulfill(status=403, json={"error": code})
                assert body == {"password": "test-only", "code": "012345"}
                self.boot_error = None
            elif self.action_error:
                status, code = self.action_error
                self.action_error = None
                return route.fulfill(status=status, json={"error": code})
            return route.fulfill(status=204)
        if path == "/bootstrap":
            self.boot_count += 1
            if self.boot_error:
                status, code = self.boot_error
                return route.fulfill(status=status, json={"error": code})
            return route.fulfill(json=self.descriptor())
        if path == "/search":
            data = [{"section": "transactions", "label": "Транзакции", "columns": COLUMNS, "rows": ROWS[:1], "total": 19},
                    {"section": "hidden", "label": "Скрытый раздел", "rows": ROWS, "columns": COLUMNS, "total": 19}]
            return route.fulfill(json={"groups": data if query["q"] != "нет" else [], "truncated": True})
        if path == "/resources/reports/export":
            return route.fulfill(body="day,total\n2026-12-04,100\n", content_type="text/csv")
        parts = path.strip("/").split("/")
        assert parts[0] == "resources"
        if len(parts) == 3:
            row = next((r for r in ROWS if r["id"] == parts[2]), {"id": parts[2]})
            data = {"record": {**row, "version": 7, "notes": "<b>test</b>"}}
            if parts[2] == REVIEW_ID:
                data["record"] = {
                    "id": REVIEW_ID, "description": "Оплата заказа", "currency": "SIM:VLR",
                    "captured_minor": "150", "changed_at": STAMP,
                    "events": [
                        {"status": "authorized", "created_at": "2026-12-04 04:57:00"},
                        {"status": "refund", "created_at": STAMP, "amount_minor": EXACT,
                         "operation_reference": "OP-77", "processor_hint": "R-01"},
                    ],
                    "accounts": [{"id": "T-2", "currency": "SIM:RUB", "balance_minor": "107"}],
                    "audit": {"before": {"state": "pending"}, "future_code": "X-42", "scheduled_at": "По запросу"},
                }
            if self.detail_actions and parts[1] == "transactions":
                data["actions"] = [ACTION]
            return route.fulfill(json=data)
        if self.list_error:
            status, code = self.list_error
            return route.fulfill(status=status, json={"error": code})
        rows = [] if self.empty else list(ROWS)
        if query.get("q"):
            rows = [r for r in rows if query["q"].lower() in (r["merchant"] + " " + r["id"]).lower()]
        if query.get("status"):
            rows = [r for r in rows if r["status"] == query["status"]]
        sort = query.get("sort", "")
        if sort:
            rows.sort(key=lambda row: row[sort.lstrip("-")], reverse=sort.startswith("-"))
        page = int(query["page"])
        return route.fulfill(json={"rows": rows[(page - 1)*10:page*10], "total": len(rows), "page": page, "page_size": 10})


def main(out):
    if out:
        out.mkdir(parents=True, exist_ok=True)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=os.environ.get("CHROMIUM_PATH"))
        context = browser.new_context(viewport={"width": 1440, "height": 960}, locale="ru-RU", timezone_id="UTC", color_scheme="light")
        page = context.new_page()
        page.set_default_timeout(4500)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        fixture = Fixture()
        page.route("**/*", fixture.route)
        page.add_init_script("""const originalFetch=window.fetch; window.fetch=(url,opt) => {
          if(url.startsWith('/api/v1/control') && opt.credentials !== 'same-origin') throw Error('credentials');
          return originalFetch(url,opt);
        };""")
        b = lambda label: page.get_by_role("button", name=label, exact=True)
        def goto():
            page.goto(ORIGIN + "/control")
        def shot(name):
            if out:
                page.screenshot(path=out / name, animations="disabled")
        def fits():
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        def open_record():
            b("Открыть запись " + ROWS[0]["id"]).click()
            expect(page.get_by_text("<b>test</b>", exact=True)).to_be_visible()
        def stage():
            open_record()
            b(ACTION["label"]).click()
            expect(page.get_by_label("Версия")).to_have_value("7")
            expect(page.get_by_label("Канал")).to_have_value("pos")
            page.get_by_label("Сумма", exact=True).fill(EXACT)
            page.get_by_label("Основание").fill("Подтверждение тестовой операции")
            page.get_by_label("Количество").fill("9007199254740993")
            b("Проверить действие").click()
            expect(b("Подтвердить и выполнить")).to_have_count(0)
            page.get_by_label("Количество").fill("3")
            b("Проверить действие").click()
            expect(b("Подтвердить и выполнить")).to_be_visible()
        def auth():
            page.get_by_label("Пароль", exact=True).fill("test-only")
            page.get_by_label("Одноразовый код TOTP").fill("012345")
            page.locator("#authorize").click()
            assert page.locator("#access-password").input_value() == page.locator("#access-code").input_value() == ""
        goto()
        expect(page.locator("h1")).to_have_text("Обзор")
        expect(page.locator(".metric-unit").first).to_contain_text("За 24 часа")
        expect(page.locator(".metric").first).to_contain_text("2 487 356,10 SIM:VLR")
        expect(page.locator(".metric").nth(1)).to_contain_text("192700 мин. ед. SIM:RUB")
        expect(page.get_by_text("Недоступная запись")).to_have_count(0)
        shot("velora-control-overview.png")
        page.locator(".queue-row").first.click()
        expect(b(ACTION["label"])).to_be_visible()
        expect(page.locator("#detail .money")).to_have_text("1,50 SIM:VLR")
        b("Закрыть карточку").click()
        expect(page.locator("tbody tr")).to_have_count(10)
        expect(page.locator("time").first).to_contain_text("2026")
        expect(page.locator("tbody").get_by_text("Авторизован").first).to_be_visible()
        shot("velora-control-desktop.png")
        b("Следующая страница").click()
        expect(page.locator(".pager")).to_contain_text("11–19 из 19")
        expect(page.locator("tbody .money").last).to_have_text("900 719 925 474 099 312,34 SIM:VLR")
        expect(page.locator("tbody .money").last).to_have_attribute("title",EXACT + " мин. ед. SIM:VLR")
        b("Предыдущая страница").click()
        page.locator("th").filter(has_text="Мерчант").get_by_role("button").click()
        expect(page.locator("th[aria-sort=ascending]")).to_contain_text("Мерчант")
        page.locator("th").filter(has_text="Мерчант").get_by_role("button").click()
        expect(page.locator("th[aria-sort=descending]")).to_be_visible()
        assert fixture.queries[-1][1]["sort"] == "-merchant"
        page.get_by_label("Статус", exact=True).select_option("captured")
        expect(page.locator(".pager")).to_contain_text("1–9 из 9")
        assert fixture.queries[-1][1]["status"] == "captured"
        page.get_by_label("Поиск по разделу").fill("Несуществующий")
        expect(page.get_by_text("Совпадений нет")).to_be_visible()
        b("Сбросить поиск").click()
        fixture.empty = True
        page.get_by_label("Поиск по разделу").fill("нет")
        expect(page.get_by_text("Совпадений нет")).to_be_visible()
        b("Сбросить поиск").click()
        expect(page.get_by_text("Записей пока нет")).to_be_visible()
        fixture.empty = False
        fixture.list_error = (503, "unavailable")
        b("Обновить").click()
        expect(page.get_by_text("Не удалось загрузить данные")).to_be_visible()
        fixture.list_error = None
        b("Повторить").click()
        expect(page.locator("tbody tr")).to_have_count(10)
        b("Поиск по всем разделам").click()
        page.locator("#global-input").fill("Линия")
        expect(page.get_by_text("Показана часть совпадений.", exact=False)).to_be_visible()
        expect(page.get_by_text("Скрытый раздел")).to_have_count(0)
        page.locator("#search-results .row-open").click()
        expect(b(ACTION["label"])).to_be_visible()
        b("Закрыть карточку").click()
        b("Обновить").click()
        stage()
        assert not fixture.posts
        shot("velora-control-confirm.png")
        fixture.action_error = (503, "unavailable")
        b("Подтвердить и выполнить").click()
        expect(page.locator("#detail .error-text")).to_contain_text("503")
        fixture.action_error = (403, "control_step_up_required")
        b("Подтвердить и выполнить").click()
        expect(page.locator("#access")).to_be_visible()
        a1, a2 = fixture.posts[-2:]
        assert a1[2]["idempotency-key"] == a2[2]["idempotency-key"]
        assert a2[2]["x-csrf-token"] == "fixture-csrf"
        assert a2[1] == {"amount_minor": EXACT, "reason": "Подтверждение тестовой операции", "channel": "pos", "expected_version": 7, "units": 3}
        shot("velora-control-step-up.png")
        fixture.next_auth_error = "password_incorrect"
        auth()
        expect(page.locator("#access-password")).to_be_focused()
        expect(page.locator("#access-error")).to_contain_text("Неверный пароль")
        fixture.next_auth_error = "mfa_invalid"
        auth()
        expect(page.locator("#access-code")).to_be_focused()
        count = fixture.boot_count
        auth()
        expect(page.locator("tbody tr")).to_have_count(10)
        assert fixture.boot_count == count+1 and fixture.posts[-1][0] == "/step-up"
        assert len([p for p in fixture.posts if p[0].endswith("/actions/capture")]) == 2
        stage()
        b("Подтвердить и выполнить").click()
        expect(page.locator("#notice")).to_contain_text("Выполнено")
        assert fixture.posts[-1][2]["idempotency-key"] == a2[2]["idempotency-key"]
        assert page.evaluate("localStorage.length + sessionStorage.length") == 0
        assert "test-only" not in page.url and "012345" not in page.url
        for row in ROWS[:2]:
            page.get_by_label("Выбрать " + row["id"], exact=True).check()
        b("Проверить выбранные").click()
        page.get_by_label("Основание").fill("Сверка двух операций")
        b("Проверить действие").click()
        expect(page.locator(".review")).to_contain_text(ROWS[1]["id"])
        b("Подтвердить и выполнить").click()
        expect(page.locator("#notice")).to_contain_text("Выполнено")
        assert fixture.posts[-1][0] == "/resources/transactions/bulk/review"
        assert fixture.posts[-1][1] == {"ids": [r["id"] for r in ROWS[:2]], "reason": "Сверка двух операций"}
        b("Эксплуатация").click()
        b("Инциденты").click()
        open_record()
        expect(page.locator("#drawer").get_by_text("Зарегистрировать инцидент")).to_have_count(0)
        b("Закрыть карточку").click()
        b("Зарегистрировать инцидент").click()
        page.get_by_label("Основание").fill("Задержка тестовой выплаты")
        b("Проверить действие").click()
        b("Подтвердить и выполнить").click()
        expect(page.locator("#notice")).to_contain_text("Выполнено")
        assert fixture.posts[-1][0] == "/resources/incidents/new/actions/register"
        b("Отчёты").click()
        with page.expect_download() as download:
            b("Скачать CSV").click()
        assert download.value.suggested_filename == "velora-reports.csv"
        fixture.export = "https://other.test" + API + "/resources/reports/export"
        b("Обновить").click()
        expect(page.locator("tbody tr")).to_have_count(10)
        expect(b("Скачать CSV")).to_have_count(0)
        fixture.boot_error = (401, "unauthorized")
        goto()
        expect(page.get_by_role("link", name="Войти в банк")).to_have_attribute("href","/bank")
        fixture.boot_error = (403, "forbidden")
        goto()
        expect(page.get_by_text("Недостаточно прав", exact=True)).to_be_visible()
        fixture.boot_error = (403, "control_step_up_required")
        goto()
        expect(page.locator("#access")).to_be_visible()
        fixture.empty_attention = True
        auth()
        expect(page.get_by_text("Нет записей, требующих внимания")).to_be_visible()
        b("Платежи").click()
        b("Транзакции").click()
        page.set_viewport_size({"width": 360, "height": 800})
        expect(b("Открыть меню")).to_be_visible()
        expect(page.locator("tbody tr")).to_have_count(10)
        fits()
        for selector in ["#open-nav", "#refresh", ".pager button", "#global-open"]:
            size = page.locator(selector).first.bounding_box()
            assert min(size["width"], size["height"]) >= 44, (selector,size)
        expect(page.locator("#section-query")).to_have_attribute("placeholder","Поиск")
        shot("velora-control-phone.png")
        page.get_by_label("Сортировка записей").select_option("-created_at")
        expect(page.locator("tbody tr")).to_have_count(10)
        assert fixture.queries[-1][1]["sort"] == "-created_at"
        b("Открыть меню").click()
        expect(page.get_by_role("dialog", name="Навигация")).to_be_visible()
        b("Закрыть меню").click()
        open_record()
        fits()
        b("Закрыть карточку").click()
        page.emulate_media(color_scheme="dark")
        shot("velora-control-phone-dark.png")
        page.set_viewport_size({"width":1440,"height":960})
        fits()
        for theme in ("light","dark"):
            page.emulate_media(color_scheme=theme)
            ratios = page.locator(".pill").evaluate_all(r"""els => {
              const light=rgb=>{const c=rgb.match(/[\d.]+/g).slice(0,3).map(v=>v/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722};
              return els.map(el=>{const css=getComputedStyle(el), a=light(css.color), b=light(css.backgroundColor);return (Math.max(a,b)+.05)/(Math.min(a,b)+.05)});
            }""")
            assert ratios and min(ratios)>=4.5, (theme,ratios)
            print(f"{theme}: minimum rendered status contrast {min(ratios):.2f}:1")
        fixture.review_card = True
        fixture.empty_attention = False
        for width, height in [(1440, 960), (360, 800)]:
            page.set_viewport_size({"width":width,"height":height})
            page.emulate_media(color_scheme="light")
            goto()
            queue = page.locator(".queue-row").first
            expect(queue).to_contain_text("Серьёзный")
            queue.click()
            card = page.locator("#detail")
            expect(page.locator("#detail-title")).to_have_text("Карточка транзакции")
            expect(page.locator("#detail-id")).to_have_text(REVIEW_ID)
            expect(card.get_by_text("Изменено", exact=True)).to_be_visible()
            expect(card.get_by_text("Списано", exact=True)).to_be_visible()
            events = card.locator(".timeline > li")
            expect(events).to_have_count(2)
            expect(events.nth(0)).to_contain_text("Авторизован")
            expect(events.nth(0).locator("time")).to_have_attribute("datetime", "2026-12-04T04:57:00.000Z")
            expect(events.nth(1)).to_contain_text("Возврат")
            expect(events.nth(1).locator(".money")).to_have_text("900 719 925 474 099 312,34 SIM:VLR")
            expect(events.nth(1)).to_contain_text("OP-77")
            expect(events.nth(1)).to_contain_text("R-01")
            shot(f"velora-control-card-{width}.png")
            card.get_by_text("Счета · 1", exact=True).click()
            expect(card.get_by_text("107 мин. ед. SIM:RUB")).to_be_visible()
            card.get_by_text("Аудит · 3", exact=True).click()
            expect(card.get_by_text("X-42")).to_be_visible()
            expect(card.get_by_text("По запросу")).to_be_visible()
            fits()
            assert page.locator("#drawer").evaluate("el => el.scrollWidth <= el.clientWidth")
        assert not errors, errors
        browser.close()
        print("PASS: overview, scoped/global search, filtering, sorting, pagination, detail, exact amounts, "
              "validation, bulk/create/record actions, idempotency, step-up and auth, export, responsive geometry, contrast.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--screenshots",type=Path)
    main(parser.parse_args().screenshots)
