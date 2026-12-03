#!/usr/bin/env python3
"""Chromium runs the real checkout JS on narrow screens with a mocked bank/Telegram bridge."""
from html.parser import HTMLParser
from pathlib import Path
import os
import time

from playwright.sync_api import sync_playwright

root = Path(__file__).resolve().parents[1]
web = root / 'apps/web'
out = Path(os.environ.get('VELORA_SCREENSHOTS', '/tmp/velora-qa-artifacts'))
out.mkdir(parents=True, exist_ok=True)
pid = 'd4444444-4444-4444-8444-444444444444'
card = 'c3333333-3333-4333-8333-333333333333'
pan = '01234567890123457'
endpoint = '/api/v1/pay/checkout/' + pid
hosted = 'https://pay.velora.test/' + pid
pinfo = {'id': pid, 'status': 'pending', 'amount_minor': '2500', 'currency': 'SIM:VLR',
         'merchant': 'Luma Books', 'terminal': 'Касса 01', 'description': 'Блокнот и ежедневник',
         'bank_url': 'https://bank.velora.test/bank?checkout=' + pid, 'fast_pay': True,
         'expires_at': '2099-12-29T16:00:00Z'}


class CheckoutPanel(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=False)
        self.active = False
        self.content = ''
        self.closed = False

    def handle_starttag(self, tag, attrs):
        if tag == 'section' and dict(attrs).get('data-panel') == 'checkout':
            self.active = True
        if self.active and not self.closed:
            self.content += self.get_starttag_text() if tag != 'section' else '<section>'

    def handle_endtag(self, tag):
        if self.active and not self.closed:
            self.content += f'</{tag}>'
            self.closed = tag == 'section'

    def handle_data(self, data):
        if self.active and not self.closed:
            self.content += data

    def handle_charref(self, name):
        self.handle_data(f'&#{name};')

    def handle_entityref(self, name):
        self.handle_data(f'&{name};')


def layout(page):
    for w in [320, 360, 390, 768, 1366]:
        page.set_viewport_size({'width': w, 'height': 844})
        assert page.evaluate('document.documentElement.scrollWidth <= innerWidth'), w
    page.set_viewport_size({'width': 390, 'height': 844})


def asset(name):
    return (web / name).read_text()


with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.environ.get('CHROMIUM_PATH', '/usr/bin/chromium'), args=['--no-sandbox'])
    p = browser.new_page(viewport={'width': 390, 'height': 844})
    errors = []
    p.on('pageerror', lambda e: errors.append(str(e)))
    p.route(hosted, lambda r: r.fulfill(body=asset('pay-checkout.html'), content_type='text/html'))
    p.route('**/assets/pay-checkout.css', lambda r: r.fulfill(body=asset('pay-checkout.css'), content_type='text/css'))
    p.route('**/assets/pay-checkout.js', lambda r: r.fulfill(body=asset('pay-checkout.js'), content_type='text/javascript'))
    failures = {'status': False, 'qr': True}
    p.route('**' + endpoint, lambda r: r.fulfill(status=503, json={}) if failures['status'] else r.fulfill(json=pinfo))
    qr_file = os.environ.get('VELORA_QR_FIXTURE')
    svg = Path(qr_file).read_text() if qr_file else '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 42 42"><rect width="42" height="42" fill="#fff"/><path d="M5 5h12v12H5zM25 5h12v12H25zM5 25h12v12H5z"/></svg>'
    p.route('**' + endpoint + '/qr.svg', lambda r: r.fulfill(status=503) if failures['qr']
            else r.fulfill(body=svg, content_type='image/svg+xml'))
    p.goto(hosted)
    p.locator('#methods').wait_for()
    assert p.locator('#card-link').get_attribute('href') == pinfo['bank_url']
    assert p.locator('#qr').get_attribute('src') is None
    layout(p)
    p.screenshot(path=str(out / 'velora-pay-checkout-mobile.png'), full_page=True)
    p.set_viewport_size({'width': 1366, 'height': 844})
    assert p.locator('.summary').bounding_box()['x'] < p.locator('#methods').bounding_box()['x']
    p.screenshot(path=str(out / 'velora-pay-checkout-desktop.png'), full_page=True)
    p.set_viewport_size({'width': 390, 'height': 844})
    p.locator('#qr-details summary').click()
    p.locator('#qr-retry').wait_for()
    assert p.locator('#qr').is_hidden()
    failures['qr'] = False
    p.locator('#qr-retry').click()
    p.locator('#qr').wait_for()
    assert p.locator('#qr-retry').is_hidden()
    assert p.locator('#qr').get_attribute('src') == endpoint + '/qr.svg'
    if qr_file:
        p.wait_for_function("document.getElementById('qr').naturalWidth > 0")
        p.locator('#qr').screenshot(path=str(out / 'velora-fast-pay-qr-crop.png'))
        p.screenshot(path=str(out / 'velora-pay-qr-mobile.png'), full_page=True)
    p.screenshot(path=str(out / 'velora-pay-fast-pay-mobile.png'), full_page=True)
    failures['status'] = True
    p.locator('#refresh').click()
    p.locator('#checkout-help').get_by_text('Показан последний подтверждённый статус. Не удалось его обновить.').wait_for()
    assert p.locator('#state').get_attribute('data-status') == 'pending'
    assert p.locator('#methods').is_hidden()
    p.screenshot(path=str(out / 'velora-pay-status-retry-mobile.png'), full_page=True)
    failures['status'] = False
    p.locator('#refresh').click()
    p.locator('#methods').wait_for()
    pinfo['status'] = 'expired'
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').dataset.status==='expired'")
    assert p.locator('#expires').is_hidden() and p.locator('#methods').is_hidden()
    pinfo['status'] = 'pending'
    p.reload()
    p.locator('#methods').wait_for()
    pinfo['status'] = 'authorized'
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').dataset.status==='authorized'")
    assert p.locator('#methods').is_hidden()
    pinfo['status'] = 'captured'
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').dataset.status==='captured'")
    assert p.locator('#refresh').is_hidden()
    p.screenshot(path=str(out / 'velora-pay-captured-mobile.png'), full_page=True)
    pinfo.update(status='pending', authorization_hold_seconds=91, verification_only=True, hold_expires_at=None)
    p.reload()
    p.locator('#methods').wait_for()
    assert p.locator('#checkout-kind').text_content() == 'Проверка карты'
    assert '1 мин 31 с' in p.locator('#checkout-hold-title').inner_text()
    assert 'не может списать' in p.locator('#checkout-hold-note').inner_text()
    assert 'автоматически' in p.locator('#checkout-hold-note').inner_text()
    assert p.locator('#fast-pay').is_visible()
    layout(p)
    p.screenshot(path=str(out / 'velora-pay-verification-review-mobile.png'), full_page=True)
    pinfo.update(status='authorized', hold_expires_at=int(time.time()) + 91)
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').dataset.status==='authorized'")
    cutoff = p.evaluate("(s)=>new Date(s*1000).toLocaleString('ru-RU',{dateStyle:'medium',timeStyle:'short'})",
                        pinfo['hold_expires_at'])
    assert p.locator('#checkout-hold-title').inner_text() == 'Резерв до ' + cutoff
    assert 'Оплачено' not in p.locator('#state').inner_text()
    assert p.locator('#methods').is_hidden()
    p.screenshot(path=str(out / 'velora-pay-verification-held-mobile.png'), full_page=True)
    pinfo.update(hold_expires_at=int(time.time())-5)
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('checkout-help').textContent.includes('чтобы проверить')")
    assert 'в резерве' in p.locator('#state').inner_text()
    pinfo.update(status='expired')
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').textContent==='Резерв снят'")
    assert 'Оплаты не было' in p.locator('#checkout-help').inner_text()
    assert p.locator('#checkout-hold').is_hidden()
    pinfo.update(status='cancelled', hold_expires_at=None)
    p.reload()
    p.wait_for_function("document.getElementById('state').textContent==='Проверка отменена'")
    assert 'не завершена' in p.locator('#checkout-help').inner_text()
    pinfo.update(status='pending',verification_only=False)
    p.reload()
    p.locator('#methods').wait_for()
    assert 'Продавец может списать' in p.locator('#checkout-hold-note').inner_text()
    pinfo.update(status='authorized',authorization_hold_seconds=None,hold_expires_at=int(time.time())+600)
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').dataset.status==='authorized'")
    assert p.locator('#checkout-hold').is_hidden() # legacy also projects a generic deadline
    assert p.locator('#state').inner_text() == 'Резерв подтверждён · продавец ещё не списал средства'
    pinfo.update(status='pending', card_authorization=True, verification_only=False,
                 authorization_hold_seconds=120, hold_expires_at=None, captured_amount_minor=None)
    p.reload()
    p.locator('#methods').wait_for()
    assert p.locator('#checkout-kind').text_content() == 'Авторизация карты'
    assert p.locator('#amount').inner_text().startswith('До 25,00')
    assert 'Списания пока не было' in p.locator('#checkout-hold-note').inner_text()
    p.screenshot(path=str(out / 'velora-pay-authorization-review-mobile.png'), full_page=True)
    pinfo.update(status='authorized',hold_expires_at=int(time.time())+120)
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').dataset.status==='authorized'")
    assert p.locator('#amount').inner_text().startswith('До 25,00')
    pinfo.update(status='captured', captured_amount_minor='1250')
    p.locator('#refresh').click()
    p.wait_for_function("document.getElementById('state').textContent==='Списано'")
    assert p.locator('#amount').inner_text().startswith('12,50')
    assert 'освобождена' in p.locator('#checkout-help').inner_text()
    p.screenshot(path=str(out / 'velora-pay-authorization-captured-mobile.png'), full_page=True)
    pinfo.update(captured_amount_minor=None)
    p.reload()
    p.wait_for_function("document.getElementById('state').textContent==='Сумма списания недоступна'")
    assert p.locator('#amount').is_hidden()
    for surface, address, document in [('home', '/pay', 'pay-home.html'), ('sandbox', '/pay/test', 'pay-test.html')]:
        url = 'https://pay.velora.test' + address
        p.route(url, lambda route, _request, doc=document: route.fulfill(body=asset(doc), content_type='text/html'))
        p.route('**/assets/pay-test.js', lambda route: route.fulfill(body=asset('pay-test.js'), content_type='text/javascript'))
        p.emulate_media(reduced_motion='reduce')
        p.goto(url)
        assert p.locator('h1:visible').count() == 1
        assert p.locator('.pay-shell').evaluate('el => getComputedStyle(el).animationName') == 'none'
        layout(p)
        p.screenshot(path=str(out / f'velora-pay-{surface}-mobile.png'), full_page=True)
        p.set_viewport_size({'width': 1366, 'height': 844})
        p.screenshot(path=str(out / f'velora-pay-{surface}-desktop.png'), full_page=True)
        p.set_viewport_size({'width': 390, 'height': 844})
    p.close()

    p = browser.new_page(viewport={'width': 390, 'height': 844})
    p.on('pageerror', lambda e: errors.append(str(e)))
    panel = CheckoutPanel()
    panel.feed(asset('bank.html'))
    dummy = ''.join(f'<form id="{id}"><button></button></form>' for id in ('merchant-form', 'terminal-form', 'invoice-form'))
    p.set_content('<meta name="viewport" content="width=device-width, initial-scale=1"><body class="bank">'
                  + panel.content + dummy + '</body>')
    p.add_style_tag(content=asset('style.css'))
    p.add_script_tag(content=f"""
    const $=id=>document.getElementById(id), errors={{}}, MINI_BANK=true; let fastPayLaunch=true, epoch=1,token='fixture';
    const element=(tag,text)=>Object.assign(document.createElement(tag),{{textContent:text??''}});
    const uuid=()=>/^[a-f0-9-]{{36}}$/, money=n=>n==='1250'?'12,50':'25,00', dateLabel=()=> 'Сегодня в 16:00';
    const msg=(id,text='')=>$(id).textContent=text, err=error=>errors[error.message]||error.message;
    const calls=[];let pay={{{','.join(f'{k}:{v!r}' for k,v in pinfo.items() if isinstance(v,str))}}};
    pay.status='pending'; let userConfirmed=true; const confirmationPrompts=[];
    window.confirm=prompt=>{{confirmationPrompts.push(prompt);return userConfirmed;}};
    const row=(root,text,status)=>root.append(element('p',text+' '+status));
    const action=(text,handler)=>Object.assign(element('button',text),{{onclick:handler}});
    window.Telegram={{WebApp:{{isVersionAtLeast:()=>true,showScanQrPopup:(_,cb)=>window.scan=cb}}}};
    async function api(path) {{
      calls.push(['GET',path]);
      if(path==='/cards')return {{items:[
        {{id:'{card}',status:'active',currency:'SIM:VLR',network:'velora',bank:'velora',bank_name:'Velora Bank',last_four:'3457',expires_at:'2099-12-29'}},
        {{id:'a1111111-1111-4111-8111-111111111111',status:'active',currency:'SIM:VLR',network:'velora',bank:'fjord',bank_name:'Фьорд Банк',last_four:'1206',expires_at:'2099-12-29'}},
        {{id:'wrong-network',status:'active',currency:'SIM:VLR',network:'novara',bank:'other',bank_name:'Сторонняя сеть',last_four:'1202',expires_at:'2099-12-29'}},
        {{id:'wrong-currency',status:'active',currency:'SIM:NVA',network:'velora',bank:'other',bank_name:'Другая валюта',last_four:'1203',expires_at:'2099-12-29'}},
        {{id:'expired',status:'active',currency:'SIM:VLR',network:'velora',bank:'other',bank_name:'Просроченная',last_four:'1204',expires_at:'2000-01-01'}},
        {{id:'frozen',status:'frozen',currency:'SIM:VLR',network:'velora',bank:'other',bank_name:'Замороженная',last_four:'1205',expires_at:'2099-12-29'}}
      ]}};
      if(path==='/network/payments')return {{items:[]}};
      if(path==='/network/payments/{pid}')return {{...pay}};
      throw Error('unexpected route '+path);
    }}
    let refusal=null;
    async function mutate(path,body,button,message,withKey,formatter) {{
      calls.push(['POST',path,body]);
      if(refusal){{msg(message,formatter(new Error(refusal)));return false;}}pay.status='authorized';pay.hold_expires_at=Math.floor(Date.now()/1000)+(pay.authorization_hold_seconds||600);return true;
    }}
    async function refresh(){{}}
    """)
    p.add_script_tag(content=asset('network.js'))
    p.evaluate(f"lookupCheckout('{pid}',{{byNumber:true}})")
    p.locator('#payment-review').wait_for()
    assert p.locator('#payment-number').is_visible() and p.locator('#authorize-button').is_disabled()
    layout(p)
    p.screenshot(path=str(out / 'velora-pay-enter-card-mobile.png'), full_page=True)
    p.locator('#payment-number').fill(pan)
    assert p.locator('#authorize-button').is_disabled()
    assert p.locator('#payment-cvv').get_attribute('type') == 'password'
    p.locator('#payment-cvv').fill('073')
    p.locator('#payment-card-mode').click()
    assert p.locator('#payment-cvv').input_value() == '' and p.locator('#payment-cvv').is_hidden()
    p.locator('#payment-card-mode').click()
    p.locator('#payment-number').fill('40000000000000000')
    p.locator('#payment-cvv').fill('073')
    assert p.locator('#authorize-button').is_disabled()
    p.locator('#payment-number').fill(pan)
    p.evaluate('userConfirmed=false')
    p.locator('#authorize-button').click()
    assert not p.evaluate("calls.some(x=>x[0]==='POST')")
    p.evaluate('userConfirmed=true')
    p.locator('#authorize-button').click()
    p.locator('#payment-feedback').wait_for()
    assert p.locator('#payment-number').input_value() == ''
    assert p.locator('#payment-cvv').input_value() == ''
    assert p.evaluate("calls.find(x=>x[0]==='POST').slice(1)") == [
        '/network/payments/' + pid + '/authorize-card', {'card_number': pan, 'amount_minor': '2500', 'cvv': '073'}
    ]
    p.evaluate("pay.status='pending';calls.length=0;showFastPayScanner()")
    p.locator('#fast-pay-scan').click()
    assert p.evaluate("scan('https://unrelated.example/')") is True
    assert p.evaluate("calls.length") == 0
    assert 'Это не QR Velora' in p.locator('#fast-pay-scan-status').inner_text()
    p.locator('#fast-pay-scan').click()
    assert p.evaluate("scan('velora-fast-pay:v1:'+pay.id)") is True
    p.locator('#payment-review').wait_for()
    assert p.evaluate("calls.filter(x=>x[0]==='POST').length") == 0
    assert p.locator('#payment-card').input_value() == card
    p.screenshot(path=str(out / 'velora-fast-pay-review-mobile.png'), full_page=True)
    p.locator('#authorize-button').click()
    p.locator('#payment-feedback').wait_for()
    assert p.evaluate("calls.find(x=>x[0]==='POST').slice(1)") == [
        '/network/payments/' + pid + '/authorize-fast-pay', {'card_id': card, 'amount_minor': '2500'}
    ]
    p.evaluate("fastPayLaunch=false;pay.status='pending';calls.length=0;lookupCheckout(pay.id)")
    p.locator('#payment-review').wait_for()
    assert p.locator('#payment-cvv').is_hidden()
    p.locator('#authorize-button').click()
    p.locator('#payment-feedback').wait_for()
    assert p.evaluate("calls.find(x=>x[0]==='POST').slice(1)") == [
        '/network/payments/' + pid + '/authorize', {'card_id': card, 'amount_minor': '2500'}
    ]
    assert p.locator('#checkout-review-hold').is_hidden()
    assert p.locator('#payment-feedback-note').inner_text() == 'Продавец ещё должен списать резерв.'

    for index, suffix in enumerate(['authorize-card', 'authorize-fast-pay', 'authorize']):
        p.evaluate("""([typed,fast])=>{
          fastPayLaunch=fast;
          Object.assign(pay,{status:'pending',verification_only:true,authorization_hold_seconds:180,hold_expires_at:null});
          calls.length=0;confirmationPrompts.length=0;
          return lookupCheckout(pay.id,{byNumber:typed});
        }""", [index == 0, index == 1])
        p.locator('#payment-review').wait_for()
        assert '3 мин' in p.locator('#checkout-review-hold-note').inner_text()
        assert 'Продавец не может списать средства' in p.locator('#checkout-review-hold-note').inner_text()
        assert p.locator('#checkout-screen-title').inner_text() == 'Проверка карты'
        assert p.locator('#authorize-button').inner_text() == 'Подтвердить проверку карты'
        assert p.locator('#checkout-review-note').inner_text() == 'Комиссия 0 VLR.'
        if index == 0:
            layout(p)
            p.screenshot(path=str(out / 'velora-bank-verification-review-mobile.png'), full_page=True)
            p.locator('#payment-number').fill(pan)
            p.locator('#payment-cvv').fill('073')
        p.evaluate('userConfirmed=false')
        p.locator('#authorize-button').click()
        confirm = p.evaluate('confirmationPrompts.at(-1)')
        assert '25,00 VLR' in confirm and '3 мин' in confirm and 'Продавец не может списать' in confirm
        assert not p.evaluate("calls.some(x=>x[0]==='POST')")
        p.evaluate('userConfirmed=true')
        p.locator('#authorize-button').click()
        p.locator('#payment-feedback').wait_for()
        assert p.evaluate("calls.filter(x=>x[0]==='POST').map(x=>x[1])") == ['/network/payments/' + pid + '/' + suffix]
        assert p.locator('#payment-feedback-title').inner_text() == 'Карта подтверждена · средства в резерве'
        assert 'Резерв до Сегодня в 16:00' in p.locator('#payment-feedback-note').inner_text()
    p.screenshot(path=str(out / 'velora-bank-verification-held-mobile.png'), full_page=True)
    p.evaluate("pay.status='cancelled';showPaymentFeedback(pay)")
    assert p.locator('#payment-feedback-title').inner_text() == 'Резерв снят'
    assert 'Оплаты не было' in p.locator('#payment-feedback-note').inner_text()
    p.evaluate("pay.hold_expires_at=null;showPaymentFeedback(pay)")
    assert p.locator('#payment-feedback-title').inner_text() == 'Проверка отменена'
    assert 'Проверка карты не завершена' in p.locator('#payment-feedback-note').inner_text()
    p.evaluate("""() => {
      Object.assign(pay,{status:'pending',verification_only:false,authorization_hold_seconds:285,hold_expires_at:null});
      return lookupCheckout(pay.id);
    }""")
    p.locator('#payment-review').wait_for()
    assert p.locator('#authorize-button').inner_text() == 'Подтвердить резервирование'
    assert '4 мин 45 с' in p.locator('#checkout-review-hold-note').inner_text()
    p.evaluate("userConfirmed=false;confirmationPrompts.length=0;calls.length=0")
    p.locator('#authorize-button').click()
    assert 'Продавец может списать средства' in p.evaluate('confirmationPrompts.at(-1)')
    assert not p.evaluate("calls.some(x=>x[0]==='POST')")
    p.evaluate("""() => {
      const fixture=element('div');
      fixture.id='capture-controls';document.body.append(fixture);
      globalThis.paintCapture=(extra)=>renderPayments('capture-controls',[{...pay,status:'authorized',...extra}],true);
    }""")
    capture = p.locator('#capture-controls').get_by_role('button', name='Списать', exact=True)
    p.evaluate("paintCapture({verification_only:true,hold_expires_at:Math.floor(Date.now()/1000)+100})")
    assert capture.count() == 0
    p.evaluate("paintCapture({hold_expires_at:Math.floor(Date.now()/1000)-10})")
    assert capture.count() == 0
    p.evaluate("paintCapture({hold_expires_at:Math.floor(Date.now()/1000)+100})")
    assert capture.count() == 1
    p.evaluate("paintCapture({authorization_hold_seconds:null,hold_expires_at:Math.floor(Date.now()/1000)-1})")
    assert capture.count() == 1
    p.evaluate("""() => {
      Object.assign(pay,{status:'pending',card_authorization:true,authorization_hold_seconds:180,hold_expires_at:null});
      return lookupCheckout(pay.id);
    }""")
    p.locator('#payment-review').wait_for()
    assert p.locator('#checkout-screen-title').inner_text() == 'Авторизация карты'
    assert p.locator('#checkout-amount').inner_text() == 'До 25,00 VLR'
    assert 'Сейчас списания не будет' in p.locator('#checkout-review-hold-note').inner_text()
    p.locator('#authorize-button').click()
    assert 'До 25,00 VLR' in p.evaluate('confirmationPrompts.at(-1)')
    assert 'Списания сейчас не будет' in p.evaluate('confirmationPrompts.at(-1)')
    p.evaluate("userConfirmed=true")
    p.locator('#authorize-button').click()
    p.locator('#payment-feedback').wait_for()
    assert p.locator('#payment-feedback-amount').inner_text() == 'До 25,00 VLR'
    p.evaluate("Object.assign(pay,{status:'captured',captured_amount_minor:'1250'});showPaymentFeedback(pay)")
    assert p.locator('#payment-feedback-amount').inner_text() == '12,50 VLR'
    assert 'освобождена' in p.locator('#payment-feedback-note').inner_text()
    p.screenshot(path=str(out / 'velora-bank-authorization-captured-mobile.png'), full_page=True)
    p.evaluate("pay.captured_amount_minor=null;showPaymentFeedback(pay)")
    assert p.locator('#payment-feedback-amount').inner_text() == ''
    p.evaluate("paintCapture({hold_expires_at:Math.floor(Date.now()/1000)+120})")
    assert capture.count() == 0
    assert 'Velora Merchant' in p.locator('#capture-controls').inner_text()
    p.evaluate("""() => {
      Object.assign(pay,{status:'pending',card_authorization:true,hold_expires_at:null});
      return lookupCheckout(pay.id);
    }""")
    p.locator('#payment-review').wait_for()
    assert p.locator('#payment-card option').all_text_contents() == [
        'Velora Bank · •••• 3457', 'Фьорд Банк · •••• 1206'
    ]
    other_card = 'a1111111-1111-4111-8111-111111111111'
    p.locator('#payment-card').select_option(other_card)
    p.evaluate("refusal='card_authorization_disabled';calls.length=0;userConfirmed=true")
    p.locator('#authorize-button').click()
    assert 'Банк, выпустивший карту, не разрешает авторизацию' in p.locator('#checkout-message').inner_text()
    assert p.locator('#payment-review').is_visible()
    p.evaluate("refusal=null;calls.length=0")
    p.locator('#authorize-button').click()
    p.locator('#payment-feedback').wait_for()
    assert p.evaluate("calls.find(x=>x[0]==='POST').slice(1)") == [
        '/network/payments/' + pid + '/authorize', {'card_id': other_card, 'amount_minor': '2500'}
    ]
    assert not errors, errors
    browser.close()
print('PASS: mobile hosted checkout, QR UI, untrusted QR rejection, explicit confirm, typed, saved and Fast Pay, timed reserve and verification disclosures')
