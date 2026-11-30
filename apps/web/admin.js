'use strict';
(() => {
  const $ = id => document.getElementById(id);
  const I18N = {
    en: {
      logout:'Log out', gate_eyebrow:'RESTRICTED ACCESS', gate_title:'Owner console',
      gate_hint:'Open the bot, tap Admin panel → Website code, then enter the 8-character code here. It expires in 10 minutes.',
      gate_code:'Access code', gate_open:'Open console',
      gate_fine:'Read-only metrics. Destructive actions require confirmation. Nothing here moves customer money directly.',
      console_eyebrow:'OWNER CONSOLE', console_title:'Platform status',
      tab_overview:'Overview', tab_users:'Users', tab_finance:'Finance', tab_queue:'Queue', tab_schema:'Schema',
      actions_title:'Operations', act_maintenance:'Run background jobs', act_cleanup:'Clean expired sessions',
      act_purge:'Anonymize expired deletions',
      users:'Users', deleted:'Deleted', pending:'Pending deletion', sessions:'Active sessions', accounts:'Accounts',
      deposits:'Customer deposits', journals:'Journal entries', outbox:'Stored events', cards:'Cards', companies:'Companies',
      banks:'Commercial banks', version:'Version', as_of:'Updated',
      user:'User', email:'Email', created:'Created', balance:'VLR balance', status:'Status', active:'Active',
      deleted_badge:'Deleted', pending_badge:'Deletion hold', unverified:'Email unverified',
      currency:'Currency', balance_total:'Total balance', transfers:'Transfers', rtgs:'RTGS', payments:'Payments',
      job:'Job', failures:'Failures in a row', next_run:'Next run', dead_letters:'Dead letters (24h)', stored:'Stored outbox events',
      no_data:'No data yet.', applied:'Applied migrations', failed:'Failed', latest:'Latest migration',
      ok:'Done.', confirm_purge:'Anonymize every account whose seven-day hold has expired?',
      invalid_code:'Code is invalid or expired. Generate a new one in the bot.',
      load_failed:'Could not load data. Sign in again if the session expired.'
    },
    ru: {
      logout:'Выйти', gate_eyebrow:'ДОСТУП ОГРАНИЧЕН', gate_title:'Панель владельца',
      gate_hint:'Откройте бота, нажмите «Админ-панель» → «Код для сайта» и введите 8-символьный код. Он действует 10 минут.',
      gate_code:'Код доступа', gate_open:'Открыть панель',
      gate_fine:'Метрики только для чтения. Опасные действия требуют подтверждения. Деньги клиентов здесь напрямую не двигаются.',
      console_eyebrow:'ПАНЕЛЬ ВЛАДЕЛЬЦА', console_title:'Состояние платформы',
      tab_overview:'Обзор', tab_users:'Пользователи', tab_finance:'Финансы', tab_queue:'Очередь', tab_schema:'Схема',
      actions_title:'Операции', act_maintenance:'Запустить фоновые задачи', act_cleanup:'Очистить истёкшие сессии',
      act_purge:'Анонимизировать просроченные удаления',
      users:'Пользователи', deleted:'Удалённые', pending:'Ждут удаления', sessions:'Активные сессии', accounts:'Счета',
      deposits:'Депозиты клиентов', journals:'Записи журнала', outbox:'События в outbox', cards:'Карты', companies:'Компании',
      banks:'Коммерческие банки', version:'Версия', as_of:'Обновлено',
      user:'Пользователь', email:'Email', created:'Создан', balance:'Баланс VLR', status:'Статус', active:'Активен',
      deleted_badge:'Удалён', pending_badge:'Заморожен', unverified:'Email не подтверждён',
      currency:'Валюта', balance_total:'Суммарный баланс', transfers:'Переводы', rtgs:'Межбанк', payments:'Платежи',
      job:'Задача', failures:'Ошибок подряд', next_run:'Следующий запуск', dead_letters:'Dead-letter за 24 ч', stored:'События в outbox',
      no_data:'Данных пока нет.', applied:'Применено миграций', failed:'Неуспешных', latest:'Последняя миграция',
      ok:'Готово.', confirm_purge:'Анонимизировать все аккаунты, у которых истёк семидневный срок?',
      invalid_code:'Код неверен или истёк. Сгенерируйте новый в боте.',
      load_failed:'Не удалось загрузить данные. Войдите заново, если сессия истекла.'
    }
  };
  let lang = localStorage.getItem('velora-admin-lang') || 'en';
  if (!['en','ru'].includes(lang)) lang = 'en';
  const t = k => I18N[lang][k] || I18N.en[k] || k;
  let token = sessionStorage.getItem('velora-owner') || '';
  let tab = 'overview';
  const cache = {};

  function applyLang() {
    document.documentElement.lang = lang;
    document.querySelectorAll('[data-i18n]').forEach(el => { el.textContent = t(el.dataset.i18n); });
    $('lang').textContent = lang === 'en' ? 'RU' : 'EN';
    render();
  }

  const money = v => {
    try { const n = BigInt(v), a = n < 0n ? -n : n; return (n < 0n ? '−' : '') + (a / 100n).toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-US') + (lang === 'ru' ? ',' : '.') + String(a % 100n).padStart(2, '0'); }
    catch { return '—'; }
  };
  const date = s => { if (!s) return '—'; const d = new Date(s); return Number.isNaN(d.getTime()) ? '—' : d.toLocaleString(lang === 'ru' ? 'ru-RU' : 'en-GB', { dateStyle: 'medium', timeStyle: 'short' }); };
  const esc = s => String(s == null ? '' : s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const metric = (label, value) => `<div class="metric"><b>${esc(value)}</b><span>${esc(label)}</span></div>`;
  const table = (head, rows) => rows.length ? `<table><thead><tr>${head.map(h => `<th>${esc(h)}</th>`).join('')}</tr></thead><tbody>${rows.map(r => `<tr>${r.map(c => `<td>${c}</td>`).join('')}</tr>`).join('')}</tbody></table>` : `<p class="muted">${esc(t('no_data'))}</p>`;

  function render() {
    const p = $('panel');
    if (!p || $('console').hidden) return;
    const d = cache[tab];
    if (!d) { p.innerHTML = '<p class="muted">…</p>'; return; }
    if (tab === 'overview') {
      p.innerHTML = `<div class="cards">${[
        metric(t('users'), d.users), metric(t('pending'), d.pending_deletion), metric(t('deleted'), d.deleted),
        metric(t('sessions'), d.sessions), metric(t('accounts'), d.accounts), metric(t('deposits'), money(d.deposits_minor) + ' VLR'),
        metric(t('journals'), d.journals), metric(t('outbox'), d.outbox), metric(t('cards'), d.cards),
        metric(t('companies'), d.companies), metric(t('banks'), d.banks), metric(t('version'), d.version)
      ].join('')}</div>`;
    } else if (tab === 'users') {
      p.innerHTML = table([t('user'), t('email'), t('created'), t('balance'), t('status')], (d.items || []).map(u => [
        `<strong>${esc(u.username)}</strong>`, esc(u.email || '—'), esc(date(u.created_at)), esc(money(u.balance_minor)),
        u.deleted ? `<span class="badge">${esc(t('deleted_badge'))}</span>` : u.deletion_due_at ? `<span class="badge warn">${esc(t('pending_badge'))} · ${esc(date(u.deletion_due_at))}</span>` : `<span class="badge ok">${esc(t('active'))}</span>`
      ]));
    } else if (tab === 'finance') {
      p.innerHTML = `<div class="cards">${[
        metric(t('transfers'), d.transfers), metric(t('rtgs'), d.rtgs), metric(t('payments'), d.payments),
        metric(t('cards'), d.cards), metric(t('companies'), d.companies), metric(t('outbox'), d.outbox)
      ].join('')}</div>` + `<h2>${esc(t('balance_total'))}</h2>` + table([t('currency'), t('balance')], (d.currencies || []).map(c => [esc(String(c.currency).replace('SIM:', '')), esc(money(c.balance_minor))]));
    } else if (tab === 'queue') {
      const items = d.items || [];
      p.innerHTML = `<ul class="list">${items.map(x => `<li><strong>${esc(x.name)}</strong><span>${esc(t('failures'))}: ${esc(x.failures)} · ${esc(t('next_run'))}: ${esc(date(x.next_run_at))}</span></li>`).join('') || `<li>${esc(t('no_data'))}</li>`}</ul><h2>${esc(t('dead_letters'))}: ${esc(d.dead_letters_24h ?? 0)} · ${esc(t('stored'))}: ${esc(d.stored_outbox_events ?? 0)}</h2>`;
    } else if (tab === 'schema') {
      p.innerHTML = `<div class="cards">${metric(t('latest'), d.version ?? '—')}${metric(t('applied'), d.applied ?? '—')}${metric(t('failed'), d.failed ?? '—')}</div>`;
    }
    $('as-of').textContent = d.as_of ? `${t('as_of')} ${date(d.as_of)}` : '';
  }

  async function api(path, body) {
    const headers = { Accept: 'application/json' };
    if (body !== undefined) headers['Content-Type'] = 'application/json';
    if (token) headers.Authorization = 'Bearer ' + token;
    const r = await fetch('/api/v1/admin/' + path, { method: body === undefined ? 'GET' : 'POST', headers, body: body === undefined ? undefined : JSON.stringify(body), cache: 'no-store' });
    let d = {};
    try { d = await r.json(); } catch {}
    if (!r.ok) throw new Error(d.error || 'request_failed');
    return d;
  }

  function showConsole() {
    $('gate').hidden = true;
    $('console').hidden = false;
    $('logout').hidden = false;
    load(tab);
  }
  function showGate() {
    token = '';
    sessionStorage.removeItem('velora-owner');
    $('gate').hidden = false;
    $('console').hidden = true;
    $('logout').hidden = true;
  }

  $('lang').onclick = () => { lang = lang === 'en' ? 'ru' : 'en'; localStorage.setItem('velora-admin-lang', lang); applyLang(); };
  $('logout').onclick = () => showGate();
  $('gate-form').onsubmit = async e => {
    e.preventDefault();
    const code = $('code').value.trim().toUpperCase();
    $('gate-message').textContent = '';
    $('gate-message').classList.remove('error');
    try {
      const d = await api('session', { code });
      token = d.token;
      sessionStorage.setItem('velora-owner', token);
      $('code').value = '';
      showConsole();
    } catch (err) {
      $('gate-message').textContent = err.message === 'invalid_code' ? t('invalid_code') : t('load_failed');
      $('gate-message').classList.add('error');
    }
  };
  document.querySelectorAll('[data-tab]').forEach(b => b.onclick = () => {
    tab = b.dataset.tab;
    document.querySelectorAll('[data-tab]').forEach(x => x.classList.toggle('active', x === b));
    load(tab, true);
  });
  async function load(name, force) {
    if (!token) return;
    if (cache[name] && !force) { render(); return; }
    cache[name] = null;
    try {
      cache[name] = await api(name === 'queue' ? 'jobs' : name);
      render();
    } catch (err) {
      if (err.message === 'unauthorized' || err.message === 'forbidden') showGate();
      $('panel').innerHTML = `<p class="message error">${esc(t('load_failed'))}</p>`;
    }
  }
  document.querySelectorAll('[data-action]').forEach(b => b.onclick = async () => {
    const action = b.dataset.action;
    if (action === 'purge' && !confirm(t('confirm_purge'))) return;
    b.disabled = true;
    $('action-message').textContent = '…';
    $('action-message').classList.remove('error');
    try {
      await api('actions/' + action, {});
      $('action-message').textContent = t('ok');
      cache.overview = cache.queue = cache.schema = null;
      load(tab, true);
    } catch (err) {
      $('action-message').textContent = t('load_failed');
      $('action-message').classList.add('error');
    } finally { b.disabled = false; }
  });

  applyLang();
  if (token) showConsole();
})();
