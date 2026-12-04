'use strict';

const byId = id => document.getElementById(id);
const money = v => {
  const n = BigInt(v);
  return new Intl.NumberFormat('ru-RU').format(n / 100n) + ',' + String(n % 100n).padStart(2, '0') + ' VLR';
};
const amount = text => {
  const result = /^(\d{1,11})(?:[,.](\d{1,2}))?$/.exec(text.trim());
  if (!result) return null;
  const n = BigInt(result[1]) * 100n + BigInt((result[2] || '').padEnd(2, '0'));
  return n > 0n && n <= 1_000_000_000_000n ? String(n) : null;
};
const statuses = {
  pending: 'Ожидает оплаты', authorized: 'В резерве', captured: 'Оплачено',
  refunded: 'Возврат', cancelled: 'Отменён', expired: 'Срок истёк',
};
const holdPresets = [[60,'1 минута'],[300,'5 минут'],[900,'15 минут'],[1800,'30 минут'],[3600,'1 час']];
const invoiceModes = [
  ['standard','Обычный счёт'],
  ['authorize','Авторизация карты'],
];
const minorString = value => typeof value === 'string' && /^\d{1,13}$/.test(value);
const amountInputText = minor => {
  const value = BigInt(minor);
  return String(value / 100n) + ',' + String(value % 100n).padStart(2, '0');
};
const shownPaymentAmount = p => minorString(p.captured_amount_minor) && ['captured','refunded'].includes(p.status)
  ? p.captured_amount_minor : p.amount_minor;
const invoiceModeLabel = p => p.card_authorization === true ? invoiceModes[1][1]
  : p.verification_only === true ? 'Проверка карты без списания'
  : Number.isSafeInteger(p.authorization_hold_seconds) && p.authorization_hold_seconds > 0 ? 'Резерв со сроком' : '';
const holdDeadline = p => Number.isSafeInteger(p.hold_expires_at) &&
  p.hold_expires_at > 0 && p.hold_expires_at <= 8_640_000_000_000
  ? p.hold_expires_at * 1000 : null;
const shopDisabledError = 'В этом интернет-магазине авторизация карты отключена. Выставьте обычный счёт.';
const errors = {
  unauthorized: 'Проверьте почту и пароль или войдите заново.',
  mfa_required: 'Для входа нужен код подтверждения.',
  mfa_invalid: 'Неверный код подтверждения.',
  mfa_unavailable: 'Подтверждение входа временно недоступно.',
  forbidden: 'Эта операция недоступна для вашего аккаунта.',
  account_suspended: 'Действие недоступно: аккаунт ограничен.',
  insufficient_funds: 'Недостаточно виртуальных средств.',
  already_exists: 'Компания уже подключена.',
  tariff_changed: 'Тариф изменился. Откройте форму ещё раз.',
  subscription_state_changed: 'Подписка уже изменилась или действует другая подписка. Откройте список заново.',
  renewals_disabled: 'Автопродление приостановлено сервисом. Ручная оплата и отзыв согласия доступны.',
  renewal_state_changed: 'Срок или состояние подписки уже изменилось. Откройте тарифы заново.',
  invalid_renewal_terms: 'Проверьте сумму, срок и число разрешённых взносов.',
  invalid_subscription_data: 'Проверьте версию тарифа и отметку о согласии.',
  idempotency_conflict: 'Эта операция уже отправлена с другими данными. Обновите список.',
  credential_changed: 'Ключ изменился в другом окне. Откройте управление ключом ещё раз.',
  state_changed: 'Состояние счёта изменилось. Обновите список.',
  card_authorization_disabled: shopDisabledError,
  merchant_card_authorization_disabled: shopDisabledError,
  invalid_action: 'Проверьте заполненные данные.',
  limit: 'Достигнут лимит касс для этой точки.',
  rate_limited: 'Слишком много запросов. Попробуйте позже.',
  busy: 'Сервис занят. Повторите через несколько секунд.',
  not_found: 'Запись недоступна.',
  network_error: 'Сервис недоступен. Проверьте подключение и повторите.',
};
const dateFormat = new Intl.DateTimeFormat('ru-RU', {dateStyle:'medium',timeStyle:'short'});
const date = value => {
  const parsed = new Date(value);
  return Number.isFinite(parsed.getTime()) ? dateFormat.format(parsed) : '—';
};
const deadlineFormat = new Intl.DateTimeFormat('ru-RU', {dateStyle:'medium',timeStyle:'medium'});
const deadlineText = timestamp => deadlineFormat.format(timestamp);
const el = (tag, text, cls) => {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (cls) node.className = cls;
  return node;
};
const btn = (label, fn, cls = 'secondary') => {
  const b = el('button', label, cls);
  b.type = 'button';
  b.addEventListener('click', fn);
  return b;
};
const note = (id, value = '', error = false) => {
  const node = byId(id);
  node.textContent = value;
  node.dataset.error = String(error);
};
const explain = e => (errors[e.code] || 'Не удалось выполнить операцию.') + (e.requestId ? ' Код запроса: ' + e.requestId : '');

const services = {bank:null,pay:null,terminal:null};
const state = {merchants:[],companies:[],quote:null,recent:[],payments:[],cursor:null,view:'overview',generation:0,feed:0,dialog:0};
let dialogBusy = false;
let currentFilters = {};
let holdActionTimer = null;
const $dialog = byId('dialog');
let selectedHistoryPayment = null;
const merchantHistorySheet = window.VeloraHistorySheet?.create($dialog,{
  canDismiss:()=>!dialogBusy,
  restoreFocus:()=>[...document.querySelectorAll('.record[data-payment-id]')].find(
    row=>row.dataset.paymentId===selectedHistoryPayment&&!row.closest('[hidden]'))||
    document.querySelector('.view:not([hidden]) [data-open="invoice"]'),
  onClose:()=>{ selectedHistoryPayment = null; }
});
$dialog.addEventListener('cancel', e => { if (dialogBusy) e.preventDefault(); });
$dialog.addEventListener('close', () => { clearTimeout(holdActionTimer); state.dialog++; byId('dialog-content').replaceChildren(); });
function dismissMerchantDialog({immediate=false,navigating=false} = {}) {
  if (merchantHistorySheet?.isOpen()) merchantHistorySheet.close({skipHistory:navigating,immediate,force:immediate});
  else $dialog.close();
}
byId('dialog-close').onclick = () => { if (!dialogBusy) dismissMerchantDialog(); };

async function api(path, {method='GET',data,token,key} = {}) {
  const headers = {};
  if (data !== undefined) headers['Content-Type'] = 'application/json';
  if (token) headers.Authorization = 'Bearer ' + token;
  if (key) headers['Idempotency-Key'] = key;
  let response;
  try {
    response = await fetch('/api/v1' + path, {method,headers,body:data === undefined ? undefined : JSON.stringify(data),credentials:'same-origin',cache:'no-store',redirect:'error',signal:AbortSignal.timeout(20000)});
  } catch {
    const error = new Error('network_error');
    error.code = 'network_error';
    throw error;
  }
  const value = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = new Error(value.error || 'network_error');
    error.code = error.message;
    error.status = response.status;
    error.requestId = response.headers.get('x-request-id');
    throw error;
  }
  return value;
}

function serviceUrl(service, path, hostedPath = path) {
  const base = services[service] || services.bank;
  if (base) {
    try {
      const url = new URL(base);
      if (url.protocol === 'https:' && !url.username && !url.password) return new URL(services[service] ? hostedPath : path,url.origin).href;
    } catch {}
  }
  return new URL(path,location.origin).href;
}
async function configureServices() {
  try {
    const config = await api('/service-links');
    for (const name of Object.keys(services)) services[name] = config[name];
  } catch { return; }
  document.querySelectorAll('[data-service]').forEach(a => {
    const name = a.dataset.service;
    a.href = name === 'bank' ? serviceUrl('bank', '/bank') : serviceUrl('terminal', '/terminal', '/');
  });
}
const checkoutLink = payment => {
  const path = '/' + encodeURIComponent(payment.id);
  return serviceUrl('pay', '/pay' + path, path);
};
const merchantCompanies = () => state.companies.filter(company => !state.merchants.some(shop => shop.company_id === company.id));
const terminals = () => state.merchants.flatMap(shop => shop.terminals.map(t => [t.id, shop.name + ' · ' + t.name]));
const shopByTerminal = id => state.merchants.find(shop => shop.terminals.some(t => t.id === id));
const shopAuthorizationEnabled = shop => !!shop && shop.card_authorization_enabled !== false;

function setOptions(node, options, placeholder) {
  const prev = node.value;
  node.replaceChildren();
  if (placeholder) node.append(new Option(placeholder, ''));
  for (const [value,name] of options) node.append(new Option(name,value));
  if (options.some(([value]) => value === prev)) node.value = prev;
}
function statusLabel(status) {
  const node = el('span',statuses[status] || 'Неизвестно','status');
  node.dataset.state = status;
  return node;
}
function renderPayments(id, items) {
  const container = byId(id);
  container.replaceChildren();
  if (!items.length) container.append(el('p',id === 'all-payments' && Object.keys(currentFilters).length
    ? 'По выбранным фильтрам платежей нет.' : 'Платежей пока нет.','empty'));
  for (const payment of items) {
    const node = btn('', () => openPayment(payment.id,node), 'record');
    node.dataset.paymentId = payment.id;
    node.setAttribute('aria-haspopup','dialog');
    const text = el('span',undefined,'record-text');
    text.append(el('strong',payment.description),el('small',payment.terminal + ' · ' + date(payment.created_at)));
    const mode = invoiceModeLabel(payment);
    const deadline = holdDeadline(payment);
    if (mode) {
      const ceiling = payment.card_authorization === true ? ' · Лимит: ' + money(payment.amount_minor) : '';
      const until = payment.status === 'authorized' && deadline !== null ? ' · до ' + deadlineText(deadline) : '';
      text.append(el('small',mode + ceiling + until,'record-hold'));
    }
    node.append(text,statusLabel(payment.status),el('span',money(shownPaymentAmount(payment)),'record-amount'));
    container.append(node);
  }
}
function renderMerchants() {
  const list = byId('merchants');
  list.replaceChildren();
  if (!state.merchants.length) {
    const help = el('p',state.companies.length ? 'Подключите компанию, чтобы открыть первую кассу.' : 'Сначала создайте компанию в интернет-банке.','empty');
    if (!state.companies.length) {
      const link = el('a',' Перейти к компаниям');
      link.href = serviceUrl('bank','/bank#business');
      help.append(link);
    }
    list.append(help);
  }
  for (const shop of state.merchants) {
    const block = el('article',undefined,'store');
    const head = el('div',undefined,'store-heading');
    const info = el('div');
    const enabled = shopAuthorizationEnabled(shop);
    const summary = enabled
      ? 'Разрешена' + (minorString(shop.authorization_amount_minor) ? ' · ' + money(shop.authorization_amount_minor) + ' по умолчанию' : '')
      : 'Отключена';
    info.append(el('h3',shop.name),el('p','Авторизация карты: ' + summary,'store-authorization-summary muted'));
    const settings = btn('Авторизация карты',() => shopAuthorization(shop.id),'secondary');
    settings.dataset.shopAuth = shop.id;
    settings.setAttribute('aria-label','Авторизация карты: ' + shop.name);
    const shopActions = el('div',undefined,'terminal-settings-actions');
    shopActions.append(settings,btn('Подписки на тарифы',() => tariffSubscriptions(shop.id)));
    head.append(info,shopActions);
    block.append(head);
    if (!shop.terminals.length) block.append(el('p','Нет касс. Добавьте кассу, чтобы выставлять счета.','muted'));
    for (const terminal of shop.terminals) {
      const row = el('div',undefined,'terminal');
      const name = el('p',terminal.name);
      name.append(el('small',terminal.id));
      if (minorString(terminal.authorization_amount_minor)) name.append(el('small','Сумма авторизации: ' + money(terminal.authorization_amount_minor)));
      const controls = el('div',undefined,'terminal-settings-actions');
      controls.append(btn('Сумма для кассы',() => terminalAuthorization(terminal),'terminal-setting-button secondary'),
        btn('Доступ кассы', () => credential(terminal),'terminal-setting-button secondary'));
      row.append(name,controls);
      block.append(row);
    }
    list.append(block);
  }
  byId('new-merchant').disabled = !merchantCompanies().length;
  byId('new-terminal').disabled = !state.merchants.length;
  document.querySelectorAll('[data-open="invoice"]').forEach(b => {
    b.disabled = !terminals().length;
    b.title = b.disabled ? 'Сначала добавьте кассу' : '';
  });
  setOptions(byId('filter-terminal'),terminals(),'Все кассы');
  byId('stat-merchants').textContent = String(state.merchants.length);
  byId('stat-terminals').textContent = 'Касс: ' + terminals().length;
}
async function refreshDashboard() {
  const generation = state.generation;
  const [quote,merchants,companies,recent] = await Promise.all([
    api('/network/quote'),api('/network/merchants'),api('/companies'),api('/network/merchant-payments?limit=5&summary=true'),
  ]);
  if (generation !== state.generation) return;
  Object.assign(state,{quote,merchants:merchants.items,companies:companies.items,recent:recent.items});
  renderMerchants();
  renderPayments('recent-payments',state.recent);
  byId('stat-volume').textContent = money(recent.summary.captured_minor);
  byId('stat-held').textContent = money(recent.summary.authorized_minor);
}
async function loadPayments(more = false) {
  const sequence = ++state.feed;
  const generation = state.generation;
  const params = new URLSearchParams(currentFilters);
  params.set('limit','14');
  if (more && state.cursor) params.set('before',state.cursor);
  const target = byId('all-payments'), next = byId('more');
  const activeFilters = Object.keys(currentFilters).length > 0;
  const summary = byId('filter-result');
  byId('filter-reset').hidden = !activeFilters;
  summary.hidden = true;
  target.setAttribute('aria-busy','true');
  next.disabled = true;
  try {
    const result = await api('/network/merchant-payments?' + params);
    if (sequence !== state.feed || generation !== state.generation) return;
    state.payments = more ? [...state.payments,...result.items] : result.items;
    state.cursor = result.next_cursor;
    next.hidden = !state.cursor;
    renderPayments('all-payments',state.payments);
    if (activeFilters) {
      summary.textContent = 'Показано по фильтрам: ' + state.payments.length;
      summary.hidden = false;
    }
  } catch (e) {
    if (sequence === state.feed && generation === state.generation) note('global-message',explain(e),true);
  } finally {
    if (sequence === state.feed && generation === state.generation) {
      next.disabled = false;
      target.removeAttribute('aria-busy');
    }
  }
}

function show(name) {
  if (!['overview','payments','terminals'].includes(name)) name = 'overview';
  state.view = name;
  document.querySelectorAll('.view').forEach(section => { section.hidden = section.id !== 'view-' + name; });
  document.querySelectorAll('[data-view]').forEach(b => {
    if (b.dataset.view === name) b.setAttribute('aria-current','page');
    else b.removeAttribute('aria-current');
  });
  if (name === 'payments') void loadPayments();
}
function navigate(name) {
  if (location.hash === '#' + name) show(name);
  else location.hash = name;
}
window.addEventListener('hashchange',() => { if (!byId('workspace').hidden) show(location.hash.slice(1)); });
document.querySelectorAll('[data-view],[data-show]').forEach(b => { b.onclick = () => navigate(b.dataset.view || b.dataset.show); });
byId('filters').onsubmit = e => {
  e.preventDefault();
  note('global-message');
  currentFilters = {};
  for (const [key,id] of [['search','filter-search'],['status','filter-status'],['terminal','filter-terminal']]) {
    const value = byId(id).value.trim();
    if (value) currentFilters[key] = value;
  }
  void loadPayments();
};
byId('filter-reset').onclick = () => {
  byId('filters').reset();
  byId('filter-search').focus();
  byId('filters').requestSubmit();
};
byId('more').onclick = () => { if (state.cursor) void loadPayments(true); };

function dialog(title, content, options) {
  clearTimeout(holdActionTimer);
  note('dialog-message');
  byId('dialog-title').textContent = title;
  byId('dialog-content').replaceChildren(content);
  if (options?.sheet && merchantHistorySheet) merchantHistorySheet.open(options.trigger);
  else if (!$dialog.open) $dialog.showModal();
  return ++state.dialog;
}
const tariffSubscriptionStatuses = {
  offered:'Предложено',accepted:'Принято',declined:'Отклонено',cancelled:'Отменено',withdrawn:'Отозвано',
};
const tariffDate = seconds => Number.isSafeInteger(seconds) && seconds > 0
  ? date(seconds * 1000) : '—';
function tariffChargeHistory(subscription, path, current) {
  const entries = Array.isArray(subscription.charges) ? subscription.charges.filter(charge => minorString(charge?.amount_minor)) : [];
  if (!entries.length) return null;
  const history = el('details',undefined,'tariff-charge-history');
  const total = Number.isSafeInteger(subscription.charge_count) && subscription.charge_count >= entries.length
    ? subscription.charge_count : null;
  history.append(el('summary',total === null ? 'История взносов' : 'История взносов (' + total + ')'));
  const rows = el('ul',undefined,'tariff-charge-rows');
  rows.tabIndex = 0;
  rows.setAttribute('aria-label','Взносы по тарифу');
  const shown = new Set();
  function appendCharge(charge) {
    if (!minorString(charge?.amount_minor) || typeof charge.id !== 'string' || shown.has(charge.id)) return;
    shown.add(charge.id);
    const row = el('li');
    const line = el('div',undefined,'tariff-charge-line');
    line.append(el('strong',money(charge.amount_minor)),el('span',tariffDate(charge.paid_from),'muted'));
    row.append(line);
    if (charge.source === 'scheduled' || charge.source === 'operator') {
      row.append(el('p',charge.source === 'scheduled' ? 'Автопродление' : 'Ручной взнос','muted'));
    }
    if (minorString(charge.refunded_minor) && BigInt(charge.refunded_minor) > 0n) {
      const full = BigInt(charge.refunded_minor) === BigInt(charge.amount_minor);
      row.append(el('p',(full ? 'Возвращён полностью: ' : 'Возвращено: ') + money(charge.refunded_minor)));
      const credits = Array.isArray(charge.refunds) ? charge.refunds.filter(refund => minorString(refund?.amount_minor)) : [];
      if (credits.length) {
        const refunds = el('ul',undefined,'tariff-charge-refunds');
        for (const refund of credits) {
          refunds.append(el('li',money(refund.amount_minor) + ' · ' + tariffDate(refund.created_at),'muted'));
        }
        if (Number.isSafeInteger(charge.refund_count) && charge.refund_count > credits.length) {
          refunds.append(el('li','Показаны последние ' + credits.length + ' из ' + charge.refund_count + ' возвратов.','muted'));
        }
        row.append(refunds);
      }
    }
    rows.append(row);
  }
  entries.forEach(appendCharge);
  history.append(rows);
  let cursor = subscription.charges_next_before;
  if (typeof cursor === 'string' && cursor.length > 0) {
    const status = el('p',undefined,'muted');
    status.setAttribute('role','status');
    const older = btn('Показать более ранние взносы',async () => {
      if (older.disabled || !cursor) return;
      const requested = cursor;
      const hadFocus = document.activeElement === older;
      older.disabled = true; status.textContent = 'Загружаем взносы…';
      try {
        const query = new URLSearchParams({charge_subscription:subscription.id,charge_before:requested});
        const page = await api(path + '?' + query);
        if (state.dialog !== current || !$dialog.open || !history.isConnected) return;
        if (!Array.isArray(page.charges)) throw Error('unreadable_charge_history');
        page.charges.forEach(appendCharge);
        cursor = typeof page.next_before === 'string' && page.next_before !== requested ? page.next_before : null;
        status.textContent = cursor ? 'Загружено взносов: ' + shown.size : 'Все взносы загружены.';
        if (!cursor) {
          older.hidden = true;
          if (hadFocus && (document.activeElement === document.body || document.activeElement === older))
            status.focus({preventScroll:true});
        }
      } catch {
        if (state.dialog === current && $dialog.open && history.isConnected) status.textContent = 'Не удалось загрузить взносы. Повторите попытку.';
      } finally { older.disabled = false; }
    });
    status.tabIndex = -1;
    older.classList.add('tariff-charge-more');
    history.append(older,status);
  }
  return history;
}
async function tariffSubscriptions(merchant) {
  const view = el('div',undefined,'dialog-stack');
  view.append(el('p','Загружаем предложения…','muted'));
  const current = dialog('Подписки на тарифы',view);
  const path = '/network/merchants/' + encodeURIComponent(merchant) + '/subscriptions';
  try {
    const data = await api(path);
    if (state.dialog !== current || !$dialog.open) return;
    view.replaceChildren();
    view.append(el('p','Все списания только в виртуальных VLR с баланса компании. Предложение само ничего не списывает.','muted'));
    if (!data.items?.length) view.append(el('p','Пока нет предложений подписки.','empty'));
    const active = data.items?.some(item => item.status === 'accepted');
    for (const item of data.items || []) {
      if (!minorString(item.amount_minor) || !Number.isSafeInteger(item.card_bps) || !Number.isSafeInteger(item.period_days)) continue;
      const row = el('article',undefined,'store');
      row.append(el('h3',item.title),el('p',tariffSubscriptionStatuses[item.status] || 'Недоступна','muted'));
      const rateText = String(Math.floor(item.card_bps/100)) + ',' + String(item.card_bps%100).padStart(2,'0') + '%';
      row.append(el('p',money(item.amount_minor) + ' за ' + item.period_days + ' дн. · VelCard ' + rateText));
      if (item.status === 'accepted') {
        row.append(el('p',item.paid_until ? 'Оплачено до ' + deadlineText(item.paid_until*1000)
          : 'Ожидает первый взнос. До списания действует прежний тариф.','muted'));
      }
      const controls = el('div',undefined,'terminal-settings-actions');
      if (item.status === 'offered') {
        if (!active && !item.plan_retired) controls.append(btn('Условия и согласие',() => decideTariffSubscription(merchant,item,'accept')));
        controls.append(btn('Отклонить предложение',() => decideTariffSubscription(merchant,item,'decline')));
      } else if (item.status === 'accepted') {
        const renewal = item.renewal;
        const renewalLabels = {active:'Включено',revoked:'Отключено владельцем',cancelled:'Отключено',expired:'Срок согласия истёк',
          completed:'Разрешённые периоды завершены',insufficient_funds:'Остановлено: недостаточно средств',unavailable:'Остановлено: платёж недоступен',failed:'Остановлено: ошибка проведения'};
        row.append(el('p','Автопродление: ' + (renewal ? renewalLabels[renewal.status] || 'Недоступно' : 'Выключено')));
        if (renewal?.status === 'active') {
          row.append(el('p','Осталось периодов: ' + renewal.remaining + ' · следующий взнос ' + deadlineText(renewal.next_due*1000)
            + ' · согласие до ' + deadlineText(renewal.expires_at*1000),'muted'));
          if (!data.renewals_available) row.append(el('p','Автоматические списания приостановлены сервисом.','muted'));
          controls.append(btn('Отключить автопродление',() => renewalSettings(merchant,item,true)));
        } else if (data.renewals_available && item.paid_until && item.due_at === item.paid_until && item.due_at*1000 > Date.now()) {
          controls.append(btn('Настроить автопродление',() => renewalSettings(merchant,item,false)));
        } else if (!renewal && !item.paid_until) {
          row.append(el('p','Автопродление можно включить отдельно после оплаты первого периода.','muted'));
        }
        controls.append(btn('Отменить подписку',() => decideTariffSubscription(merchant,item,'cancel')));
      }
      if (controls.childElementCount) row.append(controls);
      const history = tariffChargeHistory(item,path,current);
      if (history) row.append(history);
      view.append(row);
    }
  } catch(e) {
    if (state.dialog === current && $dialog.open) note('dialog-message',explain(e),true);
  }
}
function renewalSettings(merchant,item,revoke) {
  const form = el('form',undefined,'stack');
  form.append(el('h3',item.title + ' · версия ' + item.version));
  const submit = el('button',revoke ? 'Отключить автопродление' : 'Разрешить автопродление','primary');
  submit.type = 'submit';
  let request = null, confirmed = null;
  if (revoke) {
    form.append(el('p','Будущие автоматические платежи прекратятся. Оплаченный период сохранится. Сама подписка останется доступна для оплаты оператором.'));
    request = {operation:'revoke',subscription_id:item.id,mandate_id:item.renewal.id};
  } else {
    const dayForm = {one:'день',few:'дня',many:'дней',other:'дня'}[new Intl.PluralRules('ru').select(item.period_days)];
    form.append(el('p',money(item.amount_minor) + ' с баланса компании раз в ' + item.period_days + ' ' + dayForm + '. '
      + 'Первый взнос не раньше ' + deadlineText(item.due_at*1000) + '. Сейчас списания не будет.'));
    const counts = Array.from({length:12},(_,i) => i+1).filter(n =>
      (item.due_at + (n-1)*item.period_days*86400 + 86400)*1000 <= Date.now()+367*86400*1000);
    if (!counts.length) { void tariffSubscriptions(merchant); return; }
    const periods = select(counts.map(n => [String(n),String(n)]));
    form.append(field('На сколько периодов включить',periods));
    const terms = el('p');
    form.append(terms,el('p','Если средств не хватит или с даты взноса пройдут сутки, автопродление остановится. Отозвать разрешение можно в любой момент.','muted'));
    confirmed = el('input'); confirmed.type = 'checkbox'; confirmed.required = true;
    const label = field('Разрешаю списания на этих условиях',confirmed); label.className = 'store-authorization-toggle renewal-consent'; form.append(label);
    const refresh = () => {
      const n = Number(periods.value), expires = item.due_at + (n-1)*item.period_days*86400 + 86400;
      terms.textContent = 'Всего не больше ' + money(BigInt(item.amount_minor)*BigInt(n)) + '. Разрешение действует до ' + deadlineText(expires*1000) + '.';
      confirmed.checked = false; submit.disabled = true;
      request = {operation:'enable',subscription_id:item.id,plan_id:item.plan_id,version:item.version,amount_minor:item.amount_minor,
        period_days:item.period_days,first_due:item.due_at,max_count:n,expires_at:expires,confirmed:true};
    };
    periods.addEventListener('change',refresh); confirmed.addEventListener('change',() => { submit.disabled = !confirmed.checked; }); refresh();
  }
  form.append(submit,btn('Назад к тарифам',() => tariffSubscriptions(merchant)));
  const current = dialog(revoke ? 'Отключение автопродления' : 'Согласие на автопродление',form);
  let key = crypto.randomUUID(); let previous = '';
  form.addEventListener('submit',async e => {
    e.preventDefault();
    if (dialogBusy || (!revoke && !confirmed.checked)) return;
    const fingerprint = JSON.stringify(request); if (fingerprint !== previous) { key = crypto.randomUUID(); previous = fingerprint; }
    setDialogBusy(true);
    const editable = [...form.querySelectorAll('button, input, select')]; editable.forEach(el => {el.disabled = true;});
    try {
      await api('/network/merchants/' + encodeURIComponent(merchant) + '/subscription-renewals',{method:'POST',key,data:request});
      if (state.dialog === current && $dialog.open) void tariffSubscriptions(merchant);
    } catch (error) {
      if (state.dialog === current && $dialog.open) note('dialog-message',explain(error),true);
    } finally {editable.forEach(el => {el.disabled = false;});setDialogBusy(false);}
  });
}
function decideTariffSubscription(merchant,item,operation) {
  const form = el('form',undefined,'stack');
  const accepting = operation === 'accept';
  const title = accepting ? 'Согласие на подписку' : operation === 'cancel' ? 'Отмена подписки' : 'Отклонение предложения';
  form.append(el('h3',item.title + ' · версия ' + item.version));
  const button = el('button',accepting ? 'Принять условия' : 'Подтвердить','primary');
  button.type = 'submit';
  let consentInput = null;
  if (accepting) {
    const rateText = String(Math.floor(item.card_bps/100)) + ',' + String(item.card_bps%100).padStart(2,'0') + '%';
    form.append(el('p','Комиссия VelCard после оплаты: ' + rateText));
    form.append(el('p',money(item.amount_minor) + ' с баланса компании каждые ' + item.period_days + ' дн. '
      + 'Первый взнос доступен сразу, ставка включается после оплаты.'));
    form.append(el('p','Автопродление по умолчанию выключено. Взносы проводит оператор; автоматические списания требуют отдельного согласия после первой оплаты. Отменить подписку можно в любой момент.','muted'));
    const check = consentInput = el('input');
    check.type = 'checkbox';
    check.required = true;
    const consent = field('Я согласен на периодические списания по указанным условиям',check);
    consent.className = 'store-authorization-toggle';
    button.disabled = true;
    check.addEventListener('change',() => { button.disabled = !check.checked; });
    form.append(consent);
  } else {
    form.append(el('p',operation === 'cancel'
      ? 'Новые списания остановятся, а ставка подписки отключится сразу. Проведённые взносы не возвращаются автоматически.'
      : 'Предложение будет закрыто без списаний.'));
  }
  form.append(button,btn('Назад к тарифам',() => tariffSubscriptions(merchant)));
  const current = dialog(title,form);
  const key = crypto.randomUUID();
  form.addEventListener('submit',async e => {
    e.preventDefault();
    if (dialogBusy || (accepting && !consentInput?.checked)) return;
    setDialogBusy(true);
    try {
      await api('/network/merchants/' + encodeURIComponent(merchant) + '/subscriptions',{
        method:'POST',key,data:{subscription_id:item.id,operation,version:item.version,confirmed:accepting},
      });
      if (state.dialog === current && $dialog.open) void tariffSubscriptions(merchant);
    } catch (error) {
      if (state.dialog === current && $dialog.open) note('dialog-message',explain(error),true);
    } finally {setDialogBusy(false);}
  });
}

function field(name,input) {
  const wrapper = el('label',name);
  wrapper.append(input);
  return wrapper;
}
function select(options) {
  const input = el('select');
  input.required = true;
  setOptions(input,options);
  return input;
}
function invoiceOptions(terminal,sum,sumField) {
  const block = el('div',undefined,'invoice-options');
  const mode = select(invoiceModes);
  const help = el('p',undefined,'muted');
  help.id = 'invoice-options-help';
  mode.setAttribute('aria-describedby',help.id);
  let autoValue = '';
  let edited = false;
  function refreshDefaults() {
    const shop = shopByTerminal(terminal.value);
    const available = shopAuthorizationEnabled(shop);
    const option = mode.querySelector('option[value="authorize"]');
    option.hidden = option.disabled = !available;
    if (!available) mode.value = 'standard';
    const authorize = available && mode.value === 'authorize';
    const registerAmount = shop?.terminals.find(t => t.id === terminal.value)?.authorization_amount_minor;
    const nominal = minorString(registerAmount) ? registerAmount : shop?.authorization_amount_minor;
    const label = authorize ? 'Лимит авторизации, VLR' : 'Сумма, VLR';
    sumField.firstChild.nodeValue = label;
    if (!edited || sum.value === autoValue) {
      autoValue = authorize && minorString(nominal) ? amountInputText(nominal) : '';
      sum.value = autoValue;
      edited = false;
    }
    help.textContent = authorize
      ? 'Лимит ставится в резерв на виртуальной карте. Например, из 2,00 VLR можно списать 1,50 VLR: остальные 0,50 VLR сразу освободятся.'
      : !available ? 'В этом интернет-магазине доступен только обычный счёт.'
      : 'Ссылка действует 15 минут. Покупатель увидит описание и сумму.';
    sum.setCustomValidity('');
  }
  mode.addEventListener('change',refreshDefaults);
  terminal.addEventListener('change',refreshDefaults);
  sum.addEventListener('input',() => { edited = sum.value !== ''; });
  refreshDefaults();
  block.append(field('Вид счёта',mode),help);
  return {block, fields:() => {
    if (mode.value !== 'authorize') return {};
    if (!shopAuthorizationEnabled(shopByTerminal(terminal.value))) throw {code:'card_authorization_disabled'};
    return {card_authorization:true};
  }};
}
function textInput(maximum, placeholder) {
  const input = el('input');
  input.maxLength = maximum;
  input.placeholder = placeholder;
  input.required = true;
  return input;
}
function setDialogBusy(busy) {
  dialogBusy = busy;
  byId('dialog-close').disabled = busy;
}
async function sync() {
  try { await refreshDashboard(); } catch (e) { note('global-message',explain(e),true); }
  if (state.view === 'payments') await loadPayments();
}
function submitForm(title, options, submitLabel, makeRequest, done) {
  const form = el('form');
  const submit = el('button',submitLabel,'primary');
  submit.type = 'submit';
  form.append(...options,submit);
  const version = dialog(title,form);
  let prior = '', key = '';
  form.onsubmit = async e => {
    e.preventDefault();
    if (dialogBusy) return;
    try {
      note('dialog-message');
      const [path,data] = makeRequest();
      const request = JSON.stringify(data);
      if (request !== prior) { key = crypto.randomUUID(); prior = request; }
      setDialogBusy(true);
      submit.disabled = true;
      const result = await api(path,{method:'POST',data,key});
      if (state.dialog === version) await done(result);
      await sync();
    } catch (error) {
      if (['card_authorization_disabled','merchant_card_authorization_disabled'].includes(error.code)) {
        await sync();
        if (state.dialog === version) form.querySelector('select')?.dispatchEvent(new Event('change'));
      }
      if (state.dialog === version) note('dialog-message',explain(error),true);
    } finally { setDialogBusy(false); submit.disabled = false; }
  };
}
function openForm(kind) {
  if (!state.quote) return;
  const quote = state.quote;
  if (kind === 'merchant') {
    const company = select(merchantCompanies().map(c => [c.id,c.name + ' · ' + money(c.balance_minor)]));
    if (!company.value) return;
    submitForm('Подключить торговую точку',[field('Компания',company),el('p','С компании спишется ' + money(quote.merchant_fee_minor) + '.','muted')],
      'Подключить',() => ['/network/merchants',{company_id:company.value,tariff_version:quote.version}],
      () => { $dialog.close(); note('global-message','Торговая точка подключена.'); });
  } else if (kind === 'terminal') {
    const shop = select(state.merchants.map(x => [x.id,x.name]));
    if (!shop.value) return;
    const name = textInput(64,'Интернет-магазин');
    submitForm('Новая касса',[field('Торговая точка',shop),field('Название кассы',name),el('p','С компании спишется ' + money(quote.terminal_fee_minor) + '.','muted')],
      'Зарегистрировать кассу',() => ['/network/terminals',{merchant_id:shop.value,name:name.value.trim(),tariff_version:quote.version}],
      () => { $dialog.close(); note('global-message','Касса зарегистрирована.'); });
  } else if (kind === 'invoice') {
    const terminal = select(terminals());
    if (!terminal.value) return;
    const description = textInput(120,'Например, заказ 248');
    const sum = textInput(14,'0,00');
    sum.inputMode = 'decimal';
    sum.addEventListener('input',() => sum.setCustomValidity(''));
    const sumField = field('Сумма, VLR',sum);
    const options = invoiceOptions(terminal,sum,sumField);
    submitForm('Новый счёт',[field('Касса',terminal),field('Назначение',description),options.block,sumField],
      'Создать ссылку',() => {
        const n = amount(sum.value);
        if (!n) { sum.setCustomValidity('Введите положительную сумму с двумя знаками после запятой.'); sum.reportValidity(); throw {code:'invalid_action'}; }
        return ['/network/payments',{terminal_id:terminal.value,description:description.value.trim(),amount_minor:n,...options.fields()}];
      },result => renderNewLink(result));
  }
}
document.querySelectorAll('[data-open]').forEach(b => { b.onclick = () => openForm(b.dataset.open); });
async function copy(value) {
  try {
    await navigator.clipboard.writeText(value);
    note('dialog-message','Скопировано.');
  } catch { note('dialog-message','Скопируйте значение из поля вручную.'); }
}
function readOnlyInput(value) {
  const input = el('input',undefined,'key-field');
  input.value = value;
  input.readOnly = true;
  input.addEventListener('focus',() => input.select());
  return input;
}
function renderNewLink(payment) {
  const content = el('div',undefined,'detail');
  const link = checkoutLink(payment);
  content.append(el('p','Передайте ссылку покупателю. Она действует до истечения срока счёта.','muted'),field('Ссылка на оплату',readOnlyInput(link)));
  const controls = el('div',undefined,'dialog-actions');
  controls.append(btn('Копировать ссылку',() => copy(link),'primary'),btn('Открыть счёт',() => openPayment(payment.id)));
  content.append(controls);
  dialog('Счёт создан',content);
}
const transitions = {
  pending: [['cancel','Отменить счёт']],
  authorized: [['capture','Списать резерв'],['cancel','Отменить счёт']],
  captured: [['refund','Вернуть оплату']],
};
function paymentFees(detail,p){
  const label={fast_pay:'Velora Fast Pay',card:'Карта Velora'}[p.payment_method];
  if(label)detail.append(el('p','Способ: '+label,'muted'));
  if(p.verification_only === true) {
    detail.append(el('p','Без списания и без комиссии продавца.','muted'));
    return;
  }
  if(p.card_authorization === true && ['pending','authorized'].includes(p.status)) {
    detail.append(el('p','Комиссия определяется при окончательном списании.','muted'));
    return;
  }
  if(p.status==='pending'){detail.append(el('p','Комиссия продавца определяется после выбора способа оплаты. Сумма покупателя не меняется.','muted'));return;}
  if(typeof p.fee_minor==='string'&&/^\d{1,13}$/.test(p.fee_minor)){
    const fee=['cancelled','expired'].includes(p.status)?'Комиссия не списана':
      (p.status==='refunded'?'Комиссия возвращена: ':p.status==='authorized'?'Комиссия при списании: ':'Комиссия продавца: ')+money(p.fee_minor);
    detail.append(el('p',fee,'muted'));
    if(['authorized','captured','refunded'].includes(p.status)&&typeof p.merchant_net_minor==='string'&&/^\d{1,13}$/.test(p.merchant_net_minor)){
      const text=p.status==='authorized'?'К зачислению':p.status==='refunded'?'Зачислено до возврата':'Зачислено продавцу';
      detail.append(el('p',text+': '+money(p.merchant_net_minor),'muted'));
    }
  }
}
async function openPayment(paymentId,trigger) {
  if (dialogBusy || $dialog.hasAttribute('data-sheet-closing')) return;
  selectedHistoryPayment = paymentId;
  const version = dialog('Детали счёта',el('p','Загрузка…','muted'),{sheet:true,trigger});
  try {
    const p = await api('/network/payments/' + encodeURIComponent(paymentId));
    if (version !== state.dialog || !$dialog.open) return;
    if (!p.is_merchant) throw {code:'not_found'};
    const mode = invoiceModeLabel(p);
    const deadline = mode ? holdDeadline(p) : null;
    if ((p.status === 'pending' || !mode && p.status === 'authorized') && new Date(p.expires_at).getTime() <= Date.now()) p.status = 'expired';
    const detail = el('div',undefined,'detail');
    detail.append(statusLabel(p.status),el('p',money(shownPaymentAmount(p)),'amount'),el('h3',p.description),
      el('p',p.merchant + ' · ' + p.terminal),el('p','Создан: ' + date(p.created_at),'muted'));
    if (!mode || p.status === 'pending') detail.append(el('p',(mode ? 'Ссылка действует до: ' : 'Действует до: ') + date(p.expires_at),'muted'));
    detail.append(el('code',p.id));
    if (mode) {
      const term = holdPresets.find(([seconds]) => seconds === p.authorization_hold_seconds)?.[1];
      const hold = el('section',undefined,'payment-hold');
      hold.append(el('strong',mode));
      if (p.card_authorization === true) {
        hold.append(el('p','Лимит авторизации: ' + money(p.amount_minor),'muted'));
        if (minorString(p.captured_amount_minor) && ['captured','refunded'].includes(p.status)) {
          const remainder = BigInt(p.amount_minor) - BigInt(p.captured_amount_minor);
          if (remainder >= 0n) hold.append(el('p','Освобождено из резерва: ' + money(remainder),'muted'));
        }
      }
      if (deadline !== null) {
        const label = p.verification_only === true ? 'Снятие резерва: ' : 'Списание возможно до: ';
        const timeline = el('p',p.status === 'authorized' ? label : 'Срок резерва: ','muted');
        const time = el('time',deadlineText(deadline));
        time.dateTime = new Date(deadline).toISOString();
        timeline.append(time);hold.append(timeline);
      } else if (term && p.status === 'pending') hold.append(el('p','Срок после подтверждения: ' + term,'muted'));
      detail.append(hold);
    }
    paymentFees(detail,p);
    if (p.status === 'pending') {
      const link = checkoutLink(p);
      detail.append(field('Ссылка на оплату',readOnlyInput(link)),btn('Копировать ссылку',()=>copy(link)));
    }
    const actions = el('div',undefined,'dialog-actions');
    const expiredNotice = el('p',undefined,'muted');
    expiredNotice.hidden = true;
    expiredNotice.setAttribute('role','status');
    detail.append(expiredNotice,actions);
    const detailVersion = dialog('Детали счёта',detail);
    const renderActions = () => {
      if (state.dialog !== detailVersion || !$dialog.open) return;
      const actionWasFocused = actions.contains(document.activeElement);
      actions.replaceChildren();
      if (p.status === 'authorized' && deadline !== null && deadline <= Date.now()) {
        expiredNotice.textContent = 'Срок резерва истёк. Для актуального состояния обновите статус.';
        expiredNotice.hidden = false;
        const refresh = btn('Обновить статус',() => openPayment(p.id));
        actions.append(refresh);
        if (actionWasFocused) refresh.focus();
        return;
      }
      for (const [action,label] of transitions[p.status] || []) {
        if (p.verification_only === true && (action === 'capture' || action === 'refund')) continue;
        const partial = action === 'capture' && p.card_authorization === true;
        const text = partial ? 'Списать' : action === 'cancel' && mode && p.status === 'authorized' ? 'Снять резерв' : label;
        actions.append(btn(text,() => partial ? captureAuthorization(p) : confirmAction(p,action,text),action==='capture'?'primary':'secondary'));
      }
      if (p.status === 'authorized' && deadline !== null) {
        holdActionTimer = setTimeout(renderActions,Math.min(3_600_000,Math.max(1,deadline-Date.now())));
      }
    };
    renderActions();
  } catch (e) {
    if (version !== state.dialog || !$dialog.open) return;
    note('dialog-message',explain(e),true);
    byId('dialog-content').replaceChildren();
  }
}
function confirmAction(payment, action, label) {
  const details = el('div',undefined,'detail'), controls = el('div',undefined,'dialog-actions');
  details.append(el('p',payment.description),el('p',money(shownPaymentAmount(payment)),'amount'));
  paymentFees(details,payment);
  const button = btn('Подтвердить', async () => {
    if (dialogBusy) return;
    const deadline = invoiceModeLabel(payment) ? holdDeadline(payment) : null;
    if (action === 'capture' && (payment.verification_only === true || deadline !== null && deadline <= Date.now())) {
      await openPayment(payment.id);
      return;
    }
    setDialogBusy(true); button.disabled=true;
    try {
      await api('/network/payments/' + encodeURIComponent(payment.id) + '/' + action,{method:'POST'});
      note('global-message','Статус платежа обновлён.');
      dismissMerchantDialog({immediate:true});
      await sync();
    } catch (e) { note('dialog-message',explain(e),true); }
    finally { setDialogBusy(false); button.disabled=false; }
  },'primary');
  controls.append(btn('Назад',()=>openPayment(payment.id)),button);
  details.append(controls);
  dialog(label + '?',details);
}

function captureAuthorization(payment) {
  if (dialogBusy || payment.card_authorization !== true || payment.status !== 'authorized') return;
  const ceiling = BigInt(payment.amount_minor);
  const details = el('div',undefined,'detail');
  const form = el('form');
  const amountField = textInput(14,'0,00');
  amountField.inputMode = 'decimal';
  amountField.value = amountInputText(ceiling);
  const hint = el('p',undefined,'capture-remainder muted');
  hint.id = 'capture-remainder';
  hint.setAttribute('role','status');
  amountField.setAttribute('aria-describedby',hint.id);
  const actions = el('div',undefined,'dialog-actions');
  const submit = el('button','Подтвердить списание','primary');
  submit.type = 'submit';
  actions.append(submit,btn('Назад',()=>openPayment(payment.id)));
  form.append(field('Сумма списания, VLR',amountField),hint,actions);
  details.append(el('p',payment.description),el('p','Лимит авторизации: ' + money(ceiling),'muted'),form);
  dialog('Списание по авторизации',details);
  const finalAmount = () => {
    const parsed = amount(amountField.value);
    return parsed !== null && BigInt(parsed) <= ceiling ? parsed : null;
  };
  const update = () => {
    const final = finalAmount();
    submit.disabled = final === null || dialogBusy;
    hint.textContent = final === null ? 'Введите сумму от 0,01 до ' + money(ceiling) + '.'
      : 'Освободится из резерва: ' + money(ceiling - BigInt(final));
  };
  amountField.addEventListener('input',update);
  update();
  form.addEventListener('submit',async e => {
    e.preventDefault();
    const final = finalAmount();
    if (dialogBusy || final === null) return;
    const deadline = holdDeadline(payment);
    if (deadline !== null && deadline <= Date.now()) {
      await openPayment(payment.id);
      return;
    }
    setDialogBusy(true);
    submit.disabled = true;
    try {
      await api('/network/payments/' + encodeURIComponent(payment.id) + '/capture',{method:'POST',data:{amount_minor:final}});
      note('global-message','Статус платежа обновлён.');
      dismissMerchantDialog({immediate:true});
      await sync();
    } catch (e) { note('dialog-message',explain(e),true); }
    finally { setDialogBusy(false); update(); }
  });
}

async function shopAuthorization(id) {
  if (dialogBusy) return;
  const shop = state.merchants.find(item => item.id === id);
  if (!shop) return;
  const title = 'Авторизация карты';
  const sequence = dialog(title,el('p','Загрузка…','muted'));
  const path = '/network/merchants/' + encodeURIComponent(id) + '/card-authorization';
  const read = async () => {
    const data = await api(path);
    if (typeof data.enabled !== 'boolean' || !Number.isSafeInteger(data.version) || data.version < 0 ||
        (data.amount_minor !== null && (!minorString(data.amount_minor) || amount(amountInputText(data.amount_minor)) === null))) {
      throw {code:'network_error'};
    }
    return data;
  };
  try {
    let current = await read();
    if (sequence !== state.dialog || !$dialog.open) return;
    const form = el('form');
    const enabled = el('input');
    enabled.type = 'checkbox';
    const toggle = field('Разрешить авторизацию карты',enabled);
    toggle.className = 'store-authorization-toggle';
    const input = textInput(14,'Не задана');
    input.inputMode = 'decimal';
    input.required = false;
    const save = el('button','Сохранить','primary');
    save.type = 'submit';
    const actions = el('div',undefined,'dialog-actions');
    actions.append(save);
    const apply = () => {
      enabled.checked = current.enabled;
      input.value = current.amount_minor === null ? '' : amountInputText(current.amount_minor);
      input.setCustomValidity('');
    };
    apply();
    input.addEventListener('input',() => input.setCustomValidity(''));
    form.append(el('h3',shop.name),toggle,
      el('p','Разрешает выставлять счета с резервом и списывать фактическую сумму заказа позже. На обычные и уже выставленные счета не влияет.','muted'),
      field('Сумма по умолчанию, VLR',input),
      el('p','Необязательная подсказка для нового счёта. Можно изменить при создании. В настройках отдельной веб-кассы можно задать свою сумму.','muted'),
      actions);
    const formSequence = dialog(title,form);
    form.addEventListener('submit',async e => {
      e.preventDefault();
      if (dialogBusy) return;
      if (input.value.trim() && amount(input.value) === null) {
        input.setCustomValidity('Введите положительную сумму, например 2,00, или оставьте поле пустым.');
        input.reportValidity();
        return;
      }
      const payload = {enabled:enabled.checked,amount_minor:amount(input.value),version:current.version};
      setDialogBusy(true);
      enabled.disabled = input.disabled = save.disabled = true;
      note('dialog-message');
      try {
        const updated = await api(path,{method:'POST',data:payload});
        const latest = state.merchants.find(item => item.id === id);
        if (latest) Object.assign(latest,{card_authorization_enabled:updated.enabled,authorization_amount_minor:updated.amount_minor});
        $dialog.close();
        note('global-message','Настройки авторизации сохранены.');
        renderMerchants();
        byId('merchants').querySelectorAll('button[data-shop-auth]').forEach(button => {
          if (button.dataset.shopAuth === id) button.focus();
        });
      } catch (error) {
        if (formSequence !== state.dialog || !$dialog.open) return;
        if (error.status !== 409) { note('dialog-message',explain(error),true); return; }
        try {
          current = await read();
          apply();
          note('dialog-message','Настройки изменились в другом окне. Показаны сохранённые значения. Проверьте их перед повторным сохранением.',true);
        } catch (refreshError) {
          note('dialog-message','Не удалось обновить настройки. Закройте и откройте форму заново.',true);
          actions.replaceChildren(btn('Загрузить настройки',() => shopAuthorization(id)));
        }
      } finally { setDialogBusy(false); enabled.disabled = input.disabled = save.disabled = false; }
    });
  } catch (e) {
    if (sequence !== state.dialog || !$dialog.open) return;
    byId('dialog-content').replaceChildren(btn('Повторить',() => shopAuthorization(id)));
    note('dialog-message',explain(e),true);
  }
}

async function terminalAuthorization(terminal) {
  if (dialogBusy) return;
  const title = 'Сумма для веб-кассы';
  const version = dialog(title,el('p','Загрузка…','muted'));
  const path = '/network/terminals/' + encodeURIComponent(terminal.id) + '/authorization';
  try {
    const {amount_minor:current} = await api(path);
    if (version !== state.dialog || !$dialog.open) return;
    const form = el('form');
    const input = textInput(14,'Например, 2,00');
    input.inputMode = 'decimal';
    input.required = false;
    input.value = minorString(current) ? amountInputText(current) : '';
    input.addEventListener('input',() => input.setCustomValidity(''));
    const controls = el('div',undefined,'dialog-actions');
    const save = el('button','Сохранить','primary');
    save.type = 'submit';
    const update = async value => {
      if (dialogBusy) return;
      setDialogBusy(true);
      save.disabled = clear.disabled = true;
      try {
        const {amount_minor:stored} = await api(path,{method:'POST',data:{amount_minor:value}});
        terminal.authorization_amount_minor = stored;
        $dialog.close();
        note('global-message',stored === null ? 'Сумма авторизации сброшена.' : 'Сумма авторизации сохранена.');
        await sync();
      } catch (e) { note('dialog-message',explain(e),true); }
      finally { setDialogBusy(false); save.disabled = clear.disabled = false; }
    };
    const clear = btn('Сбросить сумму',()=>update(null));
    controls.append(save,clear);
    form.append(el('h3',terminal.name),el('p','Заменяет сумму по умолчанию этой торговой точки для данной кассы. В новом счёте сумму можно изменить.','muted'),
      field('Сумма авторизации, VLR',input),controls);
    form.addEventListener('submit',e => {
      e.preventDefault();
      if (!input.value.trim()) { void update(null); return; }
      const value = amount(input.value);
      if (value === null) {
        input.setCustomValidity('Введите положительную сумму, например 2,00.');
        input.reportValidity();
        return;
      }
      void update(value);
    });
    dialog(title,form);
  } catch (e) {
    if (version === state.dialog && $dialog.open) {
      note('dialog-message',explain(e),true);
      byId('dialog-content').replaceChildren();
    }
  }
}

async function credential(terminal) {
  if (dialogBusy) return;
  const version = dialog('Доступ кассы',el('p','Загрузка…','muted'));
  const path = '/network/terminals/' + encodeURIComponent(terminal.id) + '/credential';
  try {
    const {credential:key} = await api(path);
    if (version !== state.dialog || !$dialog.open) return;
    const detail = el('div',undefined,'detail');
    detail.append(el('h3',terminal.name),el('p',key ? (key.active ? 'Ключ действует до ' : 'Срок ключа истёк ') + date(key.expires_at) : 'Для этой кассы ещё не выпущен ключ.','muted'));
    const controls = el('div',undefined,'dialog-actions');
    const update = issue => {
      const label = issue ? (key ? 'Заменить ключ' : 'Выпустить ключ') : 'Отозвать ключ';
      const box = el('div',undefined,'detail');
      box.append(el('p',key ? 'Текущий ключ перестанет работать, пока вы не обновите его в интеграции сайта.' : 'Новый ключ будет показан один раз.'));
      const confirm = btn(label,async() => {
        if (dialogBusy) return;
        setDialogBusy(true); confirm.disabled=true;
        try {
          const result = await api(path + (issue ? '' : '/revoke'),{method:'POST',data:{expected_id:key?.id || null}});
          if (issue) {
            const secret = el('div',undefined,'detail');
            secret.append(el('p','Ключ показан один раз. Сохраните его в безопасном месте.'),field('Ключ кассы',readOnlyInput(result.device_key)),
              el('p','Действует до ' + date(result.expires_at),'muted'),btn('Копировать ключ',()=>copy(result.device_key),'primary'));
            dialog('Ключ кассы выпущен',secret);
          } else {
            note('global-message','Ключ кассы отозван.');
            $dialog.close();
          }
        } catch(e) { note('dialog-message',explain(e),true); }
        finally { setDialogBusy(false); confirm.disabled=false; }
      },'primary');
      box.append(confirm);
      dialog(label + '?',box);
    };
    controls.append(btn(key ? 'Заменить ключ' : 'Выпустить ключ',()=>update(true),'primary'));
    if (key) controls.append(btn('Отозвать ключ',()=>update(false)));
    detail.append(controls);
    dialog('Доступ кассы',detail);
  } catch (e) {
    if (version !== state.dialog || !$dialog.open) return;
    note('dialog-message',explain(e),true);
    byId('dialog-content').replaceChildren();
  }
}

function setupCardStage() {
  const stage = document.querySelector('.gate-art');
  if (!stage) return;
  const cards = [...stage.querySelectorAll('.gate-card')];
  const enableMotion = matchMedia('(prefers-reduced-motion: no-preference)');
  const fine = matchMedia('(hover: hover) and (pointer: fine)');
  let frame = 0, point = null;
  const clearPointer = () => {
    point = null;
    if (frame) { cancelAnimationFrame(frame); frame = 0; }
    for (const card of cards) for (const prop of ['--move-x','--move-y','--move-r']) card.style.removeProperty(prop);
  };
  stage.addEventListener('pointermove', e => {
    if (!enableMotion.matches || !fine.matches || e.pointerType !== 'mouse') return;
    point = [e.clientX,e.clientY];
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (!point) return;
      const rect = stage.getBoundingClientRect();
      if (!rect.width || !rect.height) return;
      const x = Math.max(-1, Math.min(1, (point[0] - rect.left) * 2 / rect.width - 1));
      const y = Math.max(-1, Math.min(1, (point[1] - rect.top) * 2 / rect.height - 1));
      cards.forEach((card, index) => {
        const weight = [3,-6,9,-13][index];
        card.style.setProperty('--move-x', `${(x * weight).toFixed(2)}px`);
        card.style.setProperty('--move-y', `${(y * weight * .6).toFixed(2)}px`);
        card.style.setProperty('--move-r', `${(x * weight * .38).toFixed(2)}deg`);
      });
    });
  });
  stage.addEventListener('pointerleave', clearPointer);
  stage.addEventListener('pointercancel', clearPointer);
  enableMotion.addEventListener?.('change',clearPointer);
  if ('IntersectionObserver' in window) {
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      stage.dataset.inView = '';
      observer.disconnect();
    }, {threshold:.24});
    observer.observe(stage);
  } else stage.dataset.inView = '';
}
setupCardStage();

async function enter(me) {
  state.generation++;
  byId('account-name').textContent = me.username || 'Аккаунт Velora';
  byId('gate').hidden = true;
  byId('workspace').hidden = false;
  byId('login').reset();
  byId('login-code-field').hidden = true;
  byId('login-code').required = false;
  for (const b of document.querySelectorAll('[data-open]')) b.disabled = true;
  show(location.hash.slice(1));
  await refreshDashboard();
}
byId('login').onsubmit = async e => {
  e.preventDefault();
  const b = byId('login-submit');
  b.disabled = true;
  note('auth-message');
  try {
    const {token} = await api('/auth/email/login',{method:'POST',data:{
      email:byId('login-email').value.trim(),password:byId('login-password').value,code:byId('login-code').value.trim() || null,
    }});
    if (typeof token !== 'string') throw {code:'unauthorized'};
    await api('/auth/browser/session',{method:'POST',data:{},token});
    try { await enter(await api('/me')); } catch (err) {
      note(byId('workspace').hidden ? 'auth-message' : 'global-message',explain(err),true);
    }
  } catch(e) {
    if (['mfa_required','mfa_invalid'].includes(e.code)) {
      byId('login-code-field').hidden = false;
      byId('login-code').required = true;
      byId('login-code').focus();
    }
    note('auth-message',explain(e),true);
  } finally { b.disabled = false; }
};
byId('logout').onclick = async () => {
  const b = byId('logout'); b.disabled=true;
  try {
    await api('/auth/browser/logout',{method:'POST',data:{}});
    state.generation++;
    Object.assign(state,{merchants:[],companies:[],payments:[],recent:[],cursor:null,quote:null});
    currentFilters = {};
    byId('filters').reset();
    byId('workspace').hidden = true;
    byId('gate').hidden = false;
    note('global-message');
    note('auth-message');
    if ($dialog.open) dismissMerchantDialog({immediate:true,navigating:true});
    for (const id of ['recent-payments','all-payments','merchants']) byId(id).replaceChildren();
    byId('login-email').focus();
  } catch(e) { note('global-message',explain(e),true); }
  finally { b.disabled=false; }
};

void (async () => {
  const initial = configureServices();
  try {
    const me = await api('/me');
    await initial;
    await enter(me);
  } catch (e) {
    if (e.code !== 'unauthorized') note(byId('workspace').hidden?'auth-message':'global-message',explain(e),true);
  }
})();
