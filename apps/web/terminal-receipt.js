'use strict';

(() => {
  const states = Object.freeze({
    captured: ['Оплачено', 'success'],
    declined: ['Отклонено', 'error'],
    failed: ['Не выполнено', 'error'],
    cancelled: ['Отменено', 'error'],
    expired: ['Срок истёк', 'error'],
    refunded: ['Возвращено', 'neutral'],
    authorized: ['Средства в резерве', 'neutral'],
    pending: ['Ожидает подтверждения', 'neutral'],
  });

  function node(tag, name, value) {
    const el = document.createElement(tag);
    if (name) el.className = name;
    if (value !== undefined) el.textContent = value;
    return el;
  }

  function scalar(value) {
    return typeof value === 'string' && /^\d{1,20}$/.test(value) ? value : null;
  }

  function currency(value) {
    if (typeof value !== 'string') return '';
    const normalized = value.replace(/^SIM:/, '');
    return /^[A-Z]{3}$/.test(normalized) ? normalized : '';
  }

  function formatted(value, payment, context) {
    if (scalar(value) === null) return '—';
    const unit = currency(payment?.currency) || currency(context.currency);
    if (!unit && typeof context.money === 'function') {
      try { return context.money(value); } catch { /* use built-in formatting */ }
    }
    const n = BigInt(value);
    return (n / 100n).toLocaleString('ru-RU') + ',' + String(n % 100n).padStart(2, '0')
      + (unit ? ' ' + unit : '');
  }

  function state(payment, context) {
    const known = payment && typeof payment.status === 'string' && Object.hasOwn(states, payment.status)
      ? states[payment.status] : null;
    const uncertain = context.uncertain === true || Boolean(payment && !known);
    if (uncertain) return {label: 'Результат не подтверждён', tone: 'neutral', uncertain};
    const [label, tone] = known || (context.offline
      ? ['Нет связи с сервером', 'error']
      : ['Операция не выполнена', 'error']);
    return {label, tone, uncertain};
  }

  function bankInfo(payment, context) {
    const bank = payment?.bank ?? context.bank;
    if (typeof bank === 'string') {
      const name = bank.trim();
      return {name, velora: /^velora(?:\s+bank)?$/i.test(name)};
    }
    if (!bank || typeof bank !== 'object') return {name:'',velora:false};
    const name = [bank.name, bank.label].find(v => typeof v === 'string' && v.trim())?.trim() || '';
    return {name, velora: bank.id === 'velora' || (!bank.id && /^velora(?:\s+bank)?$/i.test(name))};
  }

  function bankMark(bank) {
    if (!bank.name) return null;
    if (!bank.velora) {
      const initials = bank.name.split(/\s+/).slice(0, 2).map(s => Array.from(s)[0] || '').join('').toLocaleUpperCase('ru-RU');
      const mark = node('span', 'vpr-bank-initials', initials);
      mark.setAttribute('aria-hidden', 'true');
      return mark;
    }
    const ns = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(ns, 'svg');
    svg.setAttribute('viewBox', '0 0 160 148');
    svg.setAttribute('aria-hidden', 'true');
    svg.classList.add('vpr-bank-symbol');
    const path = document.createElementNS(ns, 'path');
    path.setAttribute('d', 'M6 4h35l39 91 39-91h35L96 144H64L6 4Z');
    path.setAttribute('fill', 'currentColor');
    svg.append(path);
    return svg;
  }

  function row(list, title, value, name = '') {
    const group = node('div', 'vpr-row' + (name ? ' ' + name : ''));
    group.append(node('dt', '', title), node('dd', '', value || '—'));
    list.append(group);
  }

  // Both the on-screen feed and the browser print projection use this exact paper.
  function buildPaper(payment, context = {}) {
    const {label, uncertain} = state(payment, context);
    const bank = bankInfo(payment, context);
    const paper = node('article', 'vpr-paper');
    paper.setAttribute('aria-label', uncertain ? 'Сведения о запросе' : 'Виртуальный чек');
    const header = node('header', 'vpr-paper-head');
    const mark = bankMark(bank);
    if (mark) header.append(mark);
    header.append(node('strong', 'vpr-bank-name', bank.name || 'Velora Pay'),
      node('p', 'vpr-paper-caption', uncertain ? 'Запись о попытке' : 'Виртуальный чек'));
    paper.append(header);
    const merchant = node('div', 'vpr-paper-merchant');
    if (context.merchant) merchant.append(node('p', 'vpr-merchant-name', context.merchant));
    if (context.terminal) merchant.append(node('p', 'vpr-terminal-name', context.terminal));
    if (merchant.children.length) paper.append(merchant);

    const list = node('dl', 'vpr-details');
    const authorization = payment?.card_authorization === true;
    const settled = authorization && ['captured','refunded'].includes(payment.status) && !uncertain;
    const captured = settled ? scalar(payment.captured_amount_minor) : null;
    const validCapture = captured && scalar(payment.amount_minor) && BigInt(captured)>0n && BigInt(captured)<=BigInt(payment.amount_minor);
    const serverAmount = settled ? validCapture ? captured : null : payment?.amount_minor;
    const amountLabel = uncertain || !payment ? 'Запрошено' : settled ? 'Списано'
      : authorization ? 'Максимальная сумма' : 'Сумма';
    row(list, 'Статус', label);
    row(list, amountLabel, formatted(settled ? serverAmount : serverAmount ?? context.amount_minor, payment, context), 'vpr-total');
    row(list, 'Комиссия', formatted(!uncertain ? payment?.fee_minor : undefined, payment, context));
    row(list, 'ID платежа', typeof payment?.id === 'string' ? payment.id : '');
    if (payment?.description) row(list, 'Назначение', payment.description);
    if (typeof payment?.changed_at === 'string') {
      const date = new Date(payment.changed_at);
      if (Number.isFinite(date.getTime())) row(list, 'Обновлено', date.toLocaleString('ru-RU'));
    }
    paper.append(list);
    const footer = node('footer', 'vpr-paper-footer');
    footer.append(node('p', '', uncertain ? 'НЕ ПОДТВЕРЖДЕНИЕ ОПЛАТЫ' : 'НЕ ФИСКАЛЬНЫЙ ЧЕК'),
      node('p', '', 'СИМУЛЯЦИЯ · НЕ НАСТОЯЩИЕ ДЕНЬГИ'));
    paper.append(footer);
    return paper;
  }

  function hide() {
    const mount = document.getElementById('pos-result');
    if (!mount) return;
    mount.hidden = true;
    mount.replaceChildren();
    delete mount.dataset.result;
  }

  function render(payment, context = {}) {
    const mount = document.getElementById('pos-result');
    if (!mount) return;
    const {label, tone, uncertain} = state(payment, context);
    mount.dataset.result = tone;
    const intro = node('header', 'vpr-intro');
    const title = node('h2', 'vpr-title', label);
    title.id = 'vpr-title';
    intro.append(title);
    const note = typeof context.message === 'string' ? context.message : '';
    if (uncertain) {
      intro.append(node('p', 'vpr-note', note || 'Проверьте статус операции перед новой попыткой.'));
    } else if (note) {
      intro.append(node('p', 'vpr-note', note));
    }

    const output = node('div', 'vpr-output');
    output.append(buildPaper(payment, context));
    const actions = node('div', 'vpr-actions');
    const close = node('button', 'vpr-close', 'Закрыть');
    close.type = 'button';
    close.addEventListener('click', () => {
      hide();
      if (typeof context.onClose === 'function') context.onClose();
    });
    actions.append(close);
    if (!uncertain && payment?.status === 'captured' && typeof context.onPrint === 'function') {
      const print = node('button', 'vpr-print', 'Распечатать');
      print.type = 'button';
      print.addEventListener('click', context.onPrint);
      actions.append(print);
    }
    mount.setAttribute('aria-labelledby', 'vpr-title');
    mount.replaceChildren(intro, output, actions);
    mount.hidden = false;
  }

  window.VeloraReceipt = Object.freeze({render, hide, buildPaper});
})();
