"""Regression for the static Developers page on a dedicated service host.

Run after: cargo build --locked -p velora-server
CHROMIUM_PATH and SCREENSHOT_DIR are optional. No public hosts are contacted.
"""
import os
from pathlib import Path
import socket
import subprocess
from tempfile import TemporaryDirectory
import time
from urllib.request import urlopen

from playwright.sync_api import expect, sync_playwright


ROOT = Path(__file__).resolve().parents[1]
SERVER = Path(os.environ.get("VELORA_BIN", str(ROOT / "target/debug/velora-server"))).resolve()


def run():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    authority = f"127.0.0.1:{port}"
    host = f"docs.localhost:{port}"
    origin = f"http://{host}"
    with TemporaryDirectory(prefix="velora-developers-test-") as directory:
        env = {
            "PATH": os.environ.get("PATH", ""),
            "APP_ENV": "development",
            "SQLITE_PATH": str(Path(directory) / "developers.sqlite3"),
            "APP_BIND": authority,
            "ALLOWED_HOSTS": ",".join((authority, host, "bank.velora.test", "landing.velora.test",
                                       "pay.velora.test", "terminal.velora.test")),
            "DEVELOPERS_HOST": host,
            "BANK_HOST": "bank.velora.test",
            "LANDING_HOST": "landing.velora.test",
            "PAY_HOST": "pay.velora.test",
            "TERMINAL_HOST": "terminal.velora.test",
        }
        subprocess.run([SERVER, "--init"], cwd=directory, env=env, check=True)
        with subprocess.Popen([SERVER], cwd=directory, env=env, stdout=subprocess.DEVNULL) as server:
            try:
                for _ in range(100):
                    assert server.poll() is None, "server exited during startup"
                    try:
                        with urlopen(f"http://{authority}/healthz", timeout=.2) as res:
                            if res.status == 200:
                                break
                    except OSError:
                        time.sleep(.05)
                else:
                    raise RuntimeError("server did not start")

                with sync_playwright() as pw:
                    runner = pw.chromium.launch(
                        executable_path=os.environ.get("CHROMIUM_PATH"),
                        args=["--no-sandbox", "--no-proxy-server",
                              "--host-resolver-rules=MAP docs.localhost 127.0.0.1"],
                    )
                    for width, height, block_css in ((320, 740, False), (390, 844, False), (1440, 960, False), (390, 844, True)):
                        page = runner.new_page(viewport={"width": width, "height": height},
                                               java_script_enabled=False, reduced_motion="reduce")
                        if block_css:
                            page.route("**/assets/developers.css", lambda route: route.abort())
                        response = page.goto(origin + "/", wait_until="load")
                        assert response and response.ok and response.url == origin + "/developers"
                        redirected = response.request.redirected_from
                        assert redirected and redirected.response().status == 307
                        assert page.get_by_role("heading", level=1).is_visible()
                        assert page.locator("#velora-preloader, #velora-progress").count() == 0
                        assert page.get_by_role("link", name="Каталог JSON").get_attribute("href") == (
                            "https://bank.velora.test/api/v1/catalog"
                        )
                        assert page.get_by_role("link", name="кабинете терминала").get_attribute("href") == (
                            "https://terminal.velora.test/terminal"
                        )
                        assert page.get_by_role("link", name="Открыть тестовую оплату").get_attribute("href") == (
                            "https://pay.velora.test/pay/test"
                        )

                        if not block_css:
                            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
                            assert page.evaluate("getComputedStyle(document.documentElement).colorScheme") == "dark"
                            assert page.evaluate(
                                'Array.from(document.styleSheets).some(sheet => sheet.href?.endsWith("/assets/developers.css"))'
                            )
                            if screenshot_dir := os.environ.get("SCREENSHOT_DIR"):
                                output = Path(screenshot_dir)
                                output.mkdir(parents=True, exist_ok=True)
                                label = {320: "narrow", 390: "mobile", 1440: "desktop"}[width]
                                page.screenshot(path=str(output / (label + ".png")))
                                page.get_by_role("navigation", name="Навигация по документации").get_by_role(
                                    "link", name="Velora Pay · интеграция"
                                ).click()
                                assert page.url.endswith("#payments")
                                expect(page.get_by_role("heading", name="Velora Pay · интеграция")).to_be_in_viewport()
                                if width in (390, 1440):
                                    page.screenshot(path=str(output / (label + "-payments.png")))

                        spec_link = page.get_by_role("link", name="Спецификация API (.json)")
                        assert spec_link.get_attribute("href") == f"https://{host}/developers/api-specification.json"
                        # TLS is terminated by Coolify in deployment. Exercise the
                        # same host and path directly over HTTP to the local app.
                        spec_response = page.goto(origin + "/developers/api-specification.json")
                        assert spec_response and spec_response.ok and spec_response.json()["openapi"].startswith("3.")
                        original = page.goto(origin + "/developers/openapi.json")
                        assert original and original.ok and original.json() == spec_response.json()
                        page.close()
                    runner.close()
            finally:
                server.terminate()
    print("Developers smoke passed: dedicated-host redirect, OpenAPI navigation without JS or CSS, mobile and desktop.")


if __name__ == "__main__":
    run()
