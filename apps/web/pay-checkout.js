'use strict';
(() => {
  const byId = id => document.getElementById(id);
  const paymentId = location.pathname.match(/^\/(?:pay\/)?([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})\/?$/i)?.[1]?.toLowerCase();
  const labels = {
    pending:'Ожидает оплаты', authorized:'Резерв подтверждён · продавец ещё не списал средства',
    captured:'Оплачено', refunded:'Средства возвращены', cancelled:'Счёт отменён', expired:'Срок действия истёк'
  };
  const guidance = {
    authorized:'Средства пока только в резерве. Повторно платить не нужно.',
    captured:'Повторно платить не нужно.',
    expired:'Попросите продавца прислать новый счёт.',
    cancelled:'Если вы ещё хотите оплатить заказ, попросите продавца выставить новый счёт.',
    refunded:'Возврат относится к этому счёту.'
  };
  function holdInfo(p) {
    const verification = p.verification_only === true, authorization = p.card_authorization === true;
    const seconds = p.authorization_hold_seconds;
    const timed = Number.isInteger(seconds) && seconds >= 60 && seconds <= 3600;
    const duration = timed ? Math.floor(seconds / 60) + ' мин' + (seconds % 60 ? ' ' + seconds % 60 + ' с' : '') : '';
    const expiry = Number.isSafeInteger(p.hold_expires_at) && p.hold_expires_at > 0
      ? new Date(p.hold_expires_at * 1000) : null;
    const cutoff = expiry && !Number.isNaN(expiry.getTime()) ? expiry : null;
    return {verification, authorization, active: verification || authorization || timed, duration, cutoff};
  }
  function publicAmount(value) {
    const n = BigInt(value);
    return (n / 100n).toLocaleString('ru-RU') + ',' + String(n % 100n).padStart(2, '0') + '\u00a0VLR';
  }
  function settledAmount(p) {
    const n = p.captured_amount_minor;
    return typeof n === 'string' && /^[0-9]{1,13}$/.test(n) && BigInt(n) > 0n && BigInt(n) <= BigInt(p.amount_minor) ? n : null;
  }
  function holdDisclosure(p, hold) {
    const box = byId('checkout-hold'), title = byId('checkout-hold-title'), note = byId('checkout-hold-note');
    const shown = hold.active && ['pending','authorized'].includes(p.status);
    box.hidden = !shown;
    title.textContent = '';
    note.textContent = '';
    if (!shown) return;
    title.textContent = p.status === 'authorized' && hold.cutoff
      ? 'Резерв до ' + hold.cutoff.toLocaleString('ru-RU', {dateStyle:'medium',timeStyle:'short'})
      : hold.duration ? 'Временный резерв: ' + hold.duration : 'Временный резерв';
    note.textContent = hold.verification
      ? 'Это проверка карты, не оплата. Продавец не может списать средства. Резерв снимется автоматически.'
      : hold.authorization ? 'Списания пока не было. Продавец сможет списать не больше указанного максимума. Неиспользованная сумма станет доступна после списания или снятия резерва.'
        : 'Продавец может списать средства, пока действует резерв. Если списания не будет, резерв снимется автоматически.';
  }
  function holdStatus(p, hold) {
    if (!hold.active) return [labels[p.status],guidance[p.status]];
    if (p.status === 'pending')
      return hold.verification || hold.authorization ? ['Ожидает подтверждения карты',''] : [labels.pending,''];
    if (p.status === 'authorized') {
      const elapsed = hold.cutoff && hold.cutoff.getTime() <= Date.now();
      return [
        hold.verification ? 'Карта подтверждена · средства в резерве' : 'Средства в резерве',
        elapsed ? 'Срок резерва подошёл к концу. Обновите статус, чтобы проверить освобождение средств.'
          : 'Повторно подтверждать не нужно.'
      ];
    }
    if (hold.authorization && ['captured','refunded'].includes(p.status)) {
      if (!settledAmount(p)) return ['Сумма списания недоступна','Обновите статус счёта.'];
      const partial = BigInt(settledAmount(p)) < BigInt(p.amount_minor);
      return p.status === 'captured'
        ? ['Списано',partial ? 'Неиспользованная часть резерва освобождена.' : 'Списана вся сумма резерва.']
        : ['Средства возвращены','Возвращена фактически списанная сумма.'];
    }
    if (['expired','cancelled'].includes(p.status) && hold.cutoff)
      return ['Резерв снят',hold.verification ? 'Средства разблокированы. Оплаты не было.' : 'Средства разблокированы. Продавец их не списал.'];
    if (hold.verification && ['expired','cancelled'].includes(p.status))
      return [p.status === 'expired' ? 'Срок проверки истёк' : 'Проверка отменена','Проверка карты не завершена.'];
    if (hold.verification && ['captured','refunded'].includes(p.status))
      return ['Статус проверки недоступен','Обновите статус счёта.'];
    return [labels[p.status],guidance[p.status]];
  }
  function help(text) {
    byId('checkout-help').textContent = text || '';
    byId('checkout-help').hidden = !text;
  }
  if (!paymentId) { byId('merchant').textContent = 'Счёт не найден'; byId('state').textContent = 'Проверьте ссылку от продавца.'; return; }
  const endpoint = '/api/v1/pay/checkout/' + paymentId;
  let timer, pending = false, inFlight = false;
  function refreshSoon() {
    clearTimeout(timer);
    if (pending && !document.hidden) timer = setTimeout(load, 6500);
  }
  async function load() {
    if (inFlight) return;
    inFlight = true;
    byId('refresh').disabled = true;
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 10000);
    try {
      const r = await fetch(endpoint, {cache:'no-store', credentials:'omit', redirect:'error', signal:controller.signal});
      if (r.status === 404) {
        pending = false;
        byId('methods').hidden = true;
        byId('amount').hidden = true;
        byId('expires').hidden = true;
        byId('checkout-hold').hidden = true;
        byId('checkout-kind').textContent = 'Счёт к оплате';
        byId('refresh').hidden = true;
        byId('description').textContent = '';
        byId('merchant').textContent = 'Счёт не найден';
        byId('state').removeAttribute('data-status');
        byId('state').textContent = 'Проверьте ссылку от продавца.';
        help('');
        return;
      }
      if (!r.ok) throw Error('unavailable');
      const p = await r.json();
      if (p.id !== paymentId || !Object.hasOwn(labels, p.status) || p.currency !== 'SIM:VLR' || !/^\d{1,13}$/.test(p.amount_minor)) throw Error('invalid');
      const bank = new URL(p.bank_url, location.origin);
      if ((bank.origin !== location.origin && bank.protocol !== 'https:') || bank.username || bank.password || bank.hash || bank.pathname !== '/bank' || bank.search !== '?checkout=' + paymentId) throw Error('invalid');
      byId('merchant').textContent = p.merchant;
      byId('description').textContent = p.description;
      const hold = holdInfo(p), [status, guidanceText] = holdStatus(p, hold);
      const settled = hold.authorization && ['captured','refunded'].includes(p.status);
      const displayedAmount = settled ? settledAmount(p) : p.amount_minor;
      byId('amount').textContent = displayedAmount
        ? (hold.authorization && !settled ? 'До ' : '') + publicAmount(displayedAmount) : '';
      byId('amount').hidden = !displayedAmount;
      byId('checkout-kind').textContent = hold.verification ? 'Проверка карты' : hold.authorization ? 'Авторизация карты' : 'Счёт к оплате';
      byId('methods-heading').textContent = hold.verification || hold.authorization ? 'Способ подтверждения' : 'Способ оплаты';
      if (byId('state').dataset.status !== p.status) byId('state').dataset.status = p.status;
      if (byId('state').textContent !== status) byId('state').textContent = status;
      help(guidanceText);
      holdDisclosure(p, hold);
      const expires = new Date(p.expires_at);
      byId('expires').hidden = p.status !== 'pending' || Number.isNaN(expires.getTime());
      if (!byId('expires').hidden) byId('expires').textContent = 'Действует до ' + expires.toLocaleString('ru-RU', {dateStyle:'medium', timeStyle:'short'});
      byId('card-link').href = bank.href;
      byId('methods').hidden = p.status !== 'pending';
      const showQr = p.status === 'pending' && p.fast_pay === true;
      byId('fast-pay').hidden = !showQr;
      if (showQr && !byId('qr').hasAttribute('src') && byId('qr-retry').hidden) loadQr();
      pending = ['pending','authorized'].includes(p.status);
      byId('refresh').hidden = !pending && !(hold.verification && ['captured','refunded'].includes(p.status)) && !(settled && !displayedAmount);
    } catch {
      const lastStatus = byId('state').dataset.status;
      if (!lastStatus) byId('state').textContent = 'Не удалось получить состояние счёта.';
      byId('methods').hidden = true;
      byId('expires').hidden = true;
      help(lastStatus ? 'Показан последний подтверждённый статус. Не удалось его обновить.' :
        'Действия с оплатой появятся после проверки статуса.');
      byId('refresh').hidden = false;
    } finally { clearTimeout(timeout); byId('refresh').disabled = false; inFlight = false; refreshSoon(); }
  }
  function loadQr() {
    byId('qr-retry').hidden = true;
    byId('qr-help').textContent = 'Загружаем QR…';
    byId('qr').src = endpoint + '/qr.svg';
  }
  byId('qr').addEventListener('load', () => {
    byId('qr').hidden = false;
    byId('qr-help').textContent = 'Отсканируйте код в Velora и проверьте сумму.';
  });
  byId('qr').addEventListener('error', () => {
    byId('qr').hidden = true; byId('qr').removeAttribute('src');
    byId('qr-help').textContent = 'Код не загрузился. Повторите загрузку или выберите оплату картой.';
    byId('qr-retry').hidden = false;
  });
  byId('qr-retry').onclick = loadQr;
  byId('refresh').onclick = load;
  document.addEventListener('visibilitychange', () => { if (pending && !document.hidden) load(); else clearTimeout(timer); });
  load();
})();
