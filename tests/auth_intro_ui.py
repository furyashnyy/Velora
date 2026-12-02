#!/usr/bin/env python3
"""Check the real auth entry pages with a disposable local HTTP fixture.

Run with Playwright + Chromium: python3 tests/auth_intro_ui.py
Set VELORA_SCREENSHOTS to capture the tested entry pages, and
PLAYWRIGHT_CHROMIUM_EXECUTABLE to use an existing Chromium installation.
"""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from os import environ
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright


class EntryFixture(SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith("/api/"):
            self.send_response(401)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"error":"unauthorized"}')
            return
        if self.path in ("/bank", "/mini"):
            self.path += ".html"
        elif self.path.startswith("/assets/"):
            self.path = self.path[len("/assets"):]
        super().do_GET()

    def log_message(self, *_):
        pass


def wait_ready(page):
    page.wait_for_function("document.body.classList.contains('va-ready')")


def settings(page):
    return page.evaluate("""() => {
      const css = selector => getComputedStyle(document.querySelector(selector));
      return {
        cameraFilter: css('.va-camera').filter,
        cameraPerspective: css('.va-camera').perspective,
        fanAnimation: css('.va-fan').animationName,
        flightAnimations: [...document.querySelectorAll('.va-flight')].map(e => getComputedStyle(e).animationName),
        fallbackVisible: document.querySelector('#velora-preloader .vp-box').checkVisibility({visibilityProperty:true}),
        active: document.querySelector('.va-scene').getAnimations({subtree:true})
          .filter(a => a.playState === 'running').map(a => a.animationName || a.transitionProperty),
      };
    }""")


def screenshot(page, name):
    if output := environ.get("VELORA_SCREENSHOTS"):
        folder = Path(output)
        folder.mkdir(parents=True, exist_ok=True)
        page.screenshot(path=folder / f"{name}.png", animations="disabled")


def main():
    directory = Path(__file__).resolve().parents[1] / "apps/web"
    with ThreadingHTTPServer(("127.0.0.1", 0), partial(EntryFixture, directory=directory)) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}"
        try:
            with sync_playwright() as p:
                browser = p.chromium.launch(executable_path=environ.get("PLAYWRIGHT_CHROMIUM_EXECUTABLE"))
                mobile = browser.new_context(**p.devices["Pixel 7"], reduced_motion="no-preference")
                # No dependency on Telegram infrastructure. The real Mini App is served
                # as-is and can display its signed-out entry without Telegram init data.
                mobile.route("https://telegram.org/js/telegram-web-app.js", lambda route: route.fulfill(status=200, body="", content_type="application/javascript"))
                welcome = mobile.new_page()
                mobile.new_cdp_session(welcome).send("Emulation.setCPUThrottlingRate", {"rate": 4})
                welcome.goto(url + "/bank")
                wait_ready(welcome)
                assert welcome.locator('#auth [data-screen="welcome"] [data-auth-go="login"]').is_visible()
                assert welcome.locator("#velora-preloader").evaluate("(el) => getComputedStyle(el).display") == "none"
                assert not welcome.locator("#auth").evaluate("(el) => el.inert")
                light = settings(welcome)
                assert light["fanAnimation"] == "none", light
                assert light["cameraPerspective"] == "1050px", light
                assert light["flightAnimations"] == ["va-land-light"] * 5, light
                assert not light["fallbackVisible"], light
                welcome.wait_for_function("""() => document.querySelector('.va-scene').getAnimations({subtree:true})
                  .every(a => a.playState !== 'running')""")
                assert not settings(welcome)["active"]
                screenshot(welcome, "velora-welcome-mobile")
                welcome.locator('#auth [data-screen="welcome"] [data-auth-go="login"]').click()
                assert welcome.locator("#auth").get_attribute("data-screen") == "login"
                assert settings(welcome)["cameraFilter"] == "blur(9px)"
                assert all(a == "opacity" for a in settings(welcome)["active"])
                assert welcome.locator("#login-email").is_visible()
                screenshot(welcome, "velora-login-mobile")

                mini = mobile.new_page()
                mini.goto(url + "/mini", wait_until="domcontentloaded")
                assert mini.locator(".va-scene").is_visible()
                wait_ready(mini)
                assert mini.locator("#entry").is_visible()
                assert settings(mini)["cameraFilter"] == "blur(9px)"
                mini.wait_for_function("""() => document.querySelector('.va-scene').getAnimations({subtree:true})
                  .every(a => a.playState !== 'running')""")
                screenshot(mini, "velora-mini-entry-mobile")

                desktop = browser.new_page(viewport={"width": 1440, "height": 900}, reduced_motion="no-preference")
                desktop.goto(url + "/bank")
                wait_ready(desktop)
                full = settings(desktop)
                assert full["fanAnimation"] == "va-camera" and full["cameraPerspective"] == "1050px", full
                assert full["flightAnimations"] == ["va-land"] * 5, full
                desktop.locator('#auth [data-screen="welcome"] [data-auth-go="login"]').click()
                desktop.wait_for_function("""() => getComputedStyle(document.querySelector('.va-camera')).filter === 'blur(9px)'""")

                reduced = mobile.new_page()
                reduced.emulate_media(reduced_motion="reduce")
                reduced.goto(url + "/bank")
                wait_ready(reduced)
                still = settings(reduced)
                assert still["flightAnimations"] == ["none"] * 5 and not still["active"], still
                browser.close()
        finally:
            server.shutdown()
    print("PASS: real web + Mini App entry, 4x mobile CPU throttle, main layout and perspective, static form backdrop on mobile, unchanged desktop 3D, reduced motion")


if __name__ == "__main__":
    main()
