#!/usr/bin/env python3
"""Exercise the actual shared code-entry component and the loader in Chromium."""
from pathlib import Path
from os import environ
from playwright.sync_api import sync_playwright
ROOT = Path(__file__).resolve().parents[1]
CSS = ROOT / "apps/web/auth-ui.css"
JS = ROOT / "apps/web/auth-ui.js"
HTML = """<!doctype html><html lang="ru"><body class="bank">
<div class="va-scene"><div class="va-camera"><div class="va-fan"><div class="va-flight va-flight-0"><div class="va-card"></div></div></div></div></div>
<div id="velora-preloader"></div>
<section id="auth" data-screen="verify"><form id="form"><label>Code<input id="email-code" autocomplete="one-time-code" maxlength="6"></label><button type="submit">Confirm</button></form><form id="mfa"><label>MFA<input id="login-mfa" maxlength="32"></label></form></section>
<div id="dashboard" hidden><label>Step up<input id="mfa-password" type="password" maxlength="128" autocomplete="current-password"></label></div></body></html>"""
def main():
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=environ.get("PLAYWRIGHT_CHROMIUM_EXECUTABLE"))
        # All three public UI stylesheets keep regular UI text non-selectable.
        for stylesheet in ("style.css", "mini.css", "admin.css"):
            selection = browser.new_page()
            selection.set_content("""<body><h1>Velora</h1><button>Continue</button>
                <input value="abc"><textarea>abc</textarea><textarea readonly>key</textarea>
                <div contenteditable="true"><span>editable</span></div>
                <div contenteditable="true"><span contenteditable="false">fixed</span></div>
                <code class="access-secret">key</code></body>""")
            selection.add_style_tag(path=ROOT / "apps/web" / stylesheet)
            assert selection.locator("body").evaluate("(el)=>getComputedStyle(el).userSelect")=="none"
            for selector in ("input", "textarea", "[contenteditable=true] span:not([contenteditable])"):
                assert selection.locator(selector).first.evaluate("(el)=>getComputedStyle(el).userSelect")=="text"
            assert selection.locator("[contenteditable=false]").evaluate("(el)=>getComputedStyle(el).userSelect")=="none"
            if stylesheet=="style.css":
                assert selection.locator(".access-secret").evaluate("(el)=>getComputedStyle(el).userSelect")=="all"
            selection.close()
        # No separate splash or second reveal on the web welcome screen.
        welcome = browser.new_page(viewport={"width":390,"height":844}, reduced_motion="no-preference")
        welcome.set_content(HTML.replace('data-screen="verify"', 'data-screen="welcome"').replace('<form id="form">', '<div class="rev-shell"><div class="rev-wordmark">Velora</div></div><form id="form">'))
        welcome.add_style_tag(path=CSS)
        assert welcome.locator("#velora-preloader").evaluate("(el)=>getComputedStyle(el).display")== "none"
        assert welcome.locator(".rev-wordmark").is_visible()
        assert welcome.locator(".va-scene").evaluate("(el)=>getComputedStyle(el).zIndex")=="59"
        welcome.add_script_tag(path=JS)
        assert welcome.locator("#auth").evaluate("(el)=>el.inert")
        assert welcome.locator(".rev-wordmark").is_visible()
        assert welcome.locator(".va-flight").evaluate("(el)=>getComputedStyle(el).animationName")=="va-land-light"
        welcome.evaluate("VeloraIntro.finish()")
        assert welcome.evaluate("document.body.classList.contains('va-ready')")
        assert not welcome.locator("#auth").evaluate("(el)=>el.inert")
        assert welcome.locator("#velora-preloader").evaluate("(el)=>getComputedStyle(el).display")=="none"
        welcome.close()
        page = browser.new_page(viewport={"width":320,"height":700}, reduced_motion="reduce")
        page.set_content(HTML)
        page.add_style_tag(path=CSS)
        assert page.locator("#velora-preloader").evaluate("(el)=>getComputedStyle(el).display")!="none"
        page.add_script_tag(path=JS)
        page.evaluate("VeloraIntro.finish()")
        page.wait_for_function("document.body.classList.contains('va-ready')")
        assert page.locator(".va-scene").is_visible()
        entry=page.locator("#form")
        assert entry.locator("button[type=submit]").bounding_box()["y"] < entry.locator(".vo-keypad").bounding_box()["y"]
        for key in "123456":
            entry.locator(f'[data-key="{key}"]').click()
        assert page.locator("#email-code").input_value()=="123456"
        entry.locator('[data-key="delete"]').click()
        assert page.locator("#email-code").input_value()=="12345"
        page.locator("#email-code").evaluate("(el)=>{el.setSelectionRange(1,2)}")
        entry.locator('[data-key="9"]').click()
        assert page.locator("#email-code").input_value()=="19345"
        page.locator("#email-code").evaluate("""el=>{const d=new DataTransfer();d.setData('text/plain','98 76 54');el.dispatchEvent(new ClipboardEvent('paste',{clipboardData:d,bubbles:true,cancelable:true}))}""")
        assert page.locator("#email-code").input_value()=="987654"
        page.locator("#form").evaluate("el=>el.reset()")
        assert page.locator("#email-code").input_value()==""
        page.locator("#mfa .vo-toggle").click()
        page.locator("#login-mfa").fill("a"*32)
        assert page.locator("#login-mfa").input_value()=="a"*32
        assert page.locator("#mfa .vo-keypad").is_hidden()
        page.locator("#mfa .vo-toggle").click()
        assert page.locator("#login-mfa").get_attribute("inputmode")=="none"
        page.evaluate("document.getElementById('auth').hidden=true;document.getElementById('dashboard').hidden=false")
        page.wait_for_function("document.body.classList.contains('va-signed-visible')")
        page.locator("#mfa-password").fill("my-password")
        assert page.locator("#mfa-password").input_value()=="my-password"
        assert page.locator("#dashboard .vo-cells").inner_text()==""
        page.locator("#mfa-password").evaluate("""el=>{el.type='text';el.autocomplete='one-time-code';el.maxLength=6;el.value=''}""")
        page.wait_for_function("document.getElementById('mfa-password').inputMode==='none'")
        page.locator("#mfa-password").focus()
        page.locator("#dashboard [data-key='3']").click()
        assert page.locator("#mfa-password").input_value()=="3"
        browser.close()
    print("PASS: intro, keypad, replacement, paste, reset, recovery, step-up")
if __name__=="__main__":main()
