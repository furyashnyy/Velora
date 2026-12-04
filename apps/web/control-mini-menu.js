"use strict";

(() => {
  const menu = document.getElementById("mini-control-menu");
  const button = document.getElementById("mini-control-open");
  const note = document.getElementById("mini-control-note");
  const initData = window.Telegram?.WebApp?.initData;
  if (!menu || !button || !note || typeof initData !== "string" || !initData || initData.length > 8192) return;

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
      location.assign("/mini/control");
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
