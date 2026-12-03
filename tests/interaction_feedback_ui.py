"""Check shared tap feedback and keyboard fallback in Chromium."""

import os
from pathlib import Path

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[1]
CSS = ROOT / 'apps/web/interaction.css'


def sample(page):
    page.set_content('<button type="button">Подтвердить</button><button disabled>Недоступно</button>')
    page.add_style_tag(path=CSS)
    return page.get_by_role('button', name='Подтвердить')


def read(button, property_name):
    return button.evaluate('(button, name) => getComputedStyle(button).getPropertyValue(name)', property_name)


with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.getenv('CHROMIUM_PATH'), args=['--no-sandbox'])
    for reduced in (False, True):
        page = browser.new_page(reduced_motion='reduce' if reduced else 'no-preference', has_touch=True)
        button = sample(page)
        assert read(button, '-webkit-tap-highlight-color') == 'rgba(0, 0, 0, 0)'
        page.keyboard.press('Tab')
        assert button.evaluate("button => button.matches(':focus-visible')")
        assert read(button, 'outline-style') == 'solid'
        box = button.bounding_box()
        page.mouse.move(box['x'] + box['width'] / 2, box['y'] + box['height'] / 2)
        page.mouse.down()
        page.wait_for_function("getComputedStyle(document.querySelector('button')).filter === 'brightness(0.9)'")
        assert read(button, 'scale') == ('none' if reduced else '0.985')
        page.mouse.up()
        page.close()
    browser.close()

print('PASS: transparent tap highlight, visible keyboard focus, press feedback and reduced motion')
