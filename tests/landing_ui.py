"""Browser smoke test against the Rust landing with a temporary SQLite database.

Run after: cargo build --locked -p velora-server
CHROMIUM_PATH and SCREENSHOT_DIR are optional. A Playwright Chromium install
is used if CHROMIUM_PATH is unset. No public host or Telegram is contacted.
"""
import os
from pathlib import Path
import socket
import sqlite3
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.request import Request, urlopen

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
SERVER = Path(os.environ.get("VELORA_BIN", str(ROOT / "target/debug/velora-server"))).resolve()


def run():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    authority = f"127.0.0.1:{port}"
    base = f"http://{authority}"
    with TemporaryDirectory(prefix="velora-landing-test-") as directory:
        # Keep production config (notably bot credentials) out of local smoke tests.
        env = {
            "PATH": os.environ.get("PATH", ""),
            "APP_ENV": "development",
            "SQLITE_PATH": str(Path(directory) / "landing.sqlite3"),
            "APP_BIND": authority,
            "ALLOWED_HOSTS": ",".join((authority, "landing.example.test", "bank.example.test", "pay.example.test")),
            "LANDING_HOST": "landing.example.test",
            "BANK_HOST": "bank.example.test",
            "PAY_HOST": "pay.example.test",
        }
        subprocess.run([SERVER, "--init"], cwd=directory, env=env, check=True)
        with sqlite3.connect(env["SQLITE_PATH"]) as db:
            db.execute("INSERT INTO currencies(code,name) VALUES (?,?)", ("SIM:AUR", "Аур <тест> & рубеж"))
            db.execute("INSERT INTO institutions(id,name,kind,currency) VALUES (?,?,?,?)",
                       ("cb-aur-test", "ЦБ Аурии <пример>", "central_bank", "SIM:AUR"))
        with subprocess.Popen([SERVER], cwd=directory, env=env, stdout=subprocess.DEVNULL) as server:
            try:
                for _ in range(100):
                    assert server.poll() is None, "server exited before receiving requests"
                    try:
                        with urlopen(f"{base}/healthz", timeout=.2) as res:
                            if res.status == 200:
                                break
                    except OSError:
                        time.sleep(.05)
                else:
                    raise RuntimeError("server did not start")

                def get(path, host):
                    with urlopen(Request(base + path, headers={"Host": host}), timeout=5) as res:
                        return res.read().decode(), res.headers.get_content_type()

                html, media = get("/", "landing.example.test")
                assert media == "text/html"
                assert '<strong>AUR</strong>' in html and 'Аур &lt;тест&gt; &amp; рубеж' in html
                assert 'ЦБ Аурии &lt;пример&gt;' in html and 'ЦБ Аурии <пример>' not in html
                assert "CURRENCY_REGISTRY" not in html
                for host, path in [("bank", "/bank"), ("pay", "/"), ("bank", "/merchant"), ("bank", "/developers")]:
                    assert f'href="https://{host}.example.test{path}"' in html
                bank, _ = get("/", "bank.example.test")
                assert '<title>Velora' in bank and 'href="/assets/auth-ui.css"' in bank
                assert 'href="/assets/landing.css"' not in bank
                css, media = get("/assets/landing.css", "landing.example.test")
                assert media == "text/css" and ".hero-card" in css
                assert "<script" not in html and "velora-preloader" not in html
                with sync_playwright() as pw:
                    runner = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM_PATH"), args=["--no-sandbox"])
                    for width, height in ((320, 720), (390, 844), (768, 900), (820, 900), (1024, 850), (1440, 960)):
                        page = runner.new_page(viewport={"width": width, "height": height}, java_script_enabled=False,
                                               reduced_motion="reduce")
                        response = page.goto(base, wait_until="load")
                        assert response and response.ok and "style-src 'self'" in response.headers["content-security-policy"]
                        assert page.get_by_role("heading", level=1).is_visible()
                        assert page.locator(".currency-list").get_by_text("Аур <тест> & рубеж", exact=True).count() == 1
                        assert page.locator("main section").count() == 5
                        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), f"horizontal overflow: {width}"
                        assert page.locator(".hero").evaluate("el => getComputedStyle(el).maxWidth !== 'none' || el.clientWidth < innerWidth")
                        assert page.locator(".hero-card").first.evaluate("el => getComputedStyle(el).animationName") == "none"
                        cta = page.get_by_role("link", name="Открыть Velora")
                        assert cta.get_attribute("href") == "https://bank.example.test/bank"
                        assert cta.evaluate("""el => {
                            const r = el.getBoundingClientRect();
                            return el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
                        }"""), f"blocked CTA: {width}"
                        screenshot_dir = os.environ.get("SCREENSHOT_DIR")
                        if screenshot_dir and width in (390, 1440):
                            output = Path(screenshot_dir)
                            output.mkdir(parents=True, exist_ok=True)
                            label = "mobile" if width == 390 else "desktop"
                            page.screenshot(path=str(output / (label + ".png")), full_page=True)
                            page.screenshot(path=str(output / (label + "-hero.png")))
                        faq = page.get_by_text("Это настоящий банк?", exact=True)
                        faq.click()
                        assert faq.evaluate("el => el.parentElement.open")
                        assert page.get_by_text("Нет. Velora моделирует", exact=False).is_visible()
                        menu = page.locator(".mobile-nav")
                        if width < 820:
                            summary = menu.locator("summary")
                            summary.focus()
                            summary.press("Enter")
                            assert menu.evaluate("el => el.open")
                            assert menu.get_by_role("link", name="Частые вопросы").get_attribute("href") == "#faq-title"
                            bounds = menu.locator("nav").bounding_box()
                            assert 0 <= bounds["x"] and bounds["x"] + bounds["width"] <= width
                            if width == 390 and os.environ.get("SCREENSHOT_DIR"):
                                summary.scroll_into_view_if_needed()
                                page.screenshot(path=str(Path(os.environ["SCREENSHOT_DIR"]) / "mobile-nav.png"))
                            summary.press("Enter")
                            assert not menu.evaluate("el => el.open")
                        else:
                            assert menu.is_hidden()
                        page.close()
                    with_motion = runner.new_page(viewport={"width": 390, "height": 844}, reduced_motion="no-preference")
                    assert with_motion.goto(base).ok
                    assert with_motion.locator(".card-front").evaluate("el => getComputedStyle(el).animationName") == "mobile-front"
                    with_motion.get_by_role("link", name="Открыть Velora").hover()
                    assert with_motion.locator(".card-front").evaluate("el => getComputedStyle(el, '::after').animationName") == "none"
                    with_motion.close()
                    desktop = runner.new_page(viewport={"width": 1440, "height": 960}, reduced_motion="no-preference",
                                              java_script_enabled=False)
                    assert desktop.goto(base).ok
                    assert desktop.locator(".card-front").evaluate("el => getComputedStyle(el).animationName") == "settle-front"
                    assert desktop.locator(".card-front").evaluate("el => getComputedStyle(el, '::after').animationName") == "foil-pass"
                    assert desktop.locator(".mock-account").evaluate("el => getComputedStyle(el).animationTimeline.startsWith('view(')")
                    desktop.emulate_media(reduced_motion="reduce")
                    assert desktop.locator(".card-front").evaluate("el => getComputedStyle(el).animationName") == "none"
                    assert desktop.locator(".card-front").evaluate("el => getComputedStyle(el, '::after').animationName") == "none"
                    assert desktop.locator(".mock-account").evaluate("el => getComputedStyle(el).animationName") == "none"
                    desktop.close()
                    runner.close()
            finally:
                server.terminate()
    print("Landing smoke passed: HTTP/service hosts, CSP, six widths, no JS/motion, CTA, FAQ.")


if __name__ == "__main__":
    run()
