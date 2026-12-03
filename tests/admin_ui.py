#!/usr/bin/env python3
"""Telegram-owner UI fixtures; exercises real assets without contacting Telegram."""

import json
import mimetypes
import os
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlsplit

from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1]
web = root / 'apps/web'
out = Path(os.environ.get('VELORA_ADMIN_SCREENSHOTS', root / 'docs/screenshots'))
out.mkdir(parents=True, exist_ok=True)
now = '2026-12-01T21:15:00Z'
init = 'user=%7B%22id%22%3A123%7D&hash=fixture'
token = 'vown_' + 'a' * 64
user_id = 'e724670b-614a-46a5-a6f5-610e22293644'
ticket_id = 'ce0beb53-21ab-4102-9848-e8730a539f0f'
user = dict(id=user_id, username='roman_north', email='roman@example.test',
            email_verified=True, suspended=True, balance_minor='380000',
            sessions=1, mini_sessions=1, api_keys=0, created_at=now, telegram='267001',
            protected=False, deleted=False)
account_id = '8eaa7181-27bb-41ab-96b4-9bac96811b7c'
card_id = '1cbd9189-b164-4938-9958-e798aa20271c'
accounts = [dict(id=account_id, bank='North Bank', currency='SIM:VLR', balance_minor='380000')]
cards = [dict(id=card_id, currency='SIM:VLR', status='active', admin_locked=False, expires_at='2029-12-01T21:15:00Z', version=0)]
bank = dict(id='velora', name='Velora Bank', currency='SIM:VLR', kind='commercial_bank',
            deposit_license='active', founder='officer', licenses=[dict(kind='deposit', status='active')],
            staff=[], products=[], deposit_minor='380000', reserve_minor='950000',
            equity_minor='570000', customers=1)
roles = []
ticket = dict(id=ticket_id, owner=user['username'], subject='Не пришло уведомление о переводе',
              status='open', agent=None, updated_at=now, messages=1)
overview = dict(deposits_minor='124025350', users=267, sessions=31, accounts=459, cards=182,
                bank_reviews=1, support_queue=1, pending_deletion=2, suspended=1,
                unverified=8, deleted=3, journals=5324, outbox=340, companies=22, banks=3,
                version='0.22.0', as_of=now)
audit = dict(actor=123, username=user['username'], target_kind='user', target_id=user_id,
             action='support', created_at=now, source=2,
             fields={'request': {'ticket_id': ticket_id, 'reason': 'Ответ по запросу клиента'},
                     'result': {'status': 'open'}})
app = dict(id='aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa', name='North Bank', founder='officer',
           status='under_review', capital_minor='500000', collateral_minor='100000',
           fee_minor='10000', created_at=now)
calls = []
confirmed = []
blocked_overview = False
fail_overview_once = False
issuer_writes = []
issuer_config = {'enabled': True, 'hold_seconds': 900, 'version': 1}
blocked_issuer = False
tariff_writes = []
tariffs = [dict(currency='SIM:VLR', qr_free_minor='10000000', qr_one_minor='100000000', qr_two_minor='1000000000', card_bps=200, version=1)]


def fixture(route):
    global fail_overview_once
    req = route.request
    url = urlsplit(req.url)
    path, query = url.path, parse_qs(url.query)
    if path == '/mini':
        return route.fulfill(status=200, content_type='text/html', body=(web / 'mini.html').read_text())
    if path == '/js/telegram-web-app.js':
        return route.fulfill(status=200, content_type='application/javascript',
                             body='window.Telegram={WebApp:{initData:' + json.dumps(init)
                                  + ',ready(){},expand(){},showConfirm(_q, cb){cb(window.confirmResult!==false)}}}')
    if path.startswith('/assets/'):
        f = web / path.rsplit('/', 1)[-1]
        if f.is_file():
            return route.fulfill(status=200, content_type=mimetypes.guess_type(f)[0] or 'text/plain', body=f.read_bytes())
        return route.fulfill(status=404, body='Not found')
    calls.append((path, query))
    if path.endswith('/admin/exchange'):
        assert req.headers.get('authorization') is None
        assert req.post_data_json == {'init_data': init}
        body = dict(token=token, scope='owner:admin', expires_in=900)
    else:
        assert req.headers.get('authorization') == 'Bearer ' + token, (path, req.headers)
        page = lambda items: dict(items=items, total=len(items), page=0, size=20)
        name = path.split('/admin/')[-1]
        if name == 'overview':
            if blocked_overview:
                return route.fulfill(status=403, content_type='application/json', body='{"error":"forbidden"}')
            if fail_overview_once:
                fail_overview_once = False
                return route.fulfill(status=500, content_type='application/json', body='{"error":"database_error"}')
            body = overview
        elif name == 'users':
            body = page(([user] + [
                {**user, 'id': 'e98eb7ed-40b5-48c6-a906-8fb70a794c20', 'username': 'dana_mills', 'email': 'dana@example.test', 'suspended': False},
                {**user, 'id': 'b622eec0-975b-44ea-900f-3af4164a48ca', 'username': 'tim_park', 'email': 'tim@example.test', 'email_verified': False, 'suspended': False},
                {**user, 'id': 'ba09b48c-0667-4316-807f-6479b8119ec1', 'username': 'alina_fox', 'email': 'alina@example.test', 'suspended': False},
            ]) if query.get('status') == ['all'] else [user] if query.get('status') == ['suspended'] else [])
        elif name == 'users/' + user_id:
            body = {**user, 'accounts': accounts, 'cards': cards, 'cb_roles': []}
        elif name == 'users/' + user_id + '/role':
            roles.append(req.post_data_json)
            user['regulator'] = req.post_data_json['enabled']
            body = {'ok': True}
        elif name == 'bank-applications':
            body = page([app] if query.get('status') in (['all'], ['under_review']) else [])
        elif name == 'banks':
            body = page([bank])
        elif name == 'banks/' + bank['id']:
            body = bank
        elif name == 'support':
            body = page([ticket] if query.get('status') in (['all'], ['unassigned'], ['open']) else [])
        elif name == 'support/' + ticket_id:
            body = {**ticket, 'messages': [dict(id='1', sender_kind='customer',
                                               body='Хотел проверить статус перевода.', created_at=now)]}
        elif name == 'audit':
            body = page([audit] if query.get('kind') != ['bank'] else [])
        elif name == 'jobs':
            body = dict(items=[dict(name='payments', next_run_at=now, last_success_at=now, failures=0)],
                        dead_letters_24h=0, stored_outbox_events=340)
        elif name == 'finance':
            body = dict(transfers=124, rtgs=19, payments=210, cards=182, companies=22, outbox=340,
                        currencies=[dict(currency='SIM:VLR', balance_minor='124025350'),
                                    dict(currency='SIM:SAX', balance_minor='1870000')])
        elif name == 'card-authorization':
            if blocked_issuer:
                return route.fulfill(status=403, content_type='application/json', body='{"error":"forbidden"}')
            if req.method == 'POST':
                payload = req.post_data_json
                assert payload == {'enabled': False, 'hold_seconds': 1500, 'version': 1}
                issuer_writes.append(payload)
                issuer_config.update(enabled=False, hold_seconds=1500, version=2)
            else:
                assert req.method == 'GET'
            body = issuer_config
        elif name == 'payment-tariffs':
            body = dict(items=tariffs, currencies=[dict(code='SIM:VLR', name='Velora'), dict(code='SIM:SAX', name='Saxon')])
        elif unquote(name) == 'payment-tariffs/SIM:VLR':
            assert req.method == 'POST'
            payload = req.post_data_json
            tariff_writes.append(payload)
            tariffs[0].update({k: payload[k] for k in ('qr_free_minor', 'qr_one_minor', 'qr_two_minor', 'card_bps')})
            tariffs[0]['version'] += 1
            body = {'ok': True}
        elif name == 'actions/maintenance':
            confirmed.append(req.post_data_json)
            body = dict(ok=True, ran=[])
        elif name == path and name.endswith('/logout'):
            body = dict(ok=True)
        else:
            raise AssertionError((name, path, query))
    return route.fulfill(status=200, content_type='application/json', body=json.dumps(body))


def visible(p, text):
    p.locator('#content').get_by_text(text, exact=True).first.wait_for()
    p.wait_for_function("document.getElementById('content').getAttribute('aria-busy')==='false'")


def snap(p, name):
    assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'), name
    size = p.viewport_size
    if name.endswith('-desktop'):
        p.set_viewport_size({'width': 1440, 'height': 1050})
    else:
        p.set_viewport_size({'width': 390, 'height': 844})
    path = str(out / ('admin-' + name + '.png'))
    dialog = p.locator('dialog[open]')
    if ('role-editor' in name or 'tariff-editor' in name) and dialog.count() == 1:
        dialog.screenshot(path=path, animations='disabled')
    else:
        p.screenshot(path=path, full_page=False, animations='disabled')
    p.set_viewport_size(size)


with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH', '/usr/bin/chromium'),
                                 args=['--no-sandbox'])
    p = browser.new_page(viewport={'width': 390, 'height': 844}, reduced_motion='reduce')
    p.set_default_timeout(5000)
    errors = []
    p.on('pageerror', lambda e: errors.append(str(e)))
    p.route('https://velora.test/**', fixture)
    p.route('https://telegram.org/js/telegram-web-app.js', fixture)
    fail_overview_once = True
    p.goto('https://velora.test/mini?view=admin')
    p.get_by_role('alert').get_by_text('Данные не загрузились').wait_for()
    p.get_by_role('alert').get_by_role('button', name='Повторить').click()
    visible(p, 'Очередь работы')
    assert p.locator('#navigation').is_hidden()
    assert p.locator('.admin-workspace').evaluate('el => getComputedStyle(el).animationName') == 'none'
    for width in (320, 350, 390, 768, 1024):
        p.set_viewport_size({'width': width, 'height': 844})
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'), width
    snap(p, 'overview-desktop')
    p.set_viewport_size({'width': 390, 'height': 844})
    snap(p, 'overview-mobile')
    p.set_viewport_size({'width': 320, 'height': 700})
    keyboard_nav = p.get_by_role('navigation', name='Разделы управления')
    for button in keyboard_nav.get_by_role('button').all():
        bounds = button.bounding_box()
        assert bounds['x'] >= 0 and bounds['x'] + bounds['width'] <= 320, bounds
    keyboard_nav.get_by_role('button', name='Пользователи').focus()
    p.keyboard.press('Enter')
    visible(p, '@roman_north')
    assert p.evaluate("document.activeElement.id === 'admin-screen-title'")
    keyboard_nav.get_by_role('button', name='Обзор').focus()
    p.keyboard.press('Enter')
    visible(p, 'Очередь работы')
    p.set_viewport_size({'width': 390, 'height': 844})
    p.locator('#theme').click()
    snap(p, 'overview-light-mobile')
    p.locator('#theme').click()
    nav = p.get_by_role('navigation', name='Разделы управления')
    p.get_by_role('button', name='Заблокированные аккаунты', exact=False).click()
    visible(p, '@roman_north')
    assert calls[-1][1]['status'] == ['suspended']
    assert nav.get_by_role('button', name='Пользователи').get_attribute('aria-current') == 'page'
    p.get_by_role('group', name='Статус аккаунта').get_by_role('button', name='Все', exact=True).click()
    visible(p, '@roman_north')
    snap(p, 'users-desktop')
    p.get_by_role('group', name='Статус аккаунта').get_by_role('button', name='Активные').click()
    visible(p, 'Нет пользователей.')
    assert calls[-1][1] == {'page': ['0'], 'status': ['active']}
    p.get_by_role('button', name='Показать все').click()
    visible(p, '@roman_north')
    assert calls[-1][1] == {'page': ['0'], 'status': ['all']}
    nav.get_by_role('button', name='Обзор').click()
    visible(p, 'Очередь работы')
    p.get_by_role('button', name='Заявки на регистрацию банков', exact=False).click()
    visible(p, 'North Bank')
    assert calls[-1][1]['status'] == ['under_review']
    snap(p, 'applications-mobile')
    nav.get_by_role('button', name='Обзор').click()
    visible(p, 'Очередь работы')
    p.get_by_role('button', name='Обращения клиентов', exact=False).click()
    visible(p, ticket['subject'])
    assert calls[-1][1]['status'] == ['unassigned']
    snap(p, 'support-mobile')
    nav.get_by_role('button', name='Журнал').click()
    visible(p, 'Действие поддержки')
    p.get_by_label('Имя объекта или ID администратора').fill('123')
    p.get_by_role('button', name='Найти').click()
    visible(p, 'Действие поддержки')
    assert calls[-1][1] == {'page': ['0'], 'kind': ['all'], 'q': ['123']}
    p.get_by_text('Действие поддержки', exact=True).click()
    visible(p, 'Ответ по запросу клиента')
    p.evaluate("Object.defineProperty(navigator,'clipboard',{value:{writeText:async()=>{throw Error('disabled')}}})")
    p.get_by_role('button', name='Скопировать сводку страницы').click()
    visible(p, 'Копирование недоступно. Скопируйте выделенный текст вручную.')
    summary = json.loads(p.get_by_label('Сводка записей').input_value())
    assert summary == [{'time': now, 'action': 'support', 'target_kind': 'user'}], summary
    snap(p, 'audit-mobile')
    nav.get_by_role('button', name='Пользователи').click()
    p.get_by_role('group', name='Статус аккаунта').get_by_role('button', name='Заблокированы').click()
    visible(p, '@roman_north')
    p.get_by_role('button', name='@roman_north', exact=False).click()
    visible(p, 'ID аккаунта')
    profile = p.locator('.admin-user-group').filter(has=p.get_by_role('heading', name='Профиль', exact=True))
    assert not nav.count() and not p.get_by_role('tablist').count()
    assert not p.get_by_role('button', name='Журнал этого пользователя').count()
    back = p.get_by_role('button', name='Назад к списку')
    assert back.evaluate('el => getComputedStyle(el).backgroundColor') != 'rgba(0, 0, 0, 0)'
    snap(p, 'profile-desktop')
    p.evaluate("navigator.clipboard.writeText=async(text)=>{window.testCopied=text}")
    for label, expected in [('ID аккаунта', user_id), ('Почта', user['email']), ('Telegram ID', user['telegram'])]:
        profile.get_by_role('button', name='Копировать: '+label).click()
        assert p.evaluate('window.testCopied') == expected
    p.evaluate("() => { navigator.clipboard.writeText=async()=>{throw Error('disabled')}; }")
    profile.get_by_role('button', name='Копировать: ID аккаунта').click()
    fallback = profile.get_by_label('ID аккаунта для ручного копирования')
    assert fallback.input_value() == user_id
    assert fallback.evaluate('el => [el.selectionStart,el.selectionEnd]') == [0, len(user_id)]
    p.evaluate("navigator.clipboard.writeText=async(text)=>{window.testCopied=text}")
    profile.get_by_role('button', name='Копировать: ID аккаунта').click()
    fallback.wait_for(state='hidden')
    snap(p, 'profile-mobile')
    p.set_viewport_size({'width': 1024, 'height': 820})
    assert p.locator('.admin-focus-workspace').evaluate('el => el.clientWidth') > 820
    p.set_viewport_size({'width': 320, 'height': 700})
    p.get_by_role('button', name='Копировать: ID счёта').click()
    assert p.evaluate('window.testCopied') == account_id
    snap(p, 'accounts-mobile')
    p.get_by_role('button', name='Копировать: ID карты').click()
    assert p.evaluate('window.testCopied') == card_id
    snap(p, 'cards-mobile')
    assert p.locator('.admin-workspace details').count() == 0
    snap(p, 'roles-mobile')
    p.get_by_role('button', name='Регулятор · Не назначена', exact=False).click()
    edit = p.get_by_role('dialog', name='Регулятор · Не назначена')
    edit.get_by_text('Назначить', exact=True).click()
    edit.get_by_label('Причина').fill('Тест ролей')
    snap(p, 'role-editor-desktop')
    p.evaluate('window.confirmResult=false')
    edit.get_by_role('button', name='Сохранить полномочие').click()
    assert not roles
    p.evaluate('window.confirmResult=true')
    edit.get_by_role('button', name='Сохранить полномочие').click()
    visible(p, 'Регулятор · Назначена')
    assert roles[-1]['confirm'] is True and roles[-1]['enabled'] is True and roles[-1]['expected'] is False
    visible(p, 'Активные доступы')
    revoke_all = p.get_by_role('button', name='Отозвать все доступы', exact=False)
    p.get_by_role('button', name='Разблокировать аккаунт', exact=False).focus()
    p.keyboard.press('Shift+Tab')
    assert revoke_all.evaluate("el => document.activeElement === el")
    assert revoke_all.evaluate("el => getComputedStyle(el).outlineStyle") == 'solid'
    assert revoke_all.evaluate("el => getComputedStyle(el).borderTopWidth") == '1px'
    assert revoke_all.evaluate("el => getComputedStyle(el).borderTopColor") != p.get_by_role(
        'button', name='Завершить все сессии', exact=False
    ).evaluate("el => getComputedStyle(el).borderTopColor")
    snap(p, 'access-mobile')
    p.set_viewport_size({'width': 390, 'height': 844})
    back.click()
    visible(p, '@roman_north')
    assert calls[-1][1]['status'] == ['suspended']
    nav.get_by_role('button', name='Журнал').click()
    visible(p, 'Действие поддержки')
    p.get_by_role('button', name='Сбросить фильтры').click()
    visible(p, 'Действие поддержки')
    assert calls[-1][1] == {'page': ['0'], 'kind': ['all']}
    p.get_by_label('Имя объекта или ID администратора').fill('123')
    p.get_by_role('button', name='Найти').click()
    visible(p, 'Действие поддержки')
    p.get_by_text('Действие поддержки', exact=True).click()
    p.get_by_role('button', name='Открыть обращение').click()
    visible(p, 'Хотел проверить статус перевода.')
    snap(p, 'ticket-mobile')
    nav.get_by_role('button', name='Журнал').click()
    visible(p, 'Действие поддержки')
    p.get_by_role('group', name='Объект действия').get_by_role('button', name='Банки').click()
    visible(p, 'По этим условиям записей нет.')
    assert calls[-1][1] == {'page': ['0'], 'kind': ['bank'], 'q': ['123']}
    nav.get_by_role('button', name='Банки').click()
    p.get_by_role('button', name='Velora Bank', exact=False).click()
    visible(p, 'ID банка')
    p.get_by_role('button', name='Копировать: ID банка').click()
    assert p.evaluate('window.testCopied') == bank['id']
    snap(p, 'bank-profile-mobile')
    p.get_by_role('tab', name='Лицензии').click()
    visible(p, 'Приём депозитов · Действует')
    snap(p, 'bank-licenses-mobile')
    nav.get_by_role('button', name='Финансы').click()
    visible(p, 'Средства на счетах по валютам')
    snap(p, 'finance-mobile')
    visible(p, 'Авторизация карт Velora')
    issuer = p.get_by_role('region', name='Авторизация карт Velora')
    minutes = issuer.get_by_label('Срок резерва, минут')
    enable = issuer.get_by_label('Новые авторизации')
    save_issuer = issuer.get_by_role('button', name='Сохранить настройки Velora')
    assert minutes.input_value() == '15' and enable.input_value() == 'true'
    minutes.fill('61')
    assert not minutes.evaluate('field => field.checkValidity()')
    save_issuer.click()
    assert not issuer_writes
    minutes.fill('25')
    enable.select_option('false')
    p.evaluate('window.confirmResult=false')
    save_issuer.click()
    assert not issuer_writes
    p.evaluate('window.confirmResult=true')
    save_issuer.click()
    visible(p, 'Настройки сохранены.')
    assert issuer_writes == [{'enabled':False,'hold_seconds':1500,'version':1}]
    assert minutes.input_value() == '25' and enable.input_value() == 'false'
    issuer.screenshot(path=str(out/'admin-issuer-authorization-mobile.png'),animations='disabled')
    p.get_by_role('button', name='Тарифы платежей').click()
    visible(p, 'Тарифы платежей')
    visible(p, 'Тариф пока не настроен.')
    assert not nav.count()
    snap(p, 'tariffs-mobile')
    snap(p, 'tariffs-desktop')
    p.set_viewport_size({'width': 320, 'height': 760})
    p.get_by_role('button', name='Изменить тариф').click()
    dialog = p.get_by_role('dialog', name='Тариф · VLR')
    dialog.get_by_label('0% · до суммы включительно', exact=True).fill('2000000')
    dialog.get_by_role('button', name='Сохранить тариф').click()
    visible(p, 'Введите три возрастающих порога. Максимальный порог: 10 000 000.')
    assert not tariff_writes
    dialog.get_by_label('0% · до суммы включительно', exact=True).fill('110000,50')
    dialog.get_by_label('Оплата картой, %', exact=False).fill('2,75')
    snap(p, 'tariff-editor-desktop')
    p.evaluate('window.confirmResult=false')
    dialog.get_by_role('button', name='Сохранить тариф').click()
    assert not tariff_writes
    p.evaluate('window.confirmResult=true')
    dialog.get_by_role('button', name='Сохранить тариф').click()
    p.get_by_text('Изменения сохранены.', exact=True).wait_for()
    visible(p, '2.75%')
    assert tariff_writes == [dict(qr_free_minor='11000050', qr_one_minor='100000000', qr_two_minor='1000000000', card_bps=275, expected_version=1, confirm=True)]
    p.get_by_role('button', name='Финансы').click()
    visible(p, 'Средства на счетах по валютам')
    p.set_viewport_size({'width': 390, 'height': 844})
    nav.get_by_role('button', name='Система').click()
    visible(p, 'Проверка срока платежей')
    snap(p, 'system-mobile')
    p.evaluate('window.confirmResult=false')
    p.get_by_role('button', name='Запустить фоновые задачи', exact=False).click()
    assert not confirmed
    p.evaluate('window.confirmResult=true')
    p.get_by_role('button', name='Запустить фоновые задачи', exact=False).click()
    p.get_by_text('Обработано задач: 0.', exact=True).wait_for()
    assert confirmed == [{'confirm': True}]
    assert not errors, errors
    p.close()
    blocked_issuer = True
    delegated = browser.new_page(viewport={'width': 390, 'height': 844})
    delegated.route('https://velora.test/**', fixture)
    delegated.route('https://telegram.org/js/telegram-web-app.js', fixture)
    delegated.goto('https://velora.test/mini?view=admin')
    with delegated.expect_response(lambda response: response.url.endswith('/admin/card-authorization')) as denied_settings:
        delegated.get_by_role('navigation', name='Разделы управления').get_by_role('button', name='Финансы').click()
    assert denied_settings.value.status == 403
    visible(delegated, 'Средства на счетах по валютам')
    assert not delegated.get_by_role('region', name='Авторизация карт Velora').count()
    assert not delegated.get_by_text('Не удалось получить настройки.', exact=False).count()
    delegated.close()
    blocked_overview = True
    denied = browser.new_page(viewport={'width': 390, 'height': 844})
    denied.route('https://velora.test/**', fixture)
    denied.route('https://telegram.org/js/telegram-web-app.js', fixture)
    denied.goto('https://velora.test/mini?view=admin')
    denied.get_by_text('Ваш Telegram ID не имеет административного доступа.').wait_for()
    assert denied.locator('#signed').is_hidden()
    assert not denied.get_by_role('navigation', name='Разделы управления').count()
    denied.close()
    browser.close()

print('PASS: focused owner user flow and back, ID copy/fallback, role editor, issuer settings including delegated-access denial, tariff validation and save, dashboard, audit, and responsive layouts')
