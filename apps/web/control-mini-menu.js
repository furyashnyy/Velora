"use strict";

(() => {
  const menu = document.getElementById("mini-control-menu");
  const button = document.getElementById("mini-control-open");
  const note = document.getElementById("mini-control-note");
  const initData = window.Telegram?.WebApp?.initData;
  const direct = location.pathname === "/mini" && new URLSearchParams(location.search).get("view") === "control";
  const signed = typeof initData === "string" && initData.length > 0 && initData.length <= 8192;

  async function enter() {
    if (!signed) return false;
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 6000);
    try {
      const response = await fetch("/api/v1/control/enter", {
        method: "POST",
        headers: {"Content-Type": "application/json"},
        body: JSON.stringify({init_data: initData}),
        credentials: "same-origin",
        cache: "no-store",
        redirect: "error",
        signal: controller.signal
      });
      return response.status === 204;
    } catch { return false; }
    finally { clearTimeout(timeout); }
  }

  if (direct) {
    // The bot opens a Telegram launch page so the fresh signed launch can
    // be sent as POST data without ever exposing it in a query or link.
    void enter().then(() => location.replace("/mini/control"));
    return;
  }
  if (!menu || !button || !note || !signed) return;

  const instructions = {
    link_telegram: "Привяжите этот Telegram к своему аккаунту Velora и откройте Mini App заново.",
    verify_email: "Подтвердите электронную почту в аккаунте Velora.",
    set_password: "Установите пароль в профиле Velora → Безопасность.",
    enable_mfa: "Включите двухфакторную защиту через приложение-аутентификатор в разделе «Безопасность».",
    enable_mini: "Разрешите доступ к Mini App в веб-банке: Профиль → Telegram."
  };

  let lastCheck = 0;
  let checked = false;
  let setup = null;
  let busy = false;

  async function refresh() {
    if (busy) return false;
    busy = true;
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 6000);
    try {
      const response = await fetch("/api/v1/control/menu", {
        method: "POST",
        headers: {"Content-Type": "application/json"},
        body: JSON.stringify({init_data: initData}),
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
        signal: controller.signal
      });
      if (response.status === 403 && checked) return false;
      const result = response.ok ? await response.json() : null;
      lastCheck = Date.now();
      checked = result?.visible === true;
      menu.hidden = !checked;
      setup = result?.setup;
      return checked;
    } catch {
      return false;
    } finally {
      clearTimeout(timeout);
      busy = false;
    }
  }

  button.addEventListener("click", async () => {
    if (busy) return;
    if (Date.now() - lastCheck > 5000 && !await refresh()) {
      if (!menu.hidden) {
        note.textContent = "Не удалось обновить доступ. Закройте Mini App и откройте его заново из Telegram.";
        note.hidden = false;
      }
      return;
    }
    if (setup === null) {
      button.disabled = true;
      const allowed = await enter();
      button.disabled = false;
      if (allowed) location.assign("/mini/control");
      else {
        note.textContent = "Не удалось открыть панель. Закройте Mini App и откройте его заново из Telegram.";
        note.hidden = false;
      }
      return;
    }
    note.textContent = instructions[setup] || "Не удалось проверить доступ к панели.";
    note.hidden = false;
  });

  void refresh();
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible" && Date.now() - lastCheck > 5000) void refresh();
  });
})();
