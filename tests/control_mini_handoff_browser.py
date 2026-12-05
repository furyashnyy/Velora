"""Local Chromium regression: SDK launch disappears during Mini App navigation.

Serve real front-end files via browser fixtures. Control HTTP responses are
stubbed here; control_center_live.py covers the real Rust authorization logic.
Run: CHROMIUM_PATH=/usr/bin/chromium python tests/control_mini_handoff_browser.py
"""
import json
import os
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


WEB = Path(__file__).resolve().parents[1] / "apps/web"
BASE = "http://localhost:8191"
PROOF = "fixture-launch-only"
SCRIPTS = '<!doctype html><meta charset="utf-8"><script defer src="/assets/mini-storage.js"></script>'
MENU = (WEB / "control-mini-bank-menu.html").read_text()


def main():
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            executable_path=os.getenv("CHROMIUM_PATH"), args=["--no-sandbox"]
        )

        def fixture(eligible=True, proof=PROOF, sdk=""):
            page = browser.new_page(viewport={"width": 390, "height": 844})
            seen = []
            state = {"eligible": eligible}
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.add_init_script(
                f"""(() => {{
                    window.Telegram = {{WebApp: {{initData: {json.dumps(sdk)}}}}};
                    if ({json.dumps(proof)}) sessionStorage.setItem(
                        'velora.mini.handoff',
                        JSON.stringify({{init_data: {json.dumps(proof)}}})
                    );
                }})();"""
            )

            def route(r):
                path = r.request.url.removeprefix(BASE).split("?")[0]
                if path in ("/mini/bank", "/mini"):
                    menu = MENU.replace("ENTRY_LOCATION", "home")
                    if path == "/mini/bank":
                        menu += MENU.replace("ENTRY_LOCATION", "profile")
                    r.fulfill(
                        content_type="text/html",
                        body=SCRIPTS + '<script defer src="/assets/control-mini-menu.js"></script>' + menu
                    )
                elif path == "/mini/control":
                    r.fulfill(
                        content_type="text/html", body=SCRIPTS
                        + '<script defer src="/assets/control-mini-entry.js"></script><main></main>'
                    )
                elif path in ("/api/v1/control/menu", "/api/v1/control/enter", "/api/v1/control/step-up"):
                    assert r.request.post_data_json["init_data"] == (sdk or PROOF)
                    seen.append(path.split("/")[-1])
                    if path.endswith("/menu"):
                        r.fulfill(json={"visible": state["eligible"], "setup": None})
                    else:
                        r.fulfill(status=204 if state["eligible"] else 404)
                elif path.startswith("/assets/"):
                    path = path.removeprefix("/assets/")
                    # Keep step-up transport under test, without mounting unrelated banking UI.
                    body = "" if path == "control-center.js" else (WEB / path).read_text()
                    r.fulfill(content_type="text/javascript", body=body)
                else:
                    r.fulfill(status=404)

            page.route(BASE + "/**", route)
            return page, seen, errors

        owner, seen, errors = fixture()
        owner.goto(BASE + "/mini/bank")
        expect(owner.get_by_role("button", name="Админ-панель")).to_have_count(2)
        for button in owner.get_by_role("button", name="Админ-панель").all():
            expect(button).to_be_visible()
        owner.get_by_role("button", name="Админ-панель").first.click()
        expect(owner).to_have_url(BASE + "/mini/control")
        owner.wait_for_selector('script[src="/assets/control-center.js"]', state="attached")
        assert owner.evaluate("""async () => (await fetch('/api/v1/control/step-up', {
            method:'POST', body:JSON.stringify({password:'fixture',code:'000000'})
        })).status""") == 204
        assert seen == ["menu", "enter", "step-up"] and not errors

        visitor, seen, errors = fixture(eligible=False)
        with visitor.expect_response("**/api/v1/control/menu"):
            visitor.goto(BASE + "/mini/bank")
        expect(visitor.get_by_role("button", name="Админ-панель")).to_have_count(0)
        assert seen == ["menu"] and not errors

        no_launch, seen, errors = fixture(proof="")
        no_launch.goto(BASE + "/mini/bank")
        expect(no_launch.get_by_role("button", name="Админ-панель")).to_have_count(0)
        assert not seen and not errors

        lite, seen, errors = fixture(proof="", sdk=PROOF)
        lite.goto(BASE + "/mini?view=read")
        expect(lite.get_by_role("button", name="Админ-панель")).to_be_visible()
        lite.get_by_role("button", name="Админ-панель").click()
        expect(lite).to_have_url(BASE + "/mini/control")
        assert seen == ["menu", "enter"] and not errors
        print("PASS: preserved Telegram launch, both buttons, step-up transport, visitor, unsigned browser, Lite")


if __name__ == "__main__":
    main()
