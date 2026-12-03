'use strict';
(() => {
  const byId = id => document.getElementById(id);
  const paymentId = location.pathname.match(/^\/(?:pay\/)?([0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})\/?$/i)?.[1]?.toLowerCase();
  const labels = {
    pending:'Ожидает оплаты', authorized:'Резерв подтверждён · продавец ещё не списал средства',
    captured:'Оплачено', refunded:'Средства возвращены', cancelled:'Счёт отменён', expired:'Срок действия истёк'
  };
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
        byId('merchant').textContent = 'Счёт не найден';
        byId('state').textContent = 'Проверьте ссылку от продавца.';
        return;
      }
      if (!r.ok) throw Error('unavailable');
      const p = await r.json();
      if (p.id !== paymentId || !Object.hasOwn(labels, p.status) || p.currency !== 'SIM:VLR' || !/^\d{1,13}$/.test(p.amount_minor)) throw Error('invalid');
      const n = BigInt(p.amount_minor);
      const bank = new URL(p.bank_url, location.origin);
      if ((bank.origin !== location.origin && bank.protocol !== 'https:') || bank.username || bank.password || bank.hash || bank.pathname !== '/bank' || bank.search !== '?checkout=' + paymentId) throw Error('invalid');
      byId('merchant').textContent = p.merchant;
      byId('description').textContent = p.description;
      byId('amount').textContent = (n / 100n).toLocaleString('ru-RU') + ',' + String(n % 100n).padStart(2, '0') + '\u00a0VLR';
      byId('amount').hidden = false;
      if (byId('state').dataset.status !== p.status) {
        byId('state').dataset.status = p.status;
        byId('state').textContent = labels[p.status];
      }
      const expires = new Date(p.expires_at);
      byId('expires').hidden = p.status !== 'pending' || Number.isNaN(expires.getTime());
      if (!byId('expires').hidden) byId('expires').textContent = 'Действует до ' + expires.toLocaleString('ru-RU', {dateStyle:'medium', timeStyle:'short'});
      byId('card-link').href = bank.href;
      byId('methods').hidden = p.status !== 'pending';
      byId('fast-pay').hidden = !p.fast_pay;
      pending = ['pending','authorized'].includes(p.status);
      byId('refresh').hidden = !pending;
    } catch {
      byId('state').textContent = 'Не удалось получить состояние счёта.';
      byId('state').removeAttribute('data-status');
      byId('refresh').hidden = false;
    } finally { clearTimeout(timeout); byId('refresh').disabled = false; inFlight = false; refreshSoon(); }
  }
  byId('qr-details').addEventListener('toggle', e => {
    if (e.currentTarget.open && !byId('qr').hasAttribute('src')) {
      byId('qr').src = endpoint + '/qr.svg'; byId('qr').hidden = false;
    }
  });
  byId('qr').addEventListener('error', () => {
    byId('qr').hidden = true; byId('qr').removeAttribute('src');
    byId('qr-help').textContent = 'Код недоступен. Проверьте срок действия счёта или выберите оплату картой.';
  });
  byId('refresh').onclick = load;
  document.addEventListener('visibilitychange', () => { if (pending && !document.hidden) load(); else clearTimeout(timer); });
  load();
})();
