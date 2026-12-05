'use strict';
(() => {
  const el = id => document.getElementById(id);
  const endpoint = '/api/v1/device/web/';
  const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i;
  const retryMessage = 'Результат пока неизвестен. Проверьте связь и повторите запрос с той же суммой.';
  let register, attempt, busy = false;

  async function api(path, options = {}) {
    const response = await fetch(endpoint + path, {
      credentials: 'same-origin', redirect: 'error', cache: 'no-store',
      signal: AbortSignal.timeout(15000), ...options
    });
    if (!response.ok) {
      const error = new Error();
      error.status = response.status;
      error.code = (await response.json().catch(() => ({}))).error;
      throw error;
    }
    return response.status === 204 ? null : response.json();
  }

  function message(text) { el('message').textContent = text; }
  function showPair(text) {
    register = attempt = null;
    el('sale').hidden = true;
    el('pair').hidden = false;
    el('restore').hidden = true;
    message(text);
    el('device-key').focus();
  }
  const storageKey = () => 'velora.sale.' + register.terminal_id;
  function updateSale() {
    el('amount').readOnly = Boolean(attempt) || busy;
    el('submit-sale').disabled = busy;
    el('submit-sale').textContent = busy ? 'Открываем счёт…' : attempt ? 'Повторить запрос' : 'Принять оплату';
  }
  async function restore(paired = false) {
    el('restore').hidden = el('sale').hidden = el('pair').hidden = true;
    message('Проверяем подключение…');
    try {
      register = await api('session');
      if (!uuid.test(register.terminal_id)) throw Error();
      attempt = JSON.parse(sessionStorage.getItem(storageKey()));
      el('register-name').textContent = [register.merchant, register.terminal].join(' · ');
      el('currency').textContent = register.currency.replace(/^SIM:/, '');
      el('amount').value = attempt ? (BigInt(attempt.amount) / 100n) + ',' + String(BigInt(attempt.amount) % 100n).padStart(2, '0') : '';
      updateSale();
      el('sale').hidden = false;
      message(attempt ? retryMessage : '');
      (attempt ? el('submit-sale') : el('amount')).focus();
    } catch (err) {
      if (err.status === 401) {
        showPair(paired ? 'Не удалось сохранить подключение. Разрешите cookies для кассы.' : '');
      } else {
        message('Не удалось восстановить кассу. Проверьте соединение и доступность хранилища браузера.');
        el('restore').hidden = false;
      }
    }
  }
  el('restore').onclick = () => restore();
  el('pair-form').onsubmit = async event => {
    event.preventDefault();
    if (busy) return;
    const key = el('device-key').value.trim();
    el('device-key').value = '';
    if (!/^vpos_[0-9a-f]{64}$/.test(key)) { showPair('Проверьте формат ключа кассы.'); return; }
    busy = true;
    const button = event.currentTarget.querySelector('button');
    button.disabled = true;
    message('Подключаем кассу…');
    try {
      await api('session', {method: 'POST', headers: {Authorization: 'Bearer ' + key}});
      busy = false;
      await restore(true);
    } catch (err) {
      showPair(err.status === 401 ? 'Ключ недействителен. Проверьте его в Velora Merchant.' :
        'Не удалось подключить кассу. Проверьте соединение и повторите вход.');
    } finally { busy = false; button.disabled = false; }
  };

  function amountMinor(input) {
    const parts = /^(\d{1,11})(?:[.,](\d{1,2}))?$/.exec(input.trim());
    if (!parts) return null;
    const n = BigInt(parts[1]) * 100n + BigInt((parts[2] || '').padEnd(2, '0'));
    return n > 0n && n <= 1000000000000n ? String(n) : null;
  }
  el('sale-form').onsubmit = async event => {
    event.preventDefault();
    if (busy || !register) return;
    if (!attempt) {
      const amount = amountMinor(el('amount').value);
      if (!amount) { message('Введите сумму от 0,01 до 10 000 000 000 с точностью до двух знаков.'); return; }
      try {
        const next = {amount, key: crypto.randomUUID()};
        sessionStorage.setItem(storageKey(), JSON.stringify(next));
        attempt = next;
      } catch { message('Не удалось сохранить запрос. Разрешите хранилище браузера и повторите.'); return; }
    }
    busy = true;
    updateSale();
    message('');
    try {
      const result = await api('invoice', {
        method: 'POST', headers: {'Content-Type': 'application/json', 'Idempotency-Key': attempt.key},
        body: JSON.stringify({terminal_id: register.terminal_id, amount_minor: attempt.amount})
      });
      const url = new URL(result.checkout_url, location.origin);
      if (!uuid.test(result.id) || !['/' + result.id, '/pay/' + result.id].includes(url.pathname)
          || url.username || url.password || url.search || url.hash
          || (url.origin !== location.origin && url.protocol !== 'https:')) throw Error();
      location.assign(url.href);
      sessionStorage.removeItem(storageKey());
      return;
    } catch (err) {
      if (err.status === 401) {
        showPair('Подключение истекло или ключ отозван. Введите действующий ключ.');
      } else if (err.code === 'credential_changed') {
        busy = false;
        await restore();
      } else if (err.status === 400 || err.status === 403) {
        sessionStorage.removeItem(storageKey());
        attempt = null;
        message(err.status === 403 ? 'Доступ к кассе запрещён. Проверьте адрес терминала.' :
          'Счёт не создан. Проверьте сумму и повторите запрос.');
      } else if (err.status === 429) {
        message('Слишком много запросов. Подождите и повторите запрос с той же суммой.');
      } else {
        message(retryMessage);
      }
    }
    busy = false;
    updateSale();
  };
  window.addEventListener('pageshow', event => { if (event.persisted) { busy = false; restore(); } });
  restore();
})();
