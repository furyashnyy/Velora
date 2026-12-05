"use strict";

// Transport only. The visual console is the same Astra-built application.
// The console never writes Telegram's signed launch material to a URL, storage or DOM.
(() => {
  const app = window.Telegram?.WebApp;
  const initData = window.VeloraMiniStore.launchData();
  let deadline = 0;
  let timer = 0;
  let closed = false;

  function showGate(message) {
    closed = true;
    clearTimeout(timer);
    const container = document.createElement("main");
    const title = document.createElement("h1");
    const copy = document.createElement("p");
    title.textContent = "Консоль управления Velora";
    copy.textContent = message;
    container.append(title, copy);
    document.querySelectorAll("dialog[open]").forEach(dialog => dialog.close());
    document.body.replaceChildren(container);
  }

  if (!initData || initData.length > 8192) {
    showGate("Закройте это окно и откройте админ-панель заново из Mini App или через /menu в боте Velora.");
    return;
  }
  app?.ready?.();

  const fetchSameOrigin = window.fetch.bind(window);
  function checkDeadline() {
    clearTimeout(timer);
    if (closed || !deadline) return;
    const remaining = deadline - Date.now();
    if (remaining <= 0) {
      deadline = 0;
      showGate("Срок административного доступа истёк. Закройте окно и откройте консоль заново в Telegram.");
      return;
    }
    timer = setTimeout(checkDeadline, Math.min(remaining, 300000));
  }

  // The UI's API implementation uses relative string URLs and JSON bodies.
  // Never attach signed initData to any other handler or destination.
  window.fetch = (input, config) => {
    if (typeof input !== "string") return fetchSameOrigin(input, config);
    let url;
    try { url = new URL(input, location.origin); }
    catch { return fetchSameOrigin(input, config); }
    if (url.origin !== location.origin) return fetchSameOrigin(input, config);
    if (url.pathname === "/api/v1/control/step-up" && config?.method === "POST") {
      let body;
      try { body = JSON.parse(config.body); }
      catch { return Promise.reject(new Error("Некорректный запрос подтверждения.")); }
      return fetchSameOrigin(input, {...config, redirect:"error", body:JSON.stringify({...body, init_data:initData})});
    }
    const result = fetchSameOrigin(input, config);
    if (url.pathname === "/api/v1/control/bootstrap" && !config?.method) {
      result.then(response => {
        if (response.ok && !closed) {
          return response.clone().json().then(data => {
            if (Number.isSafeInteger(data.expires_at) && data.expires_at > 0) {
              deadline = data.expires_at * 1000;
              checkDeadline();
            }
          });
        }
        return undefined;
      }).catch(() => {});
    }
    return result;
  };
  document.addEventListener("visibilitychange", checkDeadline);

  // The script is mounted only in a genuine Telegram Web App shell; the
  // backend separately validates authenticity, freshness, role and MFA.
  const ui = document.createElement("script");
  ui.src = "/assets/control-center.js";
  document.head.append(ui);
})();
