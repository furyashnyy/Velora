"use strict";

(() => {
  const entries = Array.from(document.querySelectorAll("[data-control-menu]"), menu => ({
    menu, button: menu.querySelector("[data-control-open]"), note: menu.querySelector("[data-control-note]")
  })).filter(({button, note}) => button && note);
  const initData = window.VeloraMiniStore.launchData();
  const direct = location.pathname === "/mini" && new URLSearchParams(location.search).get("view") === "control";

  async function enter() {
    if (!initData) return false;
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
  if (!entries.length || !initData) return;

  const instructions = {
    link_telegram: "Привяжите этот Telegram к своему аккаунту Velora и откройте Mini App заново.",
    verify_email: "Подтвердите электронную почту в аккаунте Velora.",
    set_password: "Установите пароль в профиле Velora → Безопасность.",
    enable_mfa: "Включите двухфакторную защиту через приложение-аутентификатор в разделе «Безопасность».",
    enable_mini: "Разрешите доступ к Mini App в веб-банке: Профиль → Telegram."
  };

  let lastCheck = 0;
  let setup = null;
  let busy = false;
  let opening = false;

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
      const result = response.ok ? await response.json() : null;
      lastCheck = Date.now();
      const checked = result?.visible === true;
      for (const {menu} of entries) menu.hidden = !checked;
      setup = result?.setup;
      return checked;
    } catch {
      return false;
    } finally {
      clearTimeout(timeout);
      busy = false;
    }
  }

  for (const {menu, button, note} of entries) button.addEventListener("click", async () => {
    if (opening || busy) return;
    note.hidden = true;
    if (Date.now() - lastCheck > 5000 && !await refresh()) {
      if (!menu.hidden) {
        note.textContent = "Не удалось обновить доступ. Закройте Mini App и откройте его заново из Telegram.";
        note.hidden = false;
      }
      return;
    }
    if (setup === null) {
      opening = true;
      button.disabled = true;
      const allowed = await enter();
      opening = false;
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
