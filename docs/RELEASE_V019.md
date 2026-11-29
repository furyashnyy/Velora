# v0.19.0 — Telegram Mini App и мобильные личные финансы

**Статус: исходники + браузерные fixtures. Не публичный релиз. Только вымышленные деньги.** База — полный ZIP v0.18.0. Новая миграция 0025 additive, прежние 24 миграции и исходное ТЗ неизменны. Новых финансовых проводок нет. Вся денежная логика по-прежнему проходит через прежние API/SQL.

## Реестр 22 содержательных изменений

| № | Изменение | Уровень проверки |
|---|---|---|
| 1 | Rust verifier Telegram `initData`: HMAC-SHA256 с `WebAppData`, проверка hash в постоянное время средствами HMAC crate, строгий разбор полей, дубликатов, времени, ID; TTL 300 с, future skew 30 с | Rust unit tests написаны, NOT RUN |
| 2 | Durable защита от replay: сохраняется проверенный MAC, а не raw query, уникальность и TTL; повтор после отзыва не выдаёт новый токен | SQL smoke написан, NOT RUN |
| 3 | Отдельный namespace `vmini_` и DB-таблица сессий; `mini:read`, обычный banking bearer/POS/dev не принимается | Rust/SQL NOT RUN; fixture контракта PASS |
| 4 | Добровольное включение только для ранее привязанного Telegram; step-up текущим паролем Argon2id и повторная проверка хеша/сессии под DB lock | Web fixture PASS; Rust/SQL NOT RUN |
| 5 | Отключение доступа и отдельный отзыв всех Mini App-сессий без удаления Telegram-привязки | Web fixture PASS; SQL NOT RUN |
| 6 | Автоматическое аннулирование согласия/сессий при смене пароля или отвязке Telegram | SQL smoke написан, NOT RUN |
| 7 | Не более трёх активных Mini App-сессий на пользователя, фиксированный TTL 15 минут; очистка proof/session через существующий maintenance | SQL NOT RUN |
| 8 | Лимиты обмена по проверенному Telegram ID, чтения по валидной сессии, согласия и настроек по обычному actor | Rust/SQL NOT RUN |
| 9 | Приватный журнал согласия, входов, выхода, отзыва, сброса паролем и unlink, 30 дней, только 20 последних событий в UI; нет proof/token в журнале | Web fixture частично; SQL NOT RUN |
| 10 | Команда `/app` в личном чате бота и inline `web_app` button на заранее настроенный HTTPS origin | Telegram NOT RUN |
| 11 | Fail-closed opt-in `TELEGRAM_MINI_ORIGIN`; совпадение ALLOWED_HOSTS/BANK_HOST, только HTTPS, отдельная CSP на `/mini`, без ослабления прочих страниц | Static PASS; HTTP/Telegram NOT RUN |
| 12 | Главный экран Mini App: собственные счета по валютам, остатки в minor units, имя пользователя, счётчик уведомлений | Browser fixture PASS; SQL NOT RUN |
| 13 | Mini App: последние 50 личных проводок, знак суммы, банк и время, без чужих записей | Browser fixture PASS; SQL NOT RUN |
| 14 | Mini App: уведомления за 30 дней, до 100, без ticket/event identifiers; read-only | Browser fixture PASS; SQL NOT RUN |
| 15 | Mini App: просмотр виртуальных карт, дизайна, статуса, срока; без реквизитов и карточных действий | Browser fixture PASS; SQL NOT RUN |
| 16 | Mini App: явный вход, две темы, responsive, safe area, freshness, отключённый обычный браузер, очистка данных при истечении/выходе, предупреждение при неопределённом logout | Browser fixture PASS |
| 17 | Tauri CRUD адресной книги: создание/переименование/удаление; существующие scoped API, без списания | Browser fixture PASS; native NOT RUN |
| 18 | Tauri CRUD платёжных шаблонов: создание/изменение/удаление, точная сумма; существующие scoped API | Browser fixture PASS; native NOT RUN |
| 19 | Tauri CRUD бюджетов: создание, редактирование лимита/названия, удаление; валюты из аккаунта, типы из прежней политики | Browser fixture PASS; native NOT RUN |
| 20 | Tauri история: дополнительные страницы с валидированным составным UUID cursor и сохранением прежних записей | Browser fixture PASS; native NOT RUN |
| 21 | Tauri retry: после неопределённой попытки последующий доменный отказ не снимает защиту от повторного перевода; синхронное состояние Rust и UI | Browser fixture PASS; native/SQL NOT RUN |
| 22 | Исправление рассинхронизации сессии при 401 из mobile FX стакана: Rust очищает токен, чтобы повторный вход был возможен | Исходники; native NOT RUN |

Дополнительно исправлен устаревший Docker image tag 0.16.0 в `app`/`migrate`, обновлены версии и OpenAPI. Написаны SQL smoke, HMAC test vector и браузерные сценарии, актуализированы матрица ТЗ и проверки. Документация и тесты не посчитаны самостоятельными продуктовыми функциями.

## Границы и решения

- Mini App пока не создаёт аккаунты, не проводит переводы, не принимает платежи, не размещает заявки, не выдаёт обычный bearer, не заменяет TOTP и не является Owner Console. Нужен прежний двусторонний Telegram linking, затем opt-in из веб-банка с паролем. Никаких паролей в боте. Все сессии в памяти браузера, без localStorage/cookies.
- `initData` проверяется по [официальной документации Telegram](https://core.telegram.org/bots/webapps#validating-data-received-via-the-mini-app); `initDataUnsafe` не используется. HMAC `signature` включается в data-check-string при наличии, исключается только `hash`. Тест Rust содержит независимый синтетический вектор. Данные не отправляются куда-либо кроме своего API; официальный Telegram JS загружается только на `/mini`.
- После 15 минут, logout, повторно использованного proof или неопределённого обмена требуется закрыть и заново открыть Mini App. Proof хранится 10 минут, что больше допустимого auth_date окна. Секреты не логируются, не выдаются повторно. DB runtime остаётся доверенным серверным слоем; `mini_exchange` принимает результат проверки Rust, не сам Telegram token; полный аудит DB roles остаётся P0.
- Telegram Web embed разрешён для `https://web.telegram.org` только на `/mini`; настоящий Telegram Web/Android/iOS не проверен. Не следует расширять CSP глобально для устранения проблем SDK.
- Просмотры Mini App используют существующие Ledger/notification/card read models, не выдумывают суммы и не суммируют валюты. Суммы — строки, UI BigInt. Список операций ограничен 50, история уведомлений — 100; не полноценная выписка.
- Новые Tauri команды — только перечисленные метаданные и история. Секреты/произвольные URL не доступны webview. Прежние ограничения VLR/Velora для адресной книги и шаблонов не сняты. Бюджеты информационные. Идемпотентность между перезапусками Tauri и secure storage всё ещё отсутствуют. Создание/изменение metadata при потере HTTP-ответа может требовать refresh (суммы не списываются).

## Запуск (только закрытая тестовая среда)

После успешных P0 проверок и применения 0025, задайте `TELEGRAM_BOT_TOKEN` и `TELEGRAM_MINI_ORIGIN=https://<ваш банковский хост>` в app. Origin должен совпадать с `BANK_HOST` при разделении хостов; в однодоменном режиме — с `ALLOWED_HOSTS`. Traefik обеспечивает HTTPS. Оставьте `TELEGRAM_MINI_ORIGIN` пустым для отключения. В веб-банке: Профиль → Telegram → Управление доступом → подтвердить пароль. В личном чате с ботом: `/app` → Открыть Velora → Продолжить. Никакие реальные домены/секреты не включены в проект.

## Проверки

`python3 scripts/static-check.py`, `tests/mini_ui.py`, `tests/mobile_metadata_ui.py`, `tests/workspace_ui.py` (включает веб-согласие), `tests/ui_static.py`, `tests/devices_ui.py`, `tests/planning_ui.py` — PASS (статические или fixtures). `python3 scripts/live-check.py --confirm-disposable --test mini_smoke.py` не запустился: Docker Engine + Compose v2 required. Rust, PostgreSQL, Docker, Telegram API, Tauri compile, APK/IPA, lockfiles — NOT RUN. Подробно: [VALIDATION.md](VALIDATION.md). Общий статус всех 42 разделов: [PROJECT_STATUS_RU.md](PROJECT_STATUS_RU.md).
