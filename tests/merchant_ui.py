#!/usr/bin/env python3
"""Real merchant assets with a mocked HTTP contract, not live API or physical device QA."""
import json
import os
import re
from time import time as clock_now
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from playwright.sync_api import expect, sync_playwright

root = Path(__file__).resolve().parents[1]
web = root / 'apps' / 'web'
out = Path(os.environ.get('VELORA_MERCHANT_SCREENSHOTS', '/tmp/velora-merchant-screenshots'))
out.mkdir(parents=True, exist_ok=True)
URL = 'http://localhost:8765/merchant'
NOW = '2026-12-01T10:00:00Z'
FUTURE = '2099-12-01T10:15:00Z'
C = '11111111-1111-4111-8111-111111111111'
M = '22222222-2222-4222-8222-222222222222'
T = '33333333-3333-4333-8333-333333333333'
M2 = '28282828-2828-4282-8282-282828282828'
T2 = '38383838-3838-4383-8383-383838383838'
KEY = '44444444-4444-4444-8444-444444444444'
SUBSCRIPTION = '55555555-5555-4555-8555-555555555555'
P = '55555555-5555-4555-8555-555555555555'
H = '66666666-6666-4666-8666-666666666666'
V = '63636363-6363-4363-8363-636363636363'
A = '64646464-6464-4464-8464-646464646464'
TOKEN = 'a' * 64
DEVICE = 'vpos_' + 'b' * 64


def item(id, text, amount, status):
    return {'id': id, 'description': text, 'amount_minor': amount, 'status': status,
            'terminal_id': T, 'merchant': 'Студия Форма', 'terminal': 'Онлайн-заказы',
            'created_at': NOW, 'expires_at': FUTURE, 'is_merchant': True}


payments = [
    item('77777777-7777-4777-8777-777777777777', 'Аренда студии', '250000', 'authorized'),
    item('88888888-8888-4888-8888-888888888888', 'Заказ № 248', '124900', 'captured'),
    item('99999999-9999-4999-8999-999999999999', 'Печать фотокниги', '42000', 'pending'),
]
merchants = [
    {'id': M, 'company_id': C, 'name': 'Студия Форма', 'terminals': [{'id': T, 'name': 'Онлайн-заказы'}]},
    {'id': M2, 'name': 'Буксир', 'card_authorization_enabled':False, 'authorization_amount_minor':'500',
     'terminals':[{'id':T2,'name':'Второй сайт','authorization_amount_minor':'999'}]},
]
companies = [{'id': C, 'name': 'Студия Форма', 'balance_minor': '890000'}]


class Server:
    signed = False
    credential = None
    captures = []
    terminal_defaults = []
    shop_policy = {'enabled':True,'amount_minor':None,'version':0}
    shop_posts = []
    subscription_status = 'offered'
    subscription_posts = []
    conflict = False
    paginate = False

    def serve(self, route):
        req = route.request
        u = urlsplit(req.url)
        path, q = u.path, parse_qs(u.query)
        method = req.method
        body = req.post_data_json if req.post_data else {}
        status = 200

        if not path.startswith('/api/v1/'):
            files = {'/merchant': ('merchant.html','text/html'), '/assets/merchant.css': ('merchant.css','text/css'),
                     '/assets/merchant.js': ('merchant.js','application/javascript'),
                     '/assets/history-sheet.js': ('history-sheet.js','application/javascript'),
                     '/assets/interaction.css': ('interaction.css','text/css'),
                     '/assets/velora-mark.svg': ('velora-mark.svg','image/svg+xml')}
            if path not in files:
                route.fulfill(status=404)
                return
            name, mime = files[path]
            route.fulfill(status=200, body=(web/name).read_bytes(), content_type=mime,
                          headers={'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'"})
            return
        path = path[7:]
        if path == '/service-links':
            result = {'bank':'https://bank.example.test','pay':'https://pay.example.test','terminal':'https://point.example.test'}
        elif path == '/auth/email/login':
            assert body['email'] == 'demo@example.test'
            if body['code'] != '112233':
                status, result = 403, {'error':'mfa_required'}
            else:
                result = {'token': TOKEN}
        elif path == '/auth/browser/session':
            assert req.headers['authorization'] == 'Bearer ' + TOKEN
            self.signed, result = True, {'ok':True}
        elif not self.signed:
            status, result = 401, {'error':'unauthorized'}
        elif path == '/auth/browser/logout':
            self.signed, result = False, {'ok':True}
        elif path == '/me':
            result = {'username':'forma.studio'}
        elif path == '/companies':
            result = {'items': companies}
        elif path == '/network/quote':
            result = {'version': 4, 'merchant_fee_minor':'12000','terminal_fee_minor':'7000'}
        elif path == '/network/merchants':
            result = {'items': merchants}
        elif path == '/network/merchant-payments':
            items = [p for p in payments if (not q.get('search') or q['search'][0] in p['description'])
                     and (not q.get('status') or q['status'][0] == p['status'])
                     and (not q.get('terminal') or q['terminal'][0] == p['terminal_id'])]
            next_cursor=None
            if self.paginate and q.get('limit') == ['14']:
                if q.get('before') == ['page-two']:
                    items=items[-1:]
                else:
                    assert len(items)>1
                    items,next_cursor=items[:-1],'page-two'
            result = {'items':items,'next_cursor':next_cursor,'summary':{'captured_minor':'124900','authorized_minor':'250000'}}
        elif path == '/network/payments' and method == 'POST':
            assert len(req.headers['idempotency-key']) == 36
            if body.get('card_authorization') and not self.shop_policy['enabled']:
                result = {'error':'merchant_card_authorization_disabled'}
                route.fulfill(status=409,content_type='application/json',body=json.dumps(result))
                return
            if body.get('card_authorization'):
                assert body == {'terminal_id':T,'description':'Авторизация заказа','amount_minor':'200',
                                'card_authorization':True}
                payment = {**item(A,body['description'],body['amount_minor'],'authorized'),
                           'hold_expires_at':int(clock_now())+600,'card_authorization':True,'payment_method':'card',
                           'captured_amount_minor':None,'fee_minor':'5','merchant_net_minor':'195'}
            else:
                assert body == {'terminal_id':T,'description':'Заказ № 723','amount_minor':'18050'}
                payment = item(P,body['description'],body['amount_minor'],'pending')
            payments.insert(0,payment)
            result = {'id':payment['id'],'status':payment['status']}
        elif path.startswith('/network/payments/'):
            bits = path.split('/')
            p = next(p for p in payments if p['id'] == bits[3])
            if method == 'POST':
                action = bits[-1]
                if action == 'capture' and p.get('card_authorization'):
                    assert body == {'amount_minor':'150'}
                    p['captured_amount_minor'] = body['amount_minor']
                    self.captures.append(body)
                else:
                    assert action != 'capture' or not p.get('verification_only')
                    assert not req.post_data
                p['status'] = {'refund':'refunded','cancel':'cancelled','capture':'captured'}[action]
            result = p
        elif path == f'/network/merchants/{M}/card-authorization':
            if method == 'POST':
                assert set(body) == {'enabled','amount_minor','version'}
                self.shop_posts.append(body)
                if self.conflict:
                    self.shop_policy.update(amount_minor='300',version=self.shop_policy['version']+1)
                    self.conflict = False
                if body['version'] != self.shop_policy['version']:
                    status, result = 409, {'error':'state_changed'}
                else:
                    self.shop_policy.update(body,version=body['version']+1)
                    result = self.shop_policy
                merchants[0].update(card_authorization_enabled=self.shop_policy['enabled'],
                                    authorization_amount_minor=self.shop_policy['amount_minor'])
            else:
                result = self.shop_policy
        elif path == f'/network/merchants/{M}/subscriptions':
            if method == 'POST':
                assert len(req.headers['idempotency-key']) == 36
                assert body['subscription_id'] == SUBSCRIPTION and body['version']==2
                assert body['confirmed'] == (body['operation']=='accept')
                self.subscription_posts.append(body)
                self.subscription_status={'accept':'accepted','cancel':'cancelled'}[body['operation']]
                result={'id':SUBSCRIPTION,'status':self.subscription_status}
            else:
                result={'items':[{'id':SUBSCRIPTION,'status':self.subscription_status,'title':'Студийный тариф',
                    'version':2,'amount_minor':'1500','period_days':30,'card_bps':350,'plan_retired':False,
                    'paid_until':None}]}
        elif path == f'/network/terminals/{T}/authorization':
            terminal = merchants[0]['terminals'][0]
            if method == 'POST':
                assert body in [{'amount_minor':'200'}, {'amount_minor':None}]
                self.terminal_defaults.append(body['amount_minor'])
                terminal['authorization_amount_minor'] = body['amount_minor']
            result = {'amount_minor':terminal.get('authorization_amount_minor')}
        elif path == f'/network/terminals/{T}/credential':
            if method == 'POST':
                assert body == {'expected_id': None}
                self.credential = {'id':KEY,'active':True,'expires_at':FUTURE}
                result = {**self.credential,'device_key':DEVICE}
            else:
                result = {'credential':self.credential}
        else:
            raise AssertionError((method,path))
        route.fulfill(status=status,content_type='application/json',body=json.dumps(result))


with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH','/usr/bin/chromium'), args=['--no-sandbox'])
    p = browser.new_page(viewport={'width':390,'height':844},is_mobile=True,has_touch=True,device_scale_factor=1)
    p.set_default_timeout(5000)
    faults = []
    p.on('pageerror',lambda e: faults.append(str(e)))
    observe_csp = """window.policyErrors = []; document.addEventListener('securitypolicyviolation',
      e => policyErrors.push([e.violatedDirective, e.blockedURI, e.sourceFile]));"""
    p.add_init_script(observe_csp)
    server = Server()
    p.route('http://localhost:8765/**',server.serve)
    p.goto(URL)
    expect(p.locator('#gate')).to_be_visible()
    stage = p.locator('.gate-art')
    assert stage.get_attribute('aria-hidden') == 'true'
    assert not stage.locator('button, a, [tabindex]').count()
    expect(stage).to_have_css('background-image', 'none')
    expect(stage).to_have_css('cursor', 'auto')
    expect(stage).to_have_attribute('data-in-view','')
    expect(stage.locator('.gate-card')).to_have_count(4)
    canonical_pay = re.search(r'd="([^"]+)" fill="currentColor"/><path d="([^"]+)" fill="currentColor"',
                              (web/'products.js').read_text().split('function cardNetworkMark',1)[1]).groups()
    faces = stage.locator('.gate-card-face')
    assert faces.evaluate_all(
        '''(faces, canonical) => faces.every(face => {
            const issuer = face.querySelector('.gate-card-issuer');
            const lockup = face.querySelector('.gate-card-network');
            const paths = [...lockup.querySelectorAll('svg path')].map(path => path.getAttribute('d'));
            return issuer.textContent === 'velora.' && lockup.textContent === 'Velora Pay' &&
              paths.length === 2 && paths.every((path,index) => path === canonical[index]) &&
              issuer.offsetParent === face && issuer.offsetLeft < face.clientWidth * .12 &&
              issuer.offsetTop < face.clientHeight * .15 && lockup.offsetLeft > issuer.offsetLeft &&
              lockup.offsetTop > face.clientHeight * .6;
        })''', list(canonical_pay))
    p.screenshot(path=out/'merchant-card-brand-settled-mobile.png',full_page=True,animations='disabled')
    delays = stage.locator('.gate-card-face').evaluate_all(
        'faces => faces.map(face => getComputedStyle(face).animationDelay)')
    assert len(set(delays)) == 4, delays
    p.emulate_media(reduced_motion='reduce')
    assert set(stage.locator('.gate-card-face').evaluate_all(
        'faces => faces.map(face => getComputedStyle(face).animationName)')) == {'none'}
    original = stage.locator('.gate-card').evaluate_all(
        'cards => cards.map(card => getComputedStyle(card).transform)')
    stage.tap()
    assert stage.locator('.gate-card').evaluate_all(
        'cards => cards.map(card => getComputedStyle(card).transform)') == original
    assert stage.locator('.gate-card').evaluate_all(
        'cards => cards.map(card => Number(getComputedStyle(card).zIndex))') == [1, 2, 3, 4]
    p.emulate_media(reduced_motion='no-preference')
    p.screenshot(path=str(out/'merchant-login-mobile.png'),full_page=True,animations='disabled')

    desktop = browser.new_page(viewport={'width':1366,'height':844})
    desktop.add_init_script(observe_csp)
    desktop.route('http://localhost:8765/**', Server().serve)
    desktop.goto(URL)
    art = desktop.locator('.gate-art')
    expect(art).to_have_attribute('data-in-view','')
    for time in [90, 280, 680]:
        art.evaluate('''(node, moment) => {
            for (const animation of node.getAnimations({subtree:true})) {
                if (animation.animationName !== 'merchant-card-in') continue;
                animation.pause();
                animation.currentTime = moment;
            }
        }''', time)
        art.screenshot(path=out / f'merchant-card-motion-{time:03}.png')
    desktop.screenshot(path=out/'merchant-login-desktop.png',full_page=True,animations='disabled')
    bounds = art.bounding_box()
    desktop.mouse.move(bounds['x'] + bounds['width'] * .83, bounds['y'] + bounds['height'] * .71)
    expect(art.locator('.gate-card').first).to_have_attribute('style',re.compile('--move-x'))
    movements = art.locator('.gate-card').evaluate_all(
        'cards => cards.map(card => card.style.getPropertyValue("--move-x"))')
    assert len(set(movements)) == 4 and all(movements), movements
    desktop.mouse.move(1,1)
    assert not art.locator('.gate-card').first.evaluate('card => card.style.getPropertyValue("--move-x")')
    desktop.keyboard.press('Tab')
    expect(desktop.locator('.gate-story .brand')).to_be_focused()
    desktop.keyboard.press('Tab')
    expect(desktop.locator('#login-email')).to_be_focused()
    assert art.locator('.gate-card').evaluate_all('''cards => {
        const layers = cards.map(card => Number(getComputedStyle(card).zIndex));
        const centers = cards.map(card => { const r = card.getBoundingClientRect(); return r.left + r.width / 2; });
        return layers.every((layer,i) => layer === i+1) && centers.every((x,i) => i === 0 || x > centers[i-1]);
    }''')
    assert desktop.evaluate('window.policyErrors') == []
    desktop.screenshot(path=out/'merchant-card-focus-desktop.png',full_page=True,animations='disabled')
    desktop.close()
    p.locator('#login-email').fill('demo@example.test')
    p.locator('#login-password').fill('fixture_password_123')
    p.locator('#login-submit').click()
    expect(p.locator('#login-code')).to_be_visible()
    p.locator('#login-code').fill('112233')
    p.locator('#login-submit').click()
    expect(p.locator('#stat-volume')).to_contain_text('1 249,00 VLR')
    for w in [320,360,390,768,1366]:
        p.set_viewport_size({'width':w,'height':844})
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'),w
    p.screenshot(path=str(out/'merchant-overview-desktop.png'),full_page=True)
    p.set_viewport_size({'width':390,'height':844})
    p.screenshot(path=str(out/'merchant-overview-mobile.png'),full_page=True)
    # The same read-only details sheet is available from the dashboard feed and the full history.
    recent = p.locator('#recent-payments .record').filter(has_text='Заказ № 248')
    recent.focus()
    recent.press('Enter')
    sheet = p.locator('#dialog')
    expect(sheet).to_have_class(re.compile('velora-history-sheet'))
    expect(sheet).to_contain_text('Заказ № 248')
    p.emulate_media(reduced_motion='reduce')
    assert sheet.evaluate("el=>getComputedStyle(el).animationName") == 'none'
    assert sheet.evaluate("el=>Math.abs(el.getBoundingClientRect().bottom-innerHeight)<1")
    p.screenshot(path=out/'merchant-payment-sheet-mobile.png',animations='disabled')
    p.evaluate('history.back()')
    expect(sheet).to_be_hidden()
    expect(recent).to_be_focused()
    expect(p.locator('#view-overview')).to_be_visible()
    p.emulate_media(reduced_motion='no-preference')
    p.locator('#overview-create').click()
    expect(sheet).not_to_have_class(re.compile('velora-history-sheet'))
    invoice_type = p.get_by_label('Вид счёта')
    expect(invoice_type).to_have_value('standard')
    expect(invoice_type.locator('option')).to_have_text(['Обычный счёт','Авторизация карты'])
    expect(p.get_by_label('Срок резерва')).to_have_count(0)
    p.get_by_label('Назначение').fill('Заказ № 723')
    p.get_by_label('Сумма, VLR').fill('180,50')
    p.screenshot(path=str(out/'merchant-invoice-mobile.png'),full_page=True)
    p.get_by_role('button',name='Создать ссылку').click()
    expect(p.get_by_label('Ссылка на оплату')).to_have_value('https://pay.example.test/'+P)
    p.locator('#dialog-close').click()
    p.locator('[data-view="payments"]').click()
    expect(p.locator('#all-payments')).to_contain_text('Заказ № 723')
    listed = p.locator('#all-payments .record').filter(has_text='Заказ № 723')
    listed.click()
    expect(sheet).to_have_class(re.compile('velora-history-sheet'))
    expect(sheet).to_contain_text('Заказ № 723')
    p.keyboard.press('Escape')
    expect(sheet).to_be_hidden()
    expect(listed).to_be_focused()
    p.screenshot(path=str(out/'merchant-payments-mobile.png'),full_page=True)
    for w in [320,390,768,1024,1366]:
        p.set_viewport_size({'width':w,'height':844})
        assert p.evaluate('document.documentElement.scrollWidth <= innerWidth'), w
        status_box = p.locator('#filter-status').bounding_box()
        register_box = p.locator('#filter-terminal').bounding_box()
        assert abs(status_box['y'] - register_box['y']) < 1, (w,status_box,register_box)
        if w <= 720:
            assert abs(status_box['width'] - register_box['width']) < 1
        assert p.locator('#filters button[type=submit]').bounding_box()['width'] < 130
    p.screenshot(path=out/'merchant-payments-desktop.png',full_page=True,animations='disabled')
    p.set_viewport_size({'width':390,'height':844})
    p.locator('#filter-search').fill('нет такого счёта')
    p.locator('#filters button[type=submit]').click()
    expect(p.locator('#filter-result')).to_have_text('Показано по фильтрам: 0')
    expect(p.locator('#all-payments')).to_contain_text('По выбранным фильтрам платежей нет.')
    p.screenshot(path=str(out/'merchant-filter-empty-mobile.png'),full_page=True)
    p.locator('#filter-reset').click()
    expect(p.locator('#filter-search')).to_be_focused()
    expect(p.locator('#filter-result')).to_be_hidden()
    expect(p.locator('#all-payments .record')).to_have_count(4)
    server.paginate=True
    p.locator('#filters button[type=submit]').click()
    expect(p.locator('#all-payments .record')).to_have_count(3)
    p.locator('#more').click()
    older = p.locator('#all-payments .record').filter(has_text='Печать фотокниги')
    expect(older).to_be_visible()
    older.click()
    expect(sheet).to_have_class(re.compile('velora-history-sheet'))
    expect(sheet).to_contain_text('Печать фотокниги')
    p.locator('#dialog-close').click()
    expect(sheet).to_be_hidden()
    expect(older).to_be_focused()
    server.paginate=False
    p.locator('#filter-status').select_option('authorized')
    p.locator('#filters button[type=submit]').click()
    expect(p.locator('#all-payments .record')).to_have_count(1)
    p.locator('#all-payments .record').click()
    p.get_by_role('button',name='Списать резерв').click()
    p.get_by_role('button',name='Подтвердить').click()
    expect(p.locator('#all-payments .record')).to_have_count(0)
    p.locator('#filter-status').select_option('captured')
    p.locator('#filters button[type=submit]').click()
    p.locator('#all-payments .record').filter(has_text='Аренда студии').click()
    p.get_by_role('button',name='Вернуть оплату').click()
    p.get_by_role('button',name='Подтвердить').click()
    expect(p.locator('#all-payments .record')).to_have_count(1)
    payments[:0] = [
        {**item(H,'Длинный резерв','18050','authorized'),'expires_at':NOW,'hold_expires_at':int(clock_now())+900,
         'authorization_hold_seconds':900,'verification_only':False,'payment_method':'card'},
        {**item(V,'Проверка карты','18050','authorized'),'hold_expires_at':int(clock_now())+60,
         'authorization_hold_seconds':60,'verification_only':True,'payment_method':'card',
         'fee_minor':'1234','merchant_net_minor':'16816'},
    ]
    p.locator('#filter-reset').click()
    expect(p.locator('#filter-result')).to_be_hidden()
    hold = next(payment for payment in payments if payment['id'] == H)
    row = p.locator('#all-payments .record').filter(has_text='Длинный резерв')
    row.click()
    expect(p.get_by_role('button',name='Списать резерв')).to_be_visible()
    expect(p.locator('.payment-hold strong')).to_have_text('Резерв со сроком')
    expect(p.locator('.payment-hold')).to_contain_text('Списание возможно до:')
    p.locator('#dialog-close').click()
    hold['hold_expires_at'] = int(clock_now()) - 1
    row.click()
    expect(p.get_by_role('button',name='Обновить статус')).to_be_visible()
    expect(p.get_by_role('button',name='Списать резерв')).to_have_count(0)
    p.locator('#dialog-close').click()
    p.locator('#all-payments .record').filter(has_text='Проверка карты').click()
    expect(p.locator('.payment-hold strong')).to_have_text('Проверка карты без списания')
    expect(p.get_by_role('button',name='Списать резерв')).to_have_count(0)
    expect(p.get_by_text('К зачислению',exact=False)).to_have_count(0)
    p.locator('#dialog-close').click()

    p.locator('[data-view="terminals"]').click()
    expect(p.locator('#view-terminals')).to_be_visible()
    shop_settings = p.get_by_role('button',name='Авторизация карты: Студия Форма')
    shop_settings.click()
    enabled = p.get_by_role('checkbox',name='Разрешить авторизацию карты')
    shop_amount = p.get_by_label('Сумма по умолчанию, VLR')
    save_shop = p.get_by_role('button',name='Сохранить',exact=True)
    expect(enabled).to_be_checked()
    expect(shop_amount).to_have_value('')
    shop_amount.fill('0')
    save_shop.click()
    expect(shop_amount).to_have_js_property('validationMessage','Введите положительную сумму, например 2,00, или оставьте поле пустым.')
    assert server.shop_posts == []
    shop_amount.fill('3,50')
    p.screenshot(path=str(out/'merchant-shop-authorization-mobile.png'),full_page=True,animations='disabled')
    server.conflict = True
    save_shop.click()
    expect(p.locator('#dialog-message')).to_contain_text('Настройки изменились в другом окне')
    expect(shop_amount).to_have_value('3,00')
    shop_amount.fill('3,50')
    save_shop.click()
    expect(p.get_by_text('Авторизация карты: Разрешена · 3,50 VLR по умолчанию')).to_be_visible()
    assert server.shop_posts == [{'enabled':True,'amount_minor':'350','version':0},
                                 {'enabled':True,'amount_minor':'350','version':1}]
    p.set_viewport_size({'width':320,'height':844})
    assert p.evaluate('document.documentElement.scrollWidth <= innerWidth')
    p.set_viewport_size({'width':1366,'height':900})
    p.screenshot(path=str(out/'merchant-shop-settings-desktop.png'),full_page=True,animations='disabled')
    p.set_viewport_size({'width':390,'height':844})
    shop_settings.click()
    expect(shop_amount).to_have_value('3,50')
    enabled.uncheck()
    save_shop.click()
    expect(p.locator('#merchants article').first).to_contain_text('Авторизация карты: Отключена')
    p.locator('[data-view="payments"]').click()
    p.locator('#view-payments [data-open="invoice"]').click()
    expect(invoice_type).to_have_value('standard')
    expect(invoice_type.locator('option[value="authorize"]')).to_have_attribute('disabled','')
    expect(invoice_type.locator('option[value="authorize"]')).to_have_attribute('hidden','')
    expect(p.get_by_label('Сумма, VLR')).to_have_value('')
    p.locator('#dialog-close').click()
    p.locator('[data-view="terminals"]').click()
    shop_settings.click()
    expect(enabled).not_to_be_checked()
    expect(shop_amount).to_have_value('3,50')
    enabled.check()
    save_shop.click()
    expect(p.locator('#merchants article').first).to_contain_text('3,50 VLR по умолчанию')

    p.locator('[data-view="payments"]').click()
    p.locator('#view-payments [data-open="invoice"]').click()
    register = p.locator('#dialog-content select').first
    invoice_type.select_option('authorize')
    expect(p.get_by_label('Лимит авторизации, VLR')).to_have_value('3,50')
    register.select_option(T2)
    expect(invoice_type).to_have_value('standard')
    expect(invoice_type.locator('option[value="authorize"]')).to_have_attribute('disabled','')
    expect(p.get_by_label('Сумма, VLR')).to_have_value('')
    register.select_option(T)
    expect(invoice_type.locator('option[value="authorize"]')).not_to_have_attribute('disabled','')
    invoice_type.select_option('authorize')
    expect(p.get_by_label('Лимит авторизации, VLR')).to_have_value('3,50')
    # Another cabinet disabled the store since the create dialog fetched it.
    server.shop_policy.update(enabled=False,version=server.shop_policy['version']+1)
    merchants[0]['card_authorization_enabled'] = False
    p.get_by_label('Назначение').fill('Отменённая настройка')
    p.get_by_role('button',name='Создать ссылку').click()
    expect(p.locator('#dialog-message')).to_contain_text('авторизация карты отключена')
    expect(invoice_type).to_have_value('standard')
    expect(p.get_by_label('Сумма, VLR')).to_have_value('')
    p.locator('#dialog-close').click()
    p.locator('[data-view="terminals"]').click()
    shop_settings.click()
    expect(enabled).not_to_be_checked()
    enabled.check()
    save_shop.click()
    expect(p.locator('#merchants article').first).to_contain_text('3,50 VLR по умолчанию')

    settings = p.get_by_role('button',name='Сумма для кассы',exact=True).first
    settings.click()
    pref = p.get_by_label('Сумма авторизации, VLR')
    expect(pref).to_have_value('')
    pref.fill('2,00')
    p.get_by_role('button',name='Сохранить',exact=True).click()
    expect(p.get_by_text('Сумма авторизации: 2,00 VLR')).to_be_visible()
    assert server.terminal_defaults == ['200']
    settings.click()
    expect(pref).to_have_value('2,00')
    p.screenshot(path=str(out/'merchant-authorization-terminal-mobile.png'),full_page=True,animations='disabled')
    p.locator('#dialog-close').click()

    p.locator('[data-view="payments"]').click()
    p.locator('#view-payments [data-open="invoice"]').click()
    p.get_by_label('Вид счёта').select_option('authorize')
    cap = p.get_by_label('Лимит авторизации, VLR')
    expect(cap).to_have_value('2,00')
    cap.fill('2,50')
    expect(cap).to_have_value('2,50')
    cap.fill('2,00')
    expect(p.get_by_label('Срок резерва')).to_have_count(0)
    p.get_by_label('Назначение').fill('Авторизация заказа')
    p.screenshot(path=str(out/'merchant-authorization-create-mobile.png'),full_page=True,animations='disabled')
    p.get_by_role('button',name='Создать ссылку').click()
    p.get_by_role('button',name='Открыть счёт').click()
    expect(p.get_by_text('Лимит авторизации: 2,00 VLR')).to_be_visible()
    expect(p.get_by_text('К зачислению',exact=False)).to_have_count(0)
    p.get_by_role('button',name='Списать',exact=True).click()
    final = p.get_by_label('Сумма списания, VLR')
    confirm_capture = p.get_by_role('button',name='Подтвердить списание')
    expect(final).to_have_value('2,00')
    final.fill('2,01')
    expect(confirm_capture).to_be_disabled()
    p.get_by_role('button',name='Назад',exact=True).click()
    expect(p.get_by_role('button',name='Снять резерв',exact=True)).to_be_visible()
    assert server.captures == []
    p.get_by_role('button',name='Списать',exact=True).click()
    final.fill('1,50')
    expect(p.get_by_text('Освободится из резерва: 0,50 VLR')).to_be_visible()
    p.screenshot(path=str(out/'merchant-authorization-capture-mobile.png'),full_page=True,animations='disabled')
    confirm_capture.click()
    auth_row = p.locator('#all-payments .record').filter(has_text='Авторизация заказа')
    expect(auth_row.locator('.record-amount')).to_have_text('1,50 VLR')
    expect(auth_row).to_contain_text('Лимит: 2,00 VLR')
    assert server.captures == [{'amount_minor':'150'}]
    auth_row.click()
    expect(p.locator('#dialog-content .amount')).to_have_text('1,50 VLR')
    expect(p.get_by_text('Лимит авторизации: 2,00 VLR')).to_be_visible()
    expect(p.get_by_text('Освобождено из резерва: 0,50 VLR')).to_be_visible()
    p.locator('#dialog-close').click()
    p.locator('[data-view="terminals"]').click()
    settings.click()
    p.get_by_role('button',name='Сбросить сумму').click()
    expect(p.get_by_text('Сумма авторизации сброшена.')).to_be_visible()
    assert server.terminal_defaults == ['200',None]
    p.locator('[data-view="terminals"]').click()
    expect(p.locator('#view-terminals')).to_be_visible()
    p.screenshot(path=str(out/'merchant-terminals-mobile.png'),full_page=True)
    p.get_by_role('button',name='Подписки на тарифы').first.click()
    expect(p.get_by_text('Студийный тариф',exact=True)).to_be_visible()
    expect(p.get_by_text('15,00 VLR за 30 дн. · VelCard 3,50%',exact=True)).to_be_visible()
    p.get_by_role('button',name='Условия и согласие').click()
    expect(p.get_by_role('heading',name='Согласие на подписку')).to_be_visible()
    expect(p.get_by_text('Комиссия VelCard после оплаты: 3,50%')).to_be_visible()
    expect(p.get_by_role('button',name='Принять условия')).to_be_disabled()
    assert server.subscription_posts == []
    p.screenshot(path=str(out/'merchant-subscription-consent-mobile.png'),full_page=True)
    p.get_by_role('checkbox',name='Я согласен на периодические списания по указанным условиям').check()
    p.get_by_role('button',name='Принять условия').click()
    expect(p.get_by_text('Ожидает первый взнос. До списания действует прежний тариф.')).to_be_visible()
    assert [r['operation'] for r in server.subscription_posts] == ['accept']
    p.get_by_role('button',name='Отменить подписку').click()
    p.get_by_role('button',name='Подтвердить').click()
    expect(p.get_by_text('Отменено',exact=True)).to_be_visible()
    assert [r['operation'] for r in server.subscription_posts] == ['accept','cancel']
    p.locator('#dialog-close').click()
    p.get_by_role('button',name='Доступ кассы').first.click()
    p.get_by_role('button',name='Выпустить ключ').click()
    p.get_by_role('button',name='Выпустить ключ').click()
    expect(p.get_by_label('Ключ кассы',exact=True)).to_have_value(DEVICE)
    p.locator('#dialog-close').click()
    expect(p.get_by_label('Ключ кассы',exact=True)).to_have_count(0)
    assert p.evaluate('localStorage.length + sessionStorage.length') == 0
    p.locator('#logout').click()
    expect(p.locator('#gate')).to_be_visible()
    assert not faults, faults
    assert p.evaluate('window.policyErrors') == []
    browser.close()
print('PASS: merchant login/MFA, issuer link, ordinary/authorization invoice modes, versioned shop policies and defaults, custom terminal amount, partial capture, legacy hold/verification UI, payment filters/capture/refund, terminals, credential, logout, mobile widths')
