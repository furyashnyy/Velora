"""Browser regression for the terminal's local developer drawing tool."""
from pathlib import Path
import os

from playwright.sync_api import expect, sync_playwright

root = Path(__file__).resolve().parents[1]
web = root / 'apps/web'
shots = os.environ.get('VELORA_DEVPAD_SCREENSHOTS')
fixture = """<!doctype html><html lang="ru"><head>
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Терминал Velora</title></head><body class="pos" {flag}>
<main class="pos-frame pos-layout"><h1>Терминал</h1>
<input type="text" inputmode="decimal" aria-label="Сумма">
<section><h2>Служебное меню</h2><div id="pos-dev-tools" hidden></div></section>
</main></body></html>"""


def init(page, enabled):
    page.set_content(fixture.format(flag='data-terminal-dev="true"' if enabled else ''))
    for css in ('terminal.css', 'terminal-devpad.css'):
        page.add_style_tag(path=web / css)
    page.add_script_tag(path=web / 'terminal-devpad.js')


def has_ink(canvas):
    return canvas.evaluate('''c => {
        const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
        return d.some((v, i) => i % 4 === 3 && v > 0);
    }''')


def sample(page, canvas):
    box = canvas.bounding_box()
    coords = [(0.23, .63), (.37, .39), (.52, .69), (.74, .29)]
    points = [(box['x'] + box['width'] * x, box['y'] + box['height'] * y) for x, y in coords]
    page.mouse.move(*points[0])
    page.mouse.down()
    for x, y in points[1:]:
        page.mouse.move(x, y, steps=7)
    page.mouse.up()


def save(page, name):
    if shots:
        d = Path(shots)
        d.mkdir(parents=True, exist_ok=True)
        page.screenshot(path=str(d / name))


with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH'), args=['--no-sandbox'])
    locked = browser.new_page()
    init(locked, False)
    expect(locked.locator('#pos-dev-tools')).to_be_hidden()
    assert locked.locator('.pos-pad').count() == 0
    locked.close()

    for width in (320, 1280):
        page = browser.new_page(viewport={'width': width, 'height': 820}, reduced_motion='reduce')
        traffic = []
        page.on('request', lambda request: traffic.append(request.url))
        init(page, True)
        hotkey = page.get_by_role('button', name='Клавиша 2 для теста ввода')
        dialog = page.locator('dialog.pos-pad')
        amount = page.get_by_role('textbox', name='Сумма')
        canvas = dialog.locator('canvas')
        expect(hotkey).to_be_visible()
        amount.focus()
        page.keyboard.type('2225')
        expect(amount).to_have_value('2225')
        expect(dialog).to_be_hidden()

        hotkey.focus()
        for _ in range(3):
            page.keyboard.press('2')
        expect(dialog).to_be_hidden()
        page.keyboard.press('2')
        expect(dialog).to_be_visible()
        assert dialog.evaluate('e => getComputedStyle(e).animationName') == 'none'
        assert dialog.evaluate('e => e.scrollWidth <= e.clientWidth')
        assert canvas.evaluate('e => getComputedStyle(e).backgroundColor') == 'rgb(255, 255, 255)'
        assert not has_ink(canvas)
        sample(page, canvas)
        assert has_ink(canvas)
        if width == 1280:
            save(page, 'devpad-desktop.png')
        dialog.get_by_role('button', name='Очистить').click()
        assert not has_ink(canvas)
        sample(page, canvas)
        page.keyboard.press('Escape')
        expect(dialog).to_be_hidden()
        expect(hotkey).to_be_focused()

        # On-screen key opens the tool without needing a hardware keyboard.
        for _ in range(4):
            hotkey.click()
        expect(dialog).to_be_visible()
        assert not has_ink(canvas), 'drawing should be erased on close'
        dialog.get_by_role('button', name='Закрыть').click()
        expect(dialog).to_be_hidden()
        assert not traffic
        page.close()

    touch = browser.new_page(viewport={'width': 390, 'height': 740}, has_touch=True, is_mobile=True)
    init(touch, True)
    for _ in range(4):
        touch.get_by_role('button', name='Клавиша 2 для теста ввода').tap()
    canvas = touch.locator('dialog[open] canvas')
    expect(canvas).to_be_visible()
    box = canvas.bounding_box()
    touch.touchscreen.tap(box['x'] + 30, box['y'] + 30)
    assert has_ink(canvas), 'a touch should draw on the canvas'
    touch.close()
    browser.close()

print('Developer drawing is gated, local, keyboard safe, responsive, and mouse/touch tested.')
