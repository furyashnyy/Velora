'use strict';

(() => {
  const panel = document.getElementById('pos-dev-tools');
  if (!panel || document.body.dataset.terminalDev !== 'true') return;

  const el = (tag, text, attrs = {}) => {
    const node = document.createElement(tag);
    if (text) node.textContent = text;
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    return node;
  };
  const button = (text, attrs = {}) => el('button', text, { type: 'button', ...attrs });
  const button2 = button('2', { 'aria-label': 'Клавиша 2 для теста ввода',
    'aria-describedby': 'pos-pad-hint' });
  const zone = el('div', null, { class: 'pos-pad-test' });
  zone.append(el('span', 'Тест клавиатуры'), button2,
    el('small', 'Нажмите «2» четыре раза, чтобы открыть рисовалку.', { id: 'pos-pad-hint' }));

  const pad = el('dialog', null, { class: 'pos-pad', 'aria-labelledby': 'pos-pad-title' });
  const head = el('header');
  const close = button('Закрыть');
  const clear = button('Очистить');
  const tools = el('div', null, { class: 'pos-pad-actions' });
  tools.append(clear, close);
  head.append(el('h2', 'Рисовалка', { id: 'pos-pad-title' }), tools);
  const canvas = el('canvas', 'В этом браузере рисование недоступно.', {
    width: '1200', height: '720', 'aria-label': 'Холст для рисования',
  });
  const ctx = canvas.getContext('2d');
  if (!ctx || typeof pad.showModal !== 'function') return;
  pad.append(head, canvas);
  document.body.append(pad);
  panel.append(zone);
  panel.hidden = false;

  let count = 0;
  let started = 0;
  const reset = () => { count = 0; started = 0; };
  function trigger() {
    if (panel.closest('[hidden]') || button2.disabled || pad.open) return;
    const now = performance.now();
    if (!count || now - started > 2400) { count = 0; started = now; }
    if (++count < 4) return;
    reset();
    pad.showModal();
    close.focus();
  }
  button2.addEventListener('click', trigger);
  button2.addEventListener('keydown', (event) => {
    if (event.key !== '2' || document.activeElement !== button2 || event.repeat ||
        event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    trigger();
  });
  button2.addEventListener('blur', reset);

  let pointer = null;
  let previous = null;
  let cursor = null;
  const point = (event) => {
    const box = canvas.getBoundingClientRect();
    return {
      x: (event.clientX - box.left) * canvas.width / box.width,
      y: (event.clientY - box.top) * canvas.height / box.height,
    };
  };
  ctx.strokeStyle = ctx.fillStyle = '#181818';
  ctx.lineWidth = 5;
  ctx.lineJoin = ctx.lineCap = 'round';
  function draw(event) {
    const next = point(event);
    const middle = { x: (previous.x + next.x) / 2, y: (previous.y + next.y) / 2 };
    ctx.beginPath();
    ctx.moveTo(cursor.x, cursor.y);
    ctx.quadraticCurveTo(previous.x, previous.y, middle.x, middle.y);
    ctx.stroke();
    previous = next;
    cursor = middle;
  }
  function stop(event) {
    if (pointer !== event.pointerId) return;
    if (event.type === 'pointerup') {
      draw(event);
      ctx.beginPath();
      ctx.moveTo(cursor.x, cursor.y);
      ctx.lineTo(previous.x, previous.y);
      ctx.stroke();
    }
    pointer = previous = cursor = null;
  }
  canvas.addEventListener('pointerdown', (event) => {
    if (pointer !== null || event.button !== 0) return;
    pointer = event.pointerId;
    canvas.setPointerCapture(pointer);
    previous = cursor = point(event);
    ctx.beginPath();
    ctx.arc(previous.x, previous.y, ctx.lineWidth / 2, 0, Math.PI * 2);
    ctx.fill();
  });
  canvas.addEventListener('pointermove', (event) => {
    if (pointer !== event.pointerId) return;
    const samples = event.getCoalescedEvents?.();
    for (const sample of samples?.length ? samples : [event]) draw(sample);
  });
  for (const type of ['pointerup', 'pointercancel', 'lostpointercapture']) canvas.addEventListener(type, stop);
  const erase = () => ctx.clearRect(0, 0, canvas.width, canvas.height);
  clear.addEventListener('click', erase);
  close.addEventListener('click', () => pad.close());
  pad.addEventListener('close', () => {
    if (pointer !== null && canvas.hasPointerCapture(pointer)) canvas.releasePointerCapture(pointer);
    pointer = previous = cursor = null;
    erase();
    reset();
    if (!panel.closest('[hidden]') && !button2.disabled) button2.focus();
  });
})();
