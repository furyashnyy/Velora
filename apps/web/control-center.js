"use strict";

const $ = (id) => document.getElementById(id);
const api = "/api/v1/control";
const number = new Intl.NumberFormat("ru-RU", {maximumFractionDigits: 20});
const groups = new Map([
  ["overview", "Обзор"], ["participants", "Участники"], ["payments", "Платежи"],
  ["economy", "Экономика"], ["operations", "Эксплуатация"], ["governance", "Управление"]
]);
const paths = {
  overview: "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
  participants: "M15 20H2v-2a5 5 0 0 1 5-5h3a5 5 0 0 1 5 5z M12 7a3.5 3.5 0 1 1-7 0 3.5 3.5 0 0 1 7 0 M16 4a3.5 3.5 0 0 1 0 7 M18 14a5 5 0 0 1 4 5",
  payments: "M3 7h17m-4-4 4 4-4 4 M21 17H4m4-4-4 4 4 4",
  economy: "M3 20h18 M5 16v-4 M11 16V8 M17 16V4",
  operations: "M2 12h5l3-8 4 16 3-8h5",
  governance: "M12 2l8 3v6c0 5-4 8-8 11-4-3-8-6-8-11V5z M8 11l3 3 5-6",
  folder: "M3 5h7l2 3h9v11H3z", right: "m9 5 7 7-7 7", left: "m15 5-7 7 7 7",
  arrow: "M4 12h15m-6-6 6 6-6 6", close: "m6 6 12 12 M18 6 6 18",
  search: "M16 10a6 6 0 1 1-12 0 6 6 0 0 1 12 0 M15 15l6 6",
  menu: "M3 6h18 M3 12h18 M3 18h18", refresh: "M20 10a8 8 0 1 0 0 6 M20 4v6h-6"
};
function node(tag, cls, text) {
  const el = document.createElement(tag);
  if (cls) el.className = cls;
  if (text !== undefined) el.textContent = text;
  return el;
}
function icon(name, cls = "") {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", "icon " + cls);
  const path = document.createElementNS(svg.namespaceURI, "path");
  path.setAttribute("d", paths[name] || paths.folder);
  svg.append(path);
  return svg;
}
function button(label, cls, click, glyph) {
  const el = node("button", cls, label);
  el.type = "button";
  if (glyph) el.prepend(icon(glyph));
  if (click) el.addEventListener("click", click);
  return el;
}
function iconButton(label, glyph, click) {
  const el = button("", "icon-button", click, glyph);
  el.setAttribute("aria-label", label);
  el.title = label;
  return el;
}
function stateBox(title, message, action, callback) {
  const box = node("div", "state");
  box.setAttribute("role", "status");
  box.append(node("h3", "", title));
  if (message) box.append(node("p", "", message));
  if (action) box.append(button(action, "button", callback));
  return box;
}
function value(data) {
  if (data == null || data === "") return "—";
  if (typeof data === "boolean") return data ? "Да" : "Нет";
  if (typeof data === "number") return number.format(data);
  return typeof data === "object" ? JSON.stringify(data, null, 2) : String(data);
}
const isObject = (x) => !!x && typeof x === "object" && !Array.isArray(x);
const keyOf = (s) => String(s ?? "").trim().toLowerCase();
const validId = (s) => (typeof s === "string" && s.length > 0 && s !== "." && s !== "..") || Number.isFinite(s);
const endpoint = (...parts) => "/resources/" + parts.map((part) => {
  if (!validId(part)) throw Error("Недопустимый идентификатор записи.");
  return encodeURIComponent(String(part));
}).join("/");
const isOverview = (s) => s && ([s.id,s.label].some(x => ["overview","обзор"].includes(keyOf(x))));
function groupName(raw) {
  const key = keyOf(raw);
  const alias = {control: "governance", ops: "operations", management: "governance", administration: "governance", entities: "participants"};
  return groups.get(key) || groups.get(alias[key]) || [...groups.values()].find(x => keyOf(x) === key) || String(raw || "Разделы");
}
function groupIcon(label) {
  return [...groups].find(([,v]) => v === label)?.[0] || "folder";
}
function allowed(s) {
  if (!isObject(s) || !validId(s.id) || !s.label || !Array.isArray(s.columns)) return false;
  return ![s.id,s.label,s.group].some(x => /(?:^|[^a-z])(kyc|aml|ledger)(?:$|[^a-z])|кассовое по|кассовое программное обеспечение|cash.register.software/i.test(String(x)));
}
const selected = new Set();
let actionTarget = null;
const state = {sections: [], overview: null, units: {}, attention: null, status: "", csrf: "", current: null, q: "", sort: "", page: 1, recordId: null};
const requests = new Map();
const expanded = new Set();
let listTimer, searchTimer, selectAfterAccess, detailData, sending = false;
function cancel(slot) {
  requests.get(slot)?.abort();
  requests.delete(slot);
}
function cancelReads() {
  clearTimeout(listTimer);
  clearTimeout(searchTimer);
  for (const slot of [...requests.keys()]) cancel(slot);
}
class ApiError extends Error {
  constructor(status, body) {
    super(typeof body?.message === "string" ? body.message : "");
    this.status = status;
    this.code = body?.error?.code || body?.code || body?.error || body?.detail?.code;
  }
}
async function request(path, options = {}) {
  const response = await fetch(api + path, {credentials: "same-origin", cache: "no-store", ...options});
  const text = await response.text();
  let data;
  if (text) {
    try { data = JSON.parse(text); }
    catch { if (response.ok) throw Error("Сервер вернул нечитаемый ответ."); }
  }
  if (!response.ok) throw new ApiError(response.status, data);
  return data;
}
async function read(slot, path, done, failed) {
  cancel(slot);
  const controller = new AbortController();
  requests.set(slot, controller);
  try {
    const data = await request(path, {signal: controller.signal});
    if (!controller.signal.aborted) done(data);
  } catch (error) {
    if (!controller.signal.aborted) failed(error);
  } finally {
    if (requests.get(slot) === controller) requests.delete(slot);
  }
}
function errorText(error) {
  const expenseError = {independent_approval_required:"Инициатор не может подтвердить свою заявку.",
    operating_account_ineligible:"Счёт недоступен для этой операции. Для расхода нужен пополненный бюджет банка и валюты получателя; получатель не может проводить свою выплату.",
    duplicate_expense_reference:"Документ с таким номером уже зарегистрирован для этого счёта.",
    expense_already_decided:"По этой заявке уже принято решение.",invalid_document_reference:"Введите номер документа латиницей: до 64 знаков.",
    insufficient_funds:"Недостаточно доступных средств для операции.",
    installment_policy_changed:"Настройки распределения уже изменились. Откройте тариф заново.",
    installment_refund_exceeds_available:"Эта сумма превышает доступный остаток возврата по взносу.",
    insufficient_installment_funds:"Недостаточно средств именно по этому взносу. Возврат не проведён."};
  if (Object.hasOwn(expenseError,error.code)) return expenseError[error.code];
  if (error.status === 403) return "Для этого запроса недостаточно прав.";
  if (error.status === 404) return "Запись или раздел больше недоступны.";
  if (error.status === 429) return "Слишком много запросов. Попробуйте немного позже.";
  if (error.status) return "Запрос завершился с ошибкой HTTP " + error.status + ".";
  if (error instanceof TypeError) return "Проверьте соединение и повторите запрос.";
  return error.message || "Сервер вернул неожиданный ответ.";
}
const stepRequired = (e) => e.status === 403 && e.code === "control_step_up_required";
function denied(error) {
  if (!stepRequired(error) && error.status !== 401) return false;
  selectAfterAccess = state.current?.id;
  clearConsole();
  if (stepRequired(error)) {
    $("content").replaceChildren(stateBox("Требуется подтверждение доступа", "Подтвердите личность для продолжения работы.", "Подтвердить доступ", openAccess));
    openAccess();
  } else {
    const box = stateBox("Требуется вход", "Войдите в веб-банк и снова откройте консоль.");
    const link = node("a", "button primary", "Войти в банк");
    link.href = "/bank";
    box.append(link);
    $("content").replaceChildren(box);
  }
  return true;
}
function failure(target, error, retry) {
  if (!denied(error)) target.replaceChildren(stateBox(error.status === 403 ? "Недостаточно прав" : "Не удалось загрузить данные", errorText(error), "Повторить", retry));
}
function openAccess() {
  $("access-form").reset();
  $("access-error").textContent = "";
  if (!$("access").open) $("access").showModal();
}
function closeNav() {
  if ($("nav-dialog").open) $("nav-dialog").close();
  $("rail-host").append($("rail"));
}
function closeDetail() {
  cancel("detail");
  if ($("drawer").open) $("drawer").close();
  state.recordId = null;
  detailData = null;
  actionTarget = null;
  $("detail").replaceChildren();
  $("detail-id").textContent = "";
}
function closeSearch() {
  clearTimeout(searchTimer);
  cancel("search");
  if ($("search-dialog").open) $("search-dialog").close();
  $("global-input").value = "";
  $("search-results").replaceChildren();
}
function clearConsole() {
  cancelReads();
  closeNav();
  closeDetail();
  closeSearch();
  if ($("access").open) $("access").close();
  $("access-form").reset();
  Object.assign(state, {sections: [], overview: null, current: null, csrf: "", q: "", sort: "", page: 1});
  state.attention = null;
  state.units = {};
  selected.clear();
  expanded.clear();
  $("nav").replaceChildren();
  $("notice").textContent = "";
  $("actor").hidden = $("refresh").hidden = $("global-open").hidden = true;
  $("actor-name").textContent = $("initials").textContent = "";
  heading("Консоль управления", "Управление");
  $("content").setAttribute("aria-busy", "false");
}
function heading(title, crumb) {
  $("title").textContent = title;
  $("breadcrumb").textContent = crumb;
  document.title = title + " · Velora";
}
function currentGroups() {
  const result = new Map();
  for (const section of state.sections.filter(s => !isOverview(s))) {
    const label = groupName(section.group);
    if (!result.has(label)) result.set(label, []);
    result.get(label).push(section);
  }
  const order = [...groups.values(), ...result.keys()];
  return [...new Set(order)].filter(key => result.has(key)).map(key => [key, result.get(key)]);
}
function canOverview() { return state.attention !== null || state.overview !== null || state.sections.some(isOverview); }
function nav() {
  const menu = $("nav");
  menu.replaceChildren();
  if (canOverview()) {
    const home = button("Обзор", "nav-toggle", () => selectSection(null), "overview");
    if (!state.current) home.setAttribute("aria-current", "page");
    menu.append(home);
  }
  for (const [label, sections] of currentGroups()) {
    const group = node("div","nav-group");
    const items = node("div","nav-items");
    const toggle = button(label,"nav-toggle", () => {
      if (expanded.has(label)) expanded.delete(label); else expanded.add(label);
      items.hidden = !expanded.has(label);
      toggle.setAttribute("aria-expanded", String(!items.hidden));
    }, groupIcon(label));
    toggle.append(icon("right","chev"));
    items.hidden = !expanded.has(label);
    toggle.setAttribute("aria-expanded", String(!items.hidden));
    for (const section of sections) {
      const item = button(section.label, "nav-item", () => selectSection(section));
      if (section === state.current) item.setAttribute("aria-current", "page");
      items.append(item);
    }
    group.append(toggle, items);
    menu.append(group);
  }
}
function bootstrap(preferred = null) {
  clearConsole();
  $("content").setAttribute("aria-busy", "true");
  $("content").replaceChildren(stateBox("Загрузка консоли…"));
  return read("bootstrap","/bootstrap", data => {
    if (!Array.isArray(data?.sections) || !isObject(data.actor)) throw Error("Некорректное описание консоли.");
    state.sections = data.sections.filter(allowed);
    state.units = isObject(data.currency_units) ? data.currency_units : {};
    state.attention = Array.isArray(data.attention) ? data.attention : null;
    state.overview = Array.isArray(data.overview) ? data.overview : null;
    state.csrf = typeof data.csrf === "string" ? data.csrf : "";
    const actor = String(data.actor.label || "").trim();
    $("actor-name").textContent = actor;
    $("initials").textContent = actor.split(/\s+/).slice(0,2).map(x => x[0]).join("").toUpperCase();
    $("actor").hidden = !actor;
    $("actor").title = actor;
    $("global-open").hidden = !state.sections.some(s => !isOverview(s));
    const target = state.sections.find(s => s.id === preferred) || (!canOverview() ? state.sections[0] : null);
    selectSection(target);
  }, error => {
    $("content").setAttribute("aria-busy", "false");
    failure($("content"), error, () => bootstrap(preferred));
  });
}
function selectSection(section, query = "") {
  closeNav();
  closeDetail();
  cancel("list");
  clearTimeout(listTimer);
  state.current = isOverview(section) ? null : section || null;
  Object.assign(state, {q: query, sort: "", status: "", page: 1});
  selected.clear();
  $("content").setAttribute("aria-busy", "false");
  $("notice").textContent = "";
  $("refresh").hidden = false;
  $("main").focus({preventScroll:true});
  if (state.current) expanded.add(groupName(section.group));
  nav();
  if (state.current) {
    heading(section.label, groupName(section.group));
    listView();
  } else {
    heading(canOverview() ? "Обзор" : "Консоль управления", canOverview() ? "Обзор" : "Управление");
    overview();
  }
}
function overview() {
  const content = $("content");
  content.replaceChildren();
  if (state.overview?.length) {
    const metrics = node("dl","metrics");
    for (const item of state.overview) {
      if (!isObject(item) || !item.label || !Object.hasOwn(item,"value")) continue;
      const metric = node("div","metric");
      const label = node("dt","",item.label);
      const amount = node("dd");
      amount.append(item.unit === "minor" ? moneyValue(item.value,item.currency) : value(item.value));
      metric.append(label, amount);
      const hint = [item.unit === "minor" ? "" : item.currency,item.hint].filter(Boolean).join(" · ");
      if (hint) metric.append(node("dd","metric-unit",hint));
      metrics.append(metric);
    }
    content.append(metrics);
  } else if (canOverview()) {
    content.append(stateBox("Показатели отсутствуют", "Сервер пока не передал показатели обзора."));
  }
  if (state.attention !== null) {
    const queue = node("section","panel attention");
    const header = node("div","panel-bar");
    header.append(node("h2","","Требуют внимания"));
    queue.append(header);
    let visible = 0;
    for (const item of state.attention.slice(0,6)) {
      const section = state.sections.find(s => s.id === item?.section && !isOverview(s));
      if (!section || !validId(item.id)) continue;
      const row = button("","queue-row",() => { selectSection(section); openDetail(item.id); });
      const name = node("span","queue-name");
      name.append(node("strong","",item.label || String(item.id)),node("small","",section.label));
      row.append(name,cellValue("status",item.status),cellValue("created_at",item.created_at),icon("right","chev"));
      queue.append(row);
      visible++;
    }
    if (!visible) queue.append(stateBox("Нет записей, требующих внимания"));
    content.append(queue);
  }
  const entries = currentGroups();
  if (!entries.length) {
    content.append(stateBox("Нет доступных разделов", "Для этой учётной записи разделы не назначены."));
    return;
  }
  const shortcuts = node("details","shortcuts");
  shortcuts.open = state.attention === null;
  shortcuts.append(node("summary","","Рабочие разделы"));
  const directory = node("div","directory");
  for (const [label, sections] of entries) {
    const card = node("article","panel");
    const title = node("h3","",label);
    title.prepend(icon(groupIcon(label)));
    card.append(title);
    for (const s of sections) card.append(button(s.label,"",() => selectSection(s)));
    directory.append(card);
  }
  shortcuts.append(directory);
  content.append(shortcuts);
}

function columns(section) {
  const list = section.columns.filter(c => isObject(c) && typeof c.key === "string" && c.key && c.label);
  return list.length ? list : [{key: "id", label: "ID"}];
}
function setSort(sort) {
  state.sort = sort;
  state.page = 1;
  loadList();
}
function listView() {
  const panel = node("section","panel");
  const bar = node("div","panel-bar");
  const title = node("div","panel-title");
  title.append(node("h2","","Записи"));
  const count = node("span","count");
  count.id = "list-count";
  title.append(count);
  const search = node("label","search");
  search.append(icon("search"), node("span","sr-only","Поиск по разделу"));
  const input = node("input");
  input.type = "search";
  input.id = "section-query";
  input.placeholder = matchMedia("(max-width: 600px)").matches ? "Поиск" : "Поиск по разделу";
  input.value = state.q;
  function applyQuery() {
    clearTimeout(listTimer);
    state.page = 1;
    loadList();
  }
  input.addEventListener("input", () => {
    cancel("list");
    state.q = input.value.trim();
    clearTimeout(listTimer);
    listTimer = setTimeout(applyQuery, 240);
  });
  input.addEventListener("keydown", e => { if (e.key === "Enter") applyQuery(); });
  search.append(input);
  const sorter = node("select","mobile-sort");
  sorter.id = "sorter";
  sorter.setAttribute("aria-label","Сортировка записей");
  sorter.add(new Option("Сортировка",""));
  for (const c of columns(state.current)) {
    sorter.add(new Option(c.label + " ↑",c.key));
    sorter.add(new Option(c.label + " ↓","-" + c.key));
  }
  sorter.addEventListener("change",() => setSort(sorter.value));
  bar.append(title,search,sorter);
  const body = node("div");
  body.id = "list-body";
  const tools = node("div","list-tools");
  for (const action of actionsOf(state.current.actions)) {
    tools.append(button(action.label, "button primary", () => startAction(action, {kind:"create"})));
  }
  if (reportExport(state.current)) tools.append(button("Скачать CSV","button",downloadReport));
  const statusFilter = state.current.filters?.find?.(f => f?.key === "status" && Array.isArray(f.options));
  if (statusFilter) {
    const label = node("label","filter",statusFilter.label || "Статус");
    const select = node("select");
    select.setAttribute("aria-label",statusFilter.label || "Статус");
    select.add(new Option("Все",""));
    addOptions(select,statusFilter.options);
    select.onchange = () => { state.status = select.value; state.page = 1; loadList(); };
    label.append(select);
    tools.append(label);
  }
  const bulk = node("div","bulk-tools");
  bulk.id = "bulk-tools";
  if (tools.childElementCount) panel.append(tools);
  panel.append(bar,bulk,body);
  $("content").replaceChildren(panel);
  loadList();
}
function validList(data) {
  return Array.isArray(data?.rows) && data.rows.every(r => isObject(r) && validId(r.id))
    && Number.isInteger(data.total) && data.total >= 0 && Number.isInteger(data.page) && data.page > 0
    && Number.isInteger(data.page_size) && data.page_size > 0;
}
function loadList() {
  clearTimeout(listTimer);
  const body = $("list-body");
  const section = state.current;
  if (!section || !body) return;
  selected.clear();
  updateSelection();
  $("sorter").value = state.sort;
  $("list-count").textContent = "";
  body.setAttribute("aria-busy","true");
  body.replaceChildren(stateBox("Загрузка записей…"));
  const query = new URLSearchParams({q: state.q, page: String(state.page), sort: state.sort});
  if (state.status) query.set("status",state.status);
  return read("list", endpoint(section.id) + "?" + query, data => {
    if (!validList(data)) throw Error("Сервер вернул некорректный реестр.");
    const pages = Math.max(1, Math.ceil(data.total / data.page_size));
    if (data.page > pages && state.page !== pages) {
      state.page = pages;
      loadList();
      return;
    }
    body.setAttribute("aria-busy","false");
    state.page = data.page;
    $("list-count").textContent = number.format(data.total);
    body.replaceChildren();
    // Display the calculation scope even before the first expense is paid.
    if (section.id === "reports" && typeof data.coverage === "string" && data.coverage.trim()) {
      body.append(node("p","meta report-coverage",data.coverage));
    }
    if (data.rows.length) {
      body.append(makeTable(section,columns(section),data.rows,true,id => openDetail(id)));
    } else {
      const empty = state.q ? stateBox("Совпадений нет","Попробуйте другой запрос.", "Сбросить поиск", () => selectSection(section))
        : stateBox("Записей пока нет","Когда записи появятся, они будут видны здесь.");
      body.append(empty);
    }
    const pager = node("div","pager");
    const start = (data.page - 1) * data.page_size;
    const range = data.rows.length ? number.format(start+1) + "–" + number.format(start+data.rows.length) : "0";
    pager.append(node("span","",range + " из " + number.format(data.total)));
    const controls = node("div","pager-controls");
    const move = delta => { state.page += delta; loadList(); };
    const prev = iconButton("Предыдущая страница","left",() => move(-1));
    const next = iconButton("Следующая страница","right",() => move(1));
    prev.disabled = data.page <= 1;
    next.disabled = data.page >= pages;
    controls.append(prev,node("span","","Стр. " + data.page + " / " + pages),next);
    pager.append(controls);
    body.append(pager);
  },error => {
    body.setAttribute("aria-busy","false");
    failure(body,error,loadList);
  });
}
const statuses = new Map(Object.entries({
  authorized:["Авторизован","wait"], captured:["Списано","good"], declined:["Отклонено","bad"],
  active:["Активен","good"], frozen:["Заморожен","wait"], suspended:["Приостановлен","bad"],
  paid:["Оплачено","good"], settled:["Рассчитано","good"], success:["Успешно","good"],
  completed:["Завершено","good"], succeeded:["Успешно","good"], pending:["Ожидает","wait"],
  processing:["В обработке","wait"], queued:["В очереди","wait"], failed:["Ошибка","bad"],
  blocked:["Заблокировано","bad"], cancelled:["Отменено","bad"], refunded:["Возвращено","good"],
  open:["Открыто","wait"], investigating:["Расследуется","wait"], resolved:["Решено","good"],
  closed:["Закрыто",""], retry:["Повтор","wait"], critical:["Критический","bad"],
  major:["Серьёзный","bad"], minor:["Незначительный","wait"]
}));
const dateTime = new Intl.DateTimeFormat("ru-RU",{day:"2-digit",month:"2-digit",year:"numeric",hour:"2-digit",minute:"2-digit"});
function moneyValue(data, currency) {
  if (data == null || data === "") return node("span","","—");
  if (typeof data === "number" && !Number.isSafeInteger(data)) return node("span","","Требуется точная сумма");
  const raw = String(data);
  const code = typeof currency === "string" ? currency : "";
  const decimals = Object.hasOwn(state.units,code) ? state.units[code] : null;
  const exact = raw + " мин. ед." + (code ? " " + code : "");
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 30 || !/^-?\d+$/.test(raw)) {
    const amount = node("span","money",raw);
    amount.append(node("span","denomination"," мин. ед." + (code ? " " + code : "")));
    return amount;
  }
  const negative = raw.startsWith("-");
  const digits = raw.replace(/^-/,"").padStart(decimals + 1,"0");
  const whole = (decimals ? digits.slice(0,-decimals) : digits).replace(/^0+(?=\d)/,"");
  const grouped = whole.replace(/\B(?=(\d{3})+(?!\d))/g,"\u202f");
  const fraction = decimals ? "," + digits.slice(-decimals) : "";
  const amount = node("span","money",(negative ? "−" : "") + grouped + fraction);
  amount.append(node("span","denomination"," " + code));
  amount.title = exact;
  return amount;
}
function columnLabel(c) {
  return /_minor$/.test(c.key) ? String(c.label).replace(/,\s*мин\.\s*ед\.?$/i,"") : c.label;
}
function cellValue(key, data, currency) {
  if (state.current?.id === "platform-expenses" && ["kind","category","status"].includes(key)) {
    const words = {fund:"Взнос в бюджет",expense:"Оплата расхода",funding:"Финансирование",services:"Услуги",
      infrastructure:"Инфраструктура",support:"Поддержка",other:"Прочее",rejected:"Отклонено",settled:"Проведено",pending:"Ожидает решения"};
    if (Object.hasOwn(words,data)) return node("span",key === "status" ? "pill" : "",words[data]);
  }
  if (/_minor$/.test(key)) return moneyValue(data,currency);
  if (["created_at","updated_at","expires_at"].includes(key) && /^-?\d{1,11}$/.test(String(data))) {
    const date = new Date(Number(data) * 1000);
    if (Number.isFinite(date.valueOf())) {
      const el = node("time","",dateTime.format(date));
      el.dateTime = date.toISOString();
      return el;
    }
  }
  if (/^(status|state|статус)$/i.test(key) && typeof data === "string") {
    const s = keyOf(data);
    const [label,color] = statuses.get(s) || [data,""];
    return node("span","pill " + color,label);
  }
  if ((key === "id" || key.endsWith("_id")) && data != null) return node("span","mono",String(data));
  return node("span","",value(data));
}
function makeTable(section, cols, rows, sortable, onOpen) {
  const wrap = node("div","table-scroll");
  const table = node("table");
  table.setAttribute("aria-label",section.label);
  const head = table.createTHead().insertRow();
  for (const c of cols) {
    const th = node("th");
    th.scope = "col";
    if (sortable) {
      const direction = state.sort === c.key ? "ascending" : state.sort === "-" + c.key ? "descending" : "none";
      th.setAttribute("aria-sort",direction);
      const control = button(columnLabel(c),"",() => setSort(direction === "ascending" ? "-" + c.key : c.key));
      const arrows = node("span","sort-symbol",direction === "ascending" ? "↑" : direction === "descending" ? "↓" : "↕");
      arrows.setAttribute("aria-hidden","true");
      control.append(arrows);
      th.append(control);
    } else th.textContent = columnLabel(c);
    head.append(th);
  }
  const bulk = sortable && actionsOf(section.bulk_actions).length > 0;
  if (bulk) {
    const selectAll = node("input");
    selectAll.type = "checkbox";
    selectAll.id = "select-page";
    selectAll.setAttribute("aria-label","Выбрать страницу");
    selectAll.onchange = () => {
      for (const row of rows) {
        if (selectAll.checked) selected.add(row.id); else selected.delete(row.id);
      }
      body.querySelectorAll(".row-check").forEach(c => { c.checked = selectAll.checked; });
      updateSelection();
    };
    const th = node("th","check-cell");
    th.append(selectAll);
    head.append(th);
  }
  head.append(node("th"));
  const body = table.createTBody();
  for (const row of rows) {
    const tr = body.insertRow();
    for (const [i,c] of cols.entries()) {
      const td = tr.insertCell();
      const label = node("span","cell-label",columnLabel(c));
      label.setAttribute("aria-hidden","true");
      const content = cellValue(c.key,row[c.key],row.currency);
      td.append(label);
      if (i === 0) {
        const open = button("","row-open",() => onOpen(row.id));
        open.setAttribute("aria-label","Открыть запись " + row.id);
        open.append(content);
        td.append(open);
      } else td.append(content);
      if (/_minor$/.test(c.key)) td.classList.add("numeric");
    }
    if (bulk) {
      const cell = tr.insertCell();
      cell.className = "check-cell";
      const check = node("input","row-check");
      check.type = "checkbox";
      check.setAttribute("aria-label","Выбрать " + row.id);
      check.onchange = () => {
        if (check.checked) selected.add(row.id); else selected.delete(row.id);
        updateSelection();
      };
      cell.append(check);
    }
    const arrow = tr.insertCell();
    arrow.className = "arrow-cell";
    arrow.append(icon("arrow"));
    tr.addEventListener("click",e => {
      if (!e.target.closest("button,input,.check-cell") && !window.getSelection()?.toString()) onOpen(row.id);
    });
  }
  wrap.append(table);
  return wrap;
}
function actionsOf(raw) {
  return Array.isArray(raw) ? raw.filter(a => isObject(a) && validId(a.id) && a.label) : [];
}
function addOptions(input, options) {
  for (const option of options) {
    if (typeof option === "string") input.add(new Option(option,option));
    else if (isObject(option) && option.value != null) input.add(new Option(option.label || String(option.value),String(option.value)));
  }
}
function reportExport(section) {
  if (section.id !== "reports" || typeof section.export_url !== "string") return false;
  const path = api + "/resources/reports/export";
  return section.export_url === path || section.export_url === location.origin + path;
}
async function downloadReport() {
  const section = state.current;
  if (!reportExport(section)) return;
  try {
    const response = await fetch(api + "/resources/reports/export",{credentials:"same-origin",cache:"no-store",redirect:"error"});
    if (!response.ok) throw new ApiError(response.status,await response.json().catch(() => null));
    const blob = await response.blob();
    const url = URL.createObjectURL(blob);
    const link = node("a");
    link.href = url;
    link.download = "velora-reports.csv";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url),1000);
  } catch (error) {
    if (section === state.current && !denied(error)) $("notice").textContent = errorText(error);
  }
}
function updateSelection() {
  const bar = $("bulk-tools");
  if (!bar) return;
  bar.replaceChildren();
  const all = $("select-page");
  if (all) {
    const total = $("list-body").querySelectorAll(".row-check").length;
    all.checked = total > 0 && selected.size === total;
    all.indeterminate = selected.size > 0 && selected.size < total;
  }
  if (!selected.size) return;
  bar.append(node("span","","Выбрано записей: " + selected.size));
  for (const a of actionsOf(state.current.bulk_actions)) {
    bar.append(button(a.label,"button",() => startAction(a,{kind:"bulk",ids:[...selected]})));
  }
}
function startAction(action,target) {
  actionTarget = target;
  $("detail-section").textContent = state.current.label;
  $("detail-title").textContent = target.kind === "bulk" ? "Групповое действие" : "Новая запись";
  $("drawer").showModal();
  editAction(action);
}
function openDetail(id) {
  if (sending || !validId(id) || !state.current) return;
  const section = state.current;
  state.recordId = id;
  actionTarget = {kind:"record",id};
  detailData = null;
  $("detail-section").textContent = section.label;
  $("detail-title").textContent = ["processing","fast-pay"].includes(section.id) ? "Карточка платежа"
    : section.id === "transactions" ? "Карточка транзакции" : "Карточка записи";
  $("detail-id").textContent = String(id);
  $("detail").replaceChildren(stateBox("Загрузка карточки…"));
  if (!$("drawer").open) $("drawer").showModal();
  $("detail-title").focus();
  read("detail",endpoint(section.id,id), data => {
    if (!isObject(data?.record) || (data.record.id != null && String(data.record.id) !== String(id))) throw Error("Сервер вернул некорректную карточку.");
    detailData = data;
    showDetail();
  },error => failure($("detail"),error,() => openDetail(id)));
}
function namedValues(entries) {
  const dl = node("dl","fields");
  for (const [label,content] of entries) {
    const row = node("div");
    row.append(node("dt","detail-key",label));
    const dd = node("dd");
    dd.append(content);
    row.append(dd);
    dl.append(row);
  }
  return dl;
}
const detailLabels = new Map(Object.entries({
  id:"Идентификатор", name:"Название", description:"Описание", currency:"Валюта", notes:"Примечания",
  status:"Статус", state:"Состояние", severity:"Серьёзность", reason:"Основание", actor:"Автор",
  merchant:"Мерчант", terminal:"Терминал", payment_method:"Способ оплаты", operation_reference:"Идентификатор операции",
  amount_minor:"Сумма", captured_minor:"Списано", captured_amount_minor:"Списано", fee_minor:"Комиссия",
  returned_minor:"Возвращено", returned_amount_minor:"Возвращено", merchant_net_minor:"К получению мерчантом",
  balance_minor:"Баланс", reserve_minor:"Резерв", capital_minor:"Капитал", liability_minor:"Обязательства",
  created_at:"Создано", changed_at:"Изменено", updated_at:"Обновлено", expires_at:"Действует до",
  hold_expires_at:"Резерв действует до", started_at:"Начало", finished_at:"Завершение", revoked_at:"Отозвано",
  issued_at:"Выпущено", locked_at:"Заблокировано", decided_at:"Решение принято", settled_at:"Дата расчёта",
  version:"Версия", expected_version:"Ожидаемая версия", accounts:"Счета", bank:"Банк", cards:"Карты",
  amounts:"Суммы", audit:"Аудит", events:"История событий", action:"Действие", event:"Событие",
  type:"Тип", kind:"Вид", before:"До изменения", after:"После изменения", from_state:"Исходное состояние",
  to_state:"Новое состояние", details:"Подробности", metadata:"Дополнительные сведения",
  username:"Логин", owners:"Владельцы", licenses:"Лицензии", web_sessions:"Веб-сессии", mini_sessions:"Сессии Mini App",
  actor_id:"Идентификатор автора", operation_id:"Идентификатор операции", payment_id:"Идентификатор платежа",
  user_id:"Идентификатор пользователя", account_id:"Идентификатор счёта", card_id:"Идентификатор карты",
  reference:"Номер документа",category:"Статья",proposer:"Инициатор",reviewer:"Проверил",settlement_id:"Проведённая операция",
  outcome_reason:"Основание решения",decided_at:"Решение принято",budget_balance_minor:"Текущий остаток бюджета",
  restricted_fee_change_minor:"Изменение защищённых долей",subscription_income_minor:"Доход от подписок",
  subscription_gross_minor:"Получено по подпискам",subscription_refunds_minor:"Возвраты подписок",
  subscription_allocated_minor:"Выделено в операционный фонд",
  subscription_allocations_recouped_minor:"Возвраты из доли фонда",
  installment_split:"Распределение будущих взносов",charges:"Взносы",refunded_minor:"Возвращено",
  refundable_minor:"Осталось вернуть не более",allocation:"Распределение взноса",refunds:"Возвраты",
  operations_bps:"Доля операционного фонда",platform_bps:"Доля платформы",
  operations_minor:"Распределено в операционный фонд",platform_minor:"Распределено платформе",
  operations_remaining_minor:"Остаток доли фонда",platform_remaining_minor:"Остаток доли платформы",
  paid_from:"Начало оплаченного периода",paid_until:"Конец оплаченного периода",source:"Кем проведён взнос",
  operating_expense_minor:"Проведённые расходы",tracked_result_minor:"Результат по учтённым операциям",
  issuer:"Эмитент", issuers:"Эмитенты", reserve_positions:"Резервные позиции", changes:"Изменения"
}));
const eventNames = new Map(Object.entries({
  authorize:"Авторизация", capture:"Списание", refund:"Возврат", reversal:"Отмена авторизации",
  chargeback:"Принудительный возврат", hold:"Резервирование", release:"Снятие резерва",
  created:"Создано", expired:"Срок истёк", voided:"Авторизация отменена", reversed:"Авторизация отменена"
}));

// SQLite datetime strings are UTC. Leave dates without a time and unrecognised values as supplied.
function detailTime(data) {
  if (typeof data !== "number" && typeof data !== "string") return null;
  const raw = String(data);
  let date;
  if (/^-?\d{1,10}$/.test(raw)) date = new Date(Number(raw) * 1000);
  else if (/^-?\d{13}$/.test(raw)) date = new Date(Number(raw));
  else {
    const parts = /^(\d{4})-(\d\d)-(\d\d)[ T](\d\d:\d\d:\d\d(?:\.\d+)?)(Z|[+-]\d\d:\d\d)?$/.exec(raw);
    if (!parts) return null;
    const [,year,month,day,clock,zone] = parts;
    if (+month < 1 || +month > 12 || +day < 1 || +day > new Date(Date.UTC(+year,+month,0)).getUTCDate()) return null;
    date = new Date(year + "-" + month + "-" + day + "T" + clock + (zone || "Z"));
  }
  if (!Number.isFinite(date.valueOf())) return null;
  const el = node("time","",dateTime.format(date));
  el.dateTime = date.toISOString();
  el.title = raw;
  return el;
}
function scalarDetail(key,data,currency) {
  if (key.endsWith("_at") || key === "paid_from" || key === "paid_until") return detailTime(data) || node("span","",data == null ? "—" : String(data));
  if ((key === "operations_bps" || key === "platform_bps") && Number.isInteger(data) && data >= 0 && data <= 10000)
    return node("span","",String(Math.floor(data / 100)) + "," + String(data % 100).padStart(2, "0") + "%");
  if (key === "operation_reference") return node("span","mono",data == null ? "—" : String(data));
  if (["from_state","to_state","severity"].includes(key)) return cellValue("status",data);
  if (key === "payment_method" && typeof data === "string") {
    const method = {card:"Карта",fast_pay:"Velora Fast Pay",account:"Счёт"};
    return node("span","",Object.hasOwn(method,data) ? method[data] : data);
  }
  if (key === "source" && (data === "scheduled" || data === "operator"))
    return node("span","",data === "scheduled" ? "Автопродление" : "Администратор");
  return cellValue(key,data,currency);
}
function structured(data) { return isObject(data) || Array.isArray(data); }
function detailRows(pairs,currency) {
  const dl = namedValues(pairs.map(([key,data]) => [
    detailLabels.get(key) || key, structured(data) ? expandableValue(data,currency) : scalarDetail(key,data,currency)
  ]));
  dl.classList.add("nested-fields");
  return dl;
}
function expandableValue(data,currency,label) {
  const array = Array.isArray(data);
  const entries = Object.entries(data);
  if (!entries.length) return node("span","meta",label ? label + " · Нет данных" : "Нет данных");
  const details = node("details","structured-value");
  const count = (array ? "Элементов: " : "Полей: ") + entries.length;
  details.append(node("summary","",label ? label + " · " + entries.length : count));
  details.addEventListener("toggle",() => {
    if (!details.open || details.childElementCount > 1) return;
    if (!array) {
      details.append(detailRows(entries,data.currency ?? currency));
      return;
    }
    const list = node("ol","nested-list");
    for (const item of data) {
      const li = node("li");
      if (isObject(item)) li.append(detailRows(Object.entries(item),item.currency ?? currency));
      else if (Array.isArray(item)) li.append(expandableValue(item,currency));
      else li.textContent = value(item);
      list.append(li);
    }
    details.append(list);
  });
  return details;
}
function eventTimeline(events,currency) {
  const section = node("section","record-events");
  section.append(node("h3","","История событий"));
  if (!events.length) {
    section.append(node("p","meta","Событий пока нет"));
    return section;
  }
  const list = node("ol","timeline");
  for (const event of events) {
    const li = node("li");
    if (isObject(event)) {
      const eventKey = ["status","event","type","action","kind"].find(k => typeof event[k] === "string" && event[k]);
      const timeKey = ["created_at","occurred_at","changed_at","updated_at"].find(k => event[k] != null && !structured(event[k]));
      const header = node("div","event-head");
      if (eventKey) {
        const raw = event[eventKey];
        header.append(cellValue("status",eventNames.get(raw) || raw));
      }
      if (timeKey) header.append(scalarDetail(timeKey,event[timeKey],currency));
      if (header.childElementCount) li.append(header);
      const rest = Object.entries(event).filter(([k]) => k !== eventKey && k !== timeKey);
      if (rest.length) li.append(detailRows(rest,event.currency ?? currency));
      if (!li.childElementCount) li.textContent = "Нет данных";
    } else if (Array.isArray(event)) li.append(expandableValue(event,currency));
    else li.textContent = value(event);
    list.append(li);
  }
  section.append(list);
  return section;
}
function showDetail() {
  const section = state.current;
  const {record} = detailData;
  const cols = new Map(columns(section).map(c => [c.key,columnLabel(c)]));
  const keys = [...new Set([...cols.keys(), ...Object.keys(record)])].filter(k => k !== "id" && Object.hasOwn(record,k));
  const label = k => cols.get(k) || detailLabels.get(k) || k;
  const box = $("detail");
  const rows = keys.filter(k => !structured(record[k])).map(k => [label(k),scalarDetail(k,record[k],record.currency)]);
  box.replaceChildren();
  if (rows.length) box.append(namedValues(rows));
  if (Array.isArray(record.events)) box.append(eventTimeline(record.events,record.currency));
  for (const key of keys.filter(k => structured(record[k]))) {
    if (key === "events" && Array.isArray(record.events)) continue;
    box.append(expandableValue(record[key],record.currency,label(key)));
  }
  const available = actionsOf(detailData.actions);
  if (!available.length) return;
  box.append(node("h3","","Доступные действия"));
  const controls = node("div","actions");
  for (const a of available) controls.append(button(a.label,"button",() => editAction(a)));
  box.append(controls);
}
function editAction(action, previous = {}) {
  const form = node("form","action-form");
  form.append(node("h3","",action.label));
  const tariff = state.current?.id === "tariff-subscriptions";
  const tariffRefund = tariff && action.id === "refund-installment";
  const tariffSplit = tariff && action.id === "set-installment-split";
  if (tariffRefund)
    form.append(node("p","meta","Возврат поступит на тот же счёт компании. Он не отменяет оплаченный период и не отключает подписку."));
  if (tariffSplit)
    form.append(node("p","meta","Укажите долю операционного фонда в процентах. Остаток получает платформа. Настройка применяется только к будущим взносам."));
  let declared = Array.isArray(action.fields) ? action.fields : [];
  if (tariffRefund) {
    const charges = Array.isArray(detailData?.record?.charges) ? detailData.record.charges : [];
    const refundable = charges.filter(c => typeof c?.id === "string" && typeof c.refundable_minor === "string" &&
      /^\d+$/.test(c.refundable_minor) && BigInt(c.refundable_minor) > 0n);
    if (refundable.length) declared = declared.map(field => field?.key !== "charge_id" ? field : {
      ...field, label:"Взнос для возврата", type:"select", required:true,
      options:[...refundable.map(c => ({value:c.id,label:(detailTime(c.paid_from)?.textContent || "Взнос") +
        " · можно вернуть " + moneyValue(c.refundable_minor,"SIM:VLR").textContent})),
        {value:"__older_charge",label:"Указать ID другого взноса"}],
    });
  }
  const fields = [...declared.filter(f => isObject(f) && typeof f.key === "string" && f.key && f.key !== "reason"),
    {key:"reason",label:"Основание",type:"textarea",required:true}];
  const controls = new Map();
  for (const field of fields) {
    if (controls.has(field.key)) continue;
    const human = tariffRefund && field.key === "amount_minor" ? "Сумма возврата, VLR"
      : tariffSplit && field.key === "operations_bps" ? "Доля операционного фонда, %" : null;
    const label = node("label","",human || field.label || field.key);
    const type = keyOf(field.type);
    const money = /_minor$/.test(field.key);
    const input = node(type === "select" ? "select" : type === "textarea" || type === "multiline" ? "textarea" : "input");
    if (type === "select") {
      input.add(new Option("Выберите значение",""));
      if (Array.isArray(field.options)) addOptions(input,field.options);
    }
    if (input.tagName === "INPUT") {
      if (human) { input.type = "text"; input.inputMode = "decimal"; input.maxLength = 16; }
      else if (money) { input.type = "text"; input.inputMode = "numeric"; input.pattern = "-?[0-9]+"; }
      else if (["integer","number","decimal"].includes(type)) { input.type = "number"; input.step = type === "integer" ? "1" : "any"; }
      else if (["bool","boolean","checkbox"].includes(type)) input.type = "checkbox";
      else if (["date","datetime-local","email","text","time","url"].includes(type)) input.type = type;
      else input.type = "text";
    }
    input.setAttribute("aria-label",human || field.label || field.key);
    input.required = !!field.required && input.type !== "checkbox";
    const initial = Object.hasOwn(previous,field.key) ? previous[field.key] : field.default ?? field.value
      ?? (field.key === "expected_version" ? detailData?.record?.version : undefined);
    if (input.type === "checkbox") input.checked = initial === true;
    else if (initial != null) {
      input.value = human && /^\d+$/.test(String(initial))
        ? String(BigInt(initial) / 100n) + "," + String(BigInt(initial) % 100n).padStart(2,"0")
        : String(initial);
    }
    label.append(input);
    form.append(label);
    let manual;
    if (tariffRefund && field.key === "charge_id" && input.tagName === "SELECT" &&
        Array.from(input.options).some(option => option.value === "__older_charge")) {
      const manualLabel = node("label","","ID взноса");
      manual = node("input");
      manual.maxLength = 36;
      manual.autocomplete = "off";
      manual.setAttribute("aria-label","ID взноса");
      manualLabel.append(manual);
      form.append(manualLabel);
      if (initial && !input.value) { input.value = "__older_charge"; manual.value = String(initial); }
      const syncManual = () => {
        const shown = input.value === "__older_charge";
        manualLabel.hidden = !shown; manual.disabled = !shown; manual.required = shown;
      };
      input.addEventListener("change",syncManual);
      syncManual();
    }
    controls.set(field.key,{input,label:human || field.label || field.key,human,manual});
  }
  const bar = node("div","actions");
  const submit = node("button","button primary","Проверить действие");
  submit.type = "submit";
  bar.append(submit,button("Отмена","button",() => actionTarget?.kind === "record" ? showDetail() : closeDetail()));
  form.append(bar);
  form.addEventListener("submit", e => {
    e.preventDefault();
    const payload = Object.create(null);
    const preview = [];
    for (const [key,{input,label,human,manual}] of controls) {
      if (input.type !== "checkbox" && !input.value.trim()) {
        if (input.required) {
          input.setCustomValidity("Заполните поле.");
          input.reportValidity();
          input.setCustomValidity("");
          return;
        }
        continue;
      }
      let data = input.type === "checkbox" ? input.checked : input.type === "number" ? input.valueAsNumber : input.value.trim();
      if (manual && data === "__older_charge") data = manual.value.trim();
      if (human) {
        const decimal = /^(\d{1,12})(?:[,.](\d{1,2}))?$/.exec(data);
        const unit = decimal ? BigInt(decimal[1])*100n + BigInt((decimal[2] || "").padEnd(2,"0")) : -1n;
        if (unit < (tariffRefund ? 1n : 0n) || unit > (tariffSplit ? 10000n : 1000000000000n)) {
          input.setCustomValidity(tariffSplit ? "Введите процент от 0 до 100, до двух знаков после запятой." : "Введите положительную сумму в VLR, до двух знаков после запятой.");
          input.reportValidity();
          input.setCustomValidity("");
          return;
        }
        data = tariffSplit ? Number(unit) : String(unit);
      }
      if (input.type === "number" && (!Number.isFinite(data) || Math.abs(data) > Number.MAX_SAFE_INTEGER
        || (input.step === "1" && !Number.isSafeInteger(data))
        || !sameDecimal(input.value,data))) {
        input.setCustomValidity("Введите число, представимое без потери точности.");
        input.reportValidity();
        input.setCustomValidity("");
        return;
      }
      payload[key] = data;
      preview.push([label, human && tariffRefund ? moneyValue(data,"SIM:VLR")
        : human && tariffSplit ? scalarDetail(key,data)
        : tariffRefund && key === "charge_id" && input.tagName === "SELECT" && manual?.disabled ? input.selectedOptions[0].text
        : value(data)]);
    }
    reviewAction(action,payload,preview);
  });
  $("detail").replaceChildren(form);
  form.querySelector("input,textarea,select")?.focus();
}
// Compare decimal coefficients and exponents without parsing the user's digits as a float.
function sameDecimal(text,numberValue) {
  function canonical(raw) {
    const [mantissa, exp = "0"] = raw.toLowerCase().split("e");
    const [whole, fraction = ""] = mantissa.replace(/^[-+]/,"").split(".");
    const digits = (whole + fraction).replace(/^0+/,"");
    if (!digits) return "0";
    const significant = digits.replace(/0+$/,"");
    return (mantissa.startsWith("-") ? "-" : "") + significant + "e" + (Number(exp) - fraction.length + digits.length - significant.length);
  }
  return canonical(text) === canonical(String(numberValue));
}
const pendingActions = new Map();
function reviewAction(action,payload,preview) {
  const target = actionTarget;
  if (!target) return;
  if (target.kind === "bulk") payload.ids = target.ids;
  const identifier = target.kind === "bulk" ? ["Записи",target.ids.join(", ")] : ["Запись",target.kind === "create" ? "Новая" : String(target.id)];
  const submitsForReview = state.current.id === "platform-expenses" && target.kind === "create" && ["fund","expense"].includes(action.id);
  const confirmLabel = submitsForReview ? "Отправить на проверку" : "Подтвердить и выполнить";
  const review = node("div","review");
  review.append(node("h3","","Подтверждение действия"),
    node("p","",submitsForReview ? "Сейчас будет создана заявка. Средства перемещаются только после подтверждения другим администратором." : "Проверьте запись и значения перед отправкой."),
    namedValues([["Действие",action.label],["Раздел",state.current.label],identifier,...preview]));
  const controls = node("div","actions");
  const errorBox = node("p","error-text");
  errorBox.setAttribute("role","alert");
  const back = button("Изменить","button",() => editAction(action,payload));
  const confirm = button(confirmLabel,"button primary",async () => {
    if (sending) return;
    if (!state.csrf) {
      errorBox.textContent = "Сервер не выдал токен подтверждения. Обновите доступ к консоли.";
      return;
    }
    const url = target.kind === "bulk" ? endpoint(state.current.id,"bulk",action.id)
      : endpoint(state.current.id,target.kind === "create" ? "new" : target.id,"actions",action.id);
    const body = JSON.stringify(payload);
    const signature = JSON.stringify([$("actor-name").textContent,url,body]);
    if (!pendingActions.has(signature)) {
      const bytes = crypto.getRandomValues(new Uint8Array(16));
      pendingActions.set(signature,Array.from(bytes,n => n.toString(16).padStart(2,"0")).join(""));
    }
    sending = confirm.disabled = back.disabled = $("close-detail").disabled = true;
    confirm.textContent = "Отправка…";
    errorBox.textContent = "";
    try {
      const receipt = await request(url, {method:"POST",headers:{"Content-Type":"application/json","X-CSRF-Token":state.csrf,
        "Idempotency-Key":pendingActions.get(signature)},body});
      pendingActions.delete(signature);
      closeDetail();
      $("notice").textContent = !submitsForReview ? "Выполнено: " + action.label + "."
        : receipt?.status === "pending" ? "Заявка ожидает подтверждения другого администратора. Средства не перемещены."
        : "Заявка отправлена. Проверьте её состояние в списке.";
      loadList();
    } catch (error) {
      if (denied(error)) return;
      if (error.status === 403 || error.status === 404) {
        failure($("detail"),error,() => { if (target.kind === "record") openDetail(target.id); else { closeDetail(); bootstrap(state.current?.id); } });
        return;
      }
      errorBox.textContent = errorText(error) + " Проверьте состояние записи перед повторным подтверждением.";
    } finally {
      sending = confirm.disabled = back.disabled = $("close-detail").disabled = false;
      confirm.textContent = confirmLabel;
    }
  });
  controls.append(confirm,back);
  review.append(controls,errorBox);
  $("detail").replaceChildren(review);
  back.focus();
}

function setupGlobalSearch() {
  const trigger = iconButton("Поиск по всем разделам","search",() => {
    $("search-dialog").showModal();
    $("global-input").focus();
  });
  trigger.id = "global-open";
  trigger.hidden = true;
  const dialog = node("dialog","search-dialog");
  dialog.id = "search-dialog";
  dialog.setAttribute("aria-labelledby","search-title");
  const bar = node("header","dialog-head");
  const title = node("h2","","Поиск по консоли");
  title.id = "search-title";
  bar.append(title,iconButton("Закрыть поиск","close",closeSearch));
  const area = node("div","search-body");
  const label = node("label","search");
  label.append(icon("search"),node("span","sr-only","Поиск по всем разделам"));
  const input = node("input");
  input.type = "search";
  input.id = "global-input";
  input.placeholder = "Поиск по всем разделам";
  label.append(input);
  const results = node("div");
  results.id = "search-results";
  results.setAttribute("aria-live","polite");
  function search() {
    clearTimeout(searchTimer);
    cancel("search");
    const q = input.value.trim();
    results.replaceChildren();
    if (!q) return;
    results.append(stateBox("Поиск…"));
    read("search","/search?" + new URLSearchParams({q}),data => {
      if (!Array.isArray(data?.groups)) throw Error("Сервер вернул некорректный результат поиска.");
      results.replaceChildren();
      for (const group of data.groups) {
        const section = state.sections.find(s => s.id === group?.section && !isOverview(s));
        if (!section || !Array.isArray(group.rows) || !group.rows.length) continue;
        const rows = group.rows.filter(r => isObject(r) && validId(r.id));
        if (!rows.length) continue;
        const block = node("section","search-group");
        const header = node("div","result-head");
        header.append(node("h3","",group.label || section.label),button("В раздел","button",() => {
          closeSearch(); selectSection(section,q);
        }));
        const cols = Array.isArray(group.columns) ? columns(group) : columns(section);
        block.append(header,makeTable(section,cols,rows,false,id => {
          closeSearch(); selectSection(section,q); openDetail(id);
        }));
        results.append(block);
      }
      if (!results.childElementCount) results.append(stateBox("Совпадений нет","Попробуйте другой запрос."));
      if (data.truncated) results.append(node("p","meta truncated","Показана часть совпадений. Уточните запрос или откройте раздел."));
    },error => failure(results,error,search));
  }
  input.addEventListener("input",() => {
    cancel("search");
    clearTimeout(searchTimer);
    results.replaceChildren();
    searchTimer = setTimeout(search,220);
  });
  input.addEventListener("keydown",e => { if (e.key === "Enter") search(); });
  area.append(label,results);
  dialog.append(bar,area);
  document.body.append(dialog);
  $("actor").before(trigger);
  dialog.addEventListener("cancel",e => { e.preventDefault(); closeSearch(); });
}
setupGlobalSearch();
for (const [id,glyph] of [["open-nav","menu"],["close-nav","close"],["close-detail","close"],["close-access","close"]]) {
  $(id).replaceChildren(icon(glyph));
}
$("refresh").prepend(icon("refresh"));
$("refresh").setAttribute("aria-label","Обновить");
$("refresh").onclick = () => bootstrap(state.current?.id);
$("open-nav").onclick = () => { $("nav-dialog").append($("rail")); $("nav-dialog").showModal(); };
$("close-nav").onclick = closeNav;
$("nav-dialog").addEventListener("cancel",e => { e.preventDefault(); closeNav(); });
matchMedia("(max-width: 600px)").addEventListener("change", e => {
  if ($("section-query")) $("section-query").placeholder = e.matches ? "Поиск" : "Поиск по разделу";
});
matchMedia("(max-width: 760px)").addEventListener("change",e => { if (!e.matches) closeNav(); });
$("close-detail").onclick = closeDetail;
$("drawer").addEventListener("cancel",e => { e.preventDefault(); if (!sending) closeDetail(); });
$("close-access").onclick = () => $("access").close();
$("access").addEventListener("close",() => $("access-form").reset());
$("access").addEventListener("cancel",e => { if ($("authorize").disabled) e.preventDefault(); });
$("access-form").addEventListener("submit",async e => {
  e.preventDefault();
  if ($("authorize").disabled) return;
  $("authorize").disabled = $("close-access").disabled = true;
  $("access-error").textContent = "";
  try {
    const response = request("/step-up", {method:"POST",headers:{"Content-Type":"application/json"},
      body:JSON.stringify({password:$("access-password").value,code:$("access-code").value})});
    $("access-form").reset();
    await response;
    $("access").close();
    const preferred = selectAfterAccess;
    selectAfterAccess = null;
    bootstrap(preferred);
  } catch (error) {
    if (error.status === 401) denied(error);
    else if (error.status === 403 && ["password_incorrect","mfa_invalid"].includes(error.code)) {
      const password = error.code === "password_incorrect";
      $("access-error").textContent = password ? "Неверный пароль. Введите пароль и новый код." : "Код не подошёл. Введите пароль и новый код из приложения.";
      $(password ? "access-password" : "access-code").focus();
    } else if (error.status === 403 && !stepRequired(error)) {
      $("access").close();
      failure($("content"),error,() => bootstrap());
    } else {
      $("access-error").textContent = stepRequired(error) ? "Проверьте пароль и одноразовый код." : errorText(error);
      $("access-password").focus();
    }
  } finally {
    $("authorize").disabled = $("close-access").disabled = false;
  }
});
bootstrap();
