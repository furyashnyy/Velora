# SQLite candidate 9 (v0.22.0 base)

- Port all 12 remaining PostgreSQL-dependent smoke fixtures to the SQLite live QA runner; preserve the historical suite separately. No smoke is intentionally skipped in default full run.
- Disposable database fixture guard, transaction-based test clock, read-only Ledger CLI, SQL prepare contract checks.
- Additive migration 0016 restores password change audit and stable message/Mini App session ordering; restore specific auth/MFA/Mini App API errors.
- Add 25 Python regression checks and Rust signed Mini App / scheduler failure tests. Python 374/374, Rust/HTTP not run. No full import, Docker or production release.

# SQLite candidate 8 (v0.22.0 base)

- Default Rust workspace and Compose now use SQLite; explicit `--init`, private volume and development-only startup gate. Legacy PostgreSQL source and migrations preserved for recovery.
- 137 route declarations mapped to SQLite adapter; filtered reports, CSV, governance, Telegram owner status and durable maintenance scheduler (0015).
- SQLite QA runner, env/preflight, panel build/live/bot paths and read-only ledger reconciliation. No real Rust compilation, full import or HTTP parity yet.

# SQLite migration preview 7 (v0.22.0 base)

- SQLite 0012–0014: funded bank formation, regulatory review and reserve/equity activation; role-scoped bank management and drafts; central-bank governance and facilities in all three currencies; funded FX with real reserves, partial fills, price-time, price improvement, GTC/IOC and watchlists; existing fixed-price securities and capital-preserving distributions.
- Dynamic configuration, immutable event links, public reserve/statistics and scoped reads; backup detects missing settlements, share supply/reservation errors, FX hold and fill mismatch. New Rust wrappers and an integration test are source only.
- Prior PostgreSQL runtime and original migrations preserved. No production cutover, data import or HTTP integration in this preview.

# SQLite migration preview 6 (v0.22.0 base)

- SQLite 0011: funded daily grants, versioned retail savings and loan contracts, partial repayments, store inventory and versioned prices, funded jobs and deadlines, purchase-time loyalty policy and cashback caps, two-regulator recall decisions and funded purchase protection. All amounts/rates/limits come from database configuration; seed defaults match original product terms.
- Append-only business events, expected ledger legs, atomic settlement triggers, reserve/asset reconciliation, privacy-scoped query projections and restart-safe expiry/maturity functions. Rust wrappers and an integration test are provided, not compiled here.
- Prior PostgreSQL runtime and original migrations preserved. No production cutover or HTTP integration in this preview.

# SQLite migration preview 5 (v0.22.0 base)

- SQLite 0009: versioned acquiring tariffs, company-funded merchant/terminal registrations, payment intents and append-only action state machine; real reserve accounts, capture/release/refund, expiry, replay-aware Rust functions, scoped list/detail and account reserve projection.
- SQLite 0010: terminal-scoped hashed credentials, compare-and-swap rotation/revocation, device events and commands, virtual ATM wallets, stock, daily limits, withdrawal/deposit, immutable journal links and private snapshot.
- 43 new SQLite tests incl. concurrency, migration upgrade, backup and tampering; 247 Python tests total. Added a Rust integration scenario (NOT RUN). No active PostgreSQL code/migration removed; no full cutover.

# SQLite migration preview 4 (v0.22.0 base)

- Added SQLite migrations 0007–0008, Rust company/card/request operations, private read models, Mini card projection, request notifications and additional backup reconciliation.
- 38 new actual SQLite tests and three Rust integration scenarios (NOT RUN). All PostgreSQL migrations and original specification preserved; active PostgreSQL runtime unchanged. Full cutover remains blocked.

# SQLite migration preview 3 (v0.22.0 base)

- Added SQLite migrations 0004–0006: auth/MFA state, developer keys, support, inbox, Telegram linking and Mini App consent/sessions, atomic RTGS settlement across books, reserve reconciliation, unified journal/notes.
- Added Rust implementations for password hashing/login, TOTP/recovery, step-up, password/key management, support operations, notifications, Telegram and VLR account opening/RTGS. Still an isolated crate; cards in Mini App and other unported domains are not implemented here.
- Added 45 real SQLite tests, Rust integration test sources, SQLite-only test runner, fail-closed cutover inventory and extended backup checks. Full Python suite 166 PASS, SQLite 106 PASS, static PASS. Rust and HTTP NOT RUN. PostgreSQL runtime and original 26 migrations preserved. No production cutover.

# SQLite migration preview 2 (v0.22.0 base)

- Ported personal planning, templates, account/receipt/history/catalog reads, session metadata and revocation, throttling and cleanup to the isolated SQLite Rust library. Added two additive SQLite migrations and actual SQLite query/constraint tests.
- Added verified online SQLite backups and dual-domain private env generation. 121 Python tests; Rust not compiled. Main HTTP backend and all 26 PostgreSQL migrations unchanged; full SQLite cutover remains blocked on domain parity.

# SQLite migration groundwork (post-v0.22.0, experimental)

- Added separate SQLite Rust core and schema, 21 real SQLite tests; active PostgreSQL backend and existing 26 migrations unchanged. Rust compilation not run.
- Added domain-aware private env generator and arnos.dev deployment guide, 4 configuration tests and exclusion of SQLite databases from source archives.

# v0.22.0

- Added manual GitHub Actions workflow and local CI gates, real lockfile generation path, artifact upload and machine-readable reports, optional strict and disposable Docker integration checks.
- Added source inventory/manifest, common credential-pattern rejection, artifact/source/lockfile identity verification, and deployment configuration preflight with redacted diagnostics.
- Hardened panel build isolation, stale artifact removal, same-source build checks, Docker context and disposable runner; configurable Rust image instead of unverified fixed tag. Updated misleading landing availability text.
- 54 Python tooling tests and static checks PASS; Rust/SQL/Docker/Telegram/native/remote push NOT RUN. No schema or financial changes. Original migrations and specification preserved.

# v0.21.0

- Added bounded Linux panel QA: isolated Cargo directories, one job, non-incremental no-debug builds, genuine lockfile, workspace tests, Linux executable manifest, disk soft-stop and child cleanup.
- Added non-Docker disposable PostgreSQL 17 runner: isolated roles/credentials, schema replay, HTTP restart and smoke/Ledger checks; all smoke scenarios supported sequentially. Added Telegram trial with preflight and confirmed reply marker.
- Improved bot: getMe/getWebhookInfo, fail-closed invalid credentials, conflict/rate-limit handling, bounded response, scoped command mentions, sanitized command/send failure logs and no ambiguous resend. Configurable DB pool and Argon2 concurrency; backend version command.
- Added quickstart, 22 Python tooling tests and immutable migration baseline. No financial or schema changes. Live Rust/PostgreSQL/Docker/Telegram and panel build NOT RUN (environment/network unavailable); no executable artifacts.

# v0.20.0

- Added: migration 0026, optional password-confirmed TOTP enrollment with 10-minute session-bound pending state, AES-256-GCM seed encryption, RFC 6238 verification, atomic anti-replay, single-use hashed recovery codes, rotation/disable and 30-day MFA audit.
- Added: MFA enforcement for login, password replacement, developer key issuance and Mini App consent; revoke legacy SQL grants, revoke all sessions/developer keys/Mini consent on factor changes.
- Added: responsive web security UI and mobile sign-in code input; configuration and key backup guidance, independent build gates, live HTTP/ACL/concurrency test sources, OpenAPI and baseline checks.
- Static and seven browser fixture suites PASS; Rust/SQL/Docker/native NOT RUN. No money changes. See docs/RELEASE_V020.md and docs/MFA_V020.md.

# v0.19.0

- Added: migration 0025, opt-in Telegram Mini App, HMAC initData verification, replay storage, distinct scoped session tokens, short TTL/cap/revocation/cleanup, password-confirmed consent, revocation on password change/unlink, private access audit.
- Added: `/app` private bot command, configured HTTPS launch origin, separate Mini App CSP, responsive read-only Mini App accounts/history/notifications/cards, explicit entry and logout, authenticated web consent controls.
- Added: Tauri metadata CRUD (contacts/templates/budgets) and paginated history. Fixed ambiguous transfer retry cancellation guard and unauthorized market book session state.
- Corrected: default Docker image tag; updated API, checksums, docs, full 42-section status, Rust/SQL smoke sources and browser tests. Static + browser fixtures PASS; Rust/SQL/Docker/Telegram/native NOT RUN. See docs/RELEASE_V019.md.

# v0.18.0

- Added: migration 0024, session-scoped payment templates, market watchlist, private posting receipts and exact money-request detail; no Ledger mutations.
- Added: web template prefill, watchlist navigation, private JSON receipt and request fragments with explicit action confirmation.
- Added: Tauri transfer draft/confirmation/retry using existing transfer endpoint; contacts/templates, history/receipt, requests, market/orderbook/watchlist/orders, notification marking, card freeze/unfreeze, session management, improved navigation.
- Added: workspace disposable smoke and browser/Tauri fixtures, 23 migration checksums, updated API contracts. Browser/static PASS; Rust/SQL/Docker/native NOT RUN. See docs/RELEASE_V018.md.

# v0.17.0

- Added: migration 0023, personal budgets and UTC gross debit tracking, saved recipients, private posting notes and categories, category aggregates, JSON metadata export.
- Added: exact account preview before transfer, stale-input protection and contact prefill, no new money mutation.
- Added: native bridge allowlist and four read-only views (reports, budgets, notifications, cards), dark theme, freshness and session reset.
- Added: planning browser fixtures and disposable smoke, 22 prior migration checksums, OpenAPI paths. Static/browser fixtures PASS; Rust/SQL/Docker/native NOT RUN. See docs/RELEASE_V017.md.

# v0.16.0

- Added: migration 0021, transactional registration and transfers, session cap and restricted grants/logout/cleanup.
- Added: one-shot migration service with runtime-only app, schema checksum gate, SIGTERM and request correlation.
- Added: migration 0022, transactional durable DB-local maintenance scheduler, backoff, dead-letter and run audit; owner read-only job/schema commands.
- Added: scoped cursor history, multi-filter reports, per-currency/category/day exact aggregates, bounded filtered CSV, responsive reports UI.
- Added: disposable live-test runner, baseline checksums, expanded core Ledger assertions, report and scheduler smoke tests.
- Validation: browser fixtures/static only; Rust, PostgreSQL, Docker, Telegram and native builds NOT RUN. See docs/RELEASE_V016.md.

# v0.15.0

- Добавлена страховая защита виртуальных покупок с резервом, премией, версией условий, ограничением покрытия, сроком и отдельной выплатой.
- Добавлен сценарий отзыва версии товара двумя разными регуляторами; конфликт интересов и самоподтверждение запрещены. Подтверждённая версия больше не продаётся.
- Добавлено распределение денег компании по зафиксированному реестру держателей долей с сохранением первоначального капитала и историей выплат. Это не полноценный дивиденд из проверенной прибыли.
- Добавлены приватные запросы денег с согласованным платежом, отменой, отказом, сроком, лимитами и уведомлениями.
- Добавлены три адаптивных раздела, retry с исходным UUID, API/OpenAPI, сверки, live smoke и скрипт проверки нулевых расхождений. Миграции 0001–0019 не изменены.
- Браузерные тесты с fixtures пройдены; Rust, PostgreSQL, Docker, живые расчёты и APK/IPA не проверены.

# v0.14.0

- Добавлена первая версия виртуального ATM: реестр, личный кошелёк, ограничение запаса, дневной лимит, снятие/возврат, неизменяемая история, маркированные TXT-чеки.
- Добавлена смена пароля с проверкой текущего пароля, атомарным отзывом сессий и API-ключей, проверкой актуальности хеша при входе и событием аудита.
- Добавлена CSV-выписка личных банковских проводок, без чужих данных и с постоянной маркировкой симуляции.
- Добавлена миграция 0019, OpenAPI, интерфейсы, тесты и документация. Без новых зависимостей и переменных окружения.
- Браузерные проверки с fixtures; серверная компиляция и живой SQL не проверены.

# v0.13.0

- Активные сессии: публичные UUID, журнал успешных входов и ручных завершений, отзыв одной/всех остальных сессий.
- API-ключи разработчиков: отдельный формат `vdev_`, хеширование, срок, ограничение количества, одно read-only разрешение, отзыв, изоляция от токенов сессий и касс.
- Начальная Telegram Owner Console: команды чтения сводной диагностики, числовой allowlist, отключена при пустой/ошибочной конфигурации.
- Обновлены веб-банк, OpenAPI, документация и тесты.
- Серверная компиляция и живой SQL не проверены.

# v0.12.0

- Added terminal-scoped credentials, owner issuance/rotation/revocation, audit events and migration 0017.
- Added scoped POS API, independent web terminal with idempotent retry, capture/cancel, and explicitly non-fiscal browser receipt.
- Added Rust terminal SDK/CLI and locally packaged Tauri 2 read-only client source with Rust in-memory session.
- Added OpenAPI routes, fixture UI tests, live smoke scenarios and build documentation.
- Browser tests passed; Rust/SQL/Docker/Android/iOS are unverified. No APK/IPA or real hardware support.

# v0.11.0

- Added: private notification inbox and unread state over committed journal/support records.
- Added: Luma Market cashback 2%, max 10 VLR per UTC day, seven-day claim window; funded by seller revenue and idempotent by receipt.
- Added: optional Rust Telegram long-polling bot, two-sided five-minute linking, read-only balance/unread commands, unlink and audit.
- Added: developer portal and partial OpenAPI 3.1 document (8 routes).
- Added: migration 0015/0016, browser fixtures, live smoke and ledger reconciliation.
- Fixed: outdated version label on landing, preserved design and all existing migrations.
- Not verified: Rust build, PostgreSQL, Docker, real Telegram Bot API. Insurance, Mini App, owner console, push, SDK and sandbox remain open.

# v0.10.0

- Added: fixed-price company share issuance, primary and secondary offers, holdings, atomic settlement, reservation and cancellation; partial support workflow with private tickets and scoped agents.
- Added: migrations 0013 and 0014, REST routes, responsive screens, browser fixtures, live smoke scenarios and reconciliation queries.
- Fixed: narrow header overflow; reconciliation of company and treasury balances includes new fees and primary proceeds.
- Validation: browser and static checks; Rust/PostgreSQL/Docker live checks still pending. No full stock exchange or global admin.

# v0.9.0

- Кабинет учредителя банка, приглашения и отзыв сотрудников, роли аналитика и менеджера продуктов.
- Агрегированный VLR-баланс, сверка книги, лицензии и первоначальный капитал.
- Версионируемые черновики продуктов, архив, журнал управления, scoped API.
- Браузерные fixture-проверки; live smoke добавлен, не запущен.
- Биржа активов, новые валютные зоны и публикация продуктов остаются в backlog.

# v0.8.0

- Параметры политики трёх ЦБ, история версий, роли и двухстороннее одобрение.
- Изолированная эмиссия/изъятие, лимиты, сверка резервов, публичные агрегаты.
- Новые HTTP-маршруты, веб-кабинет, тесты. Браузерные fixture tests пройдены, Rust/SQL не проверены.

# v0.7.0

- Вклады, кредиты, магазин NPC, задания с резервом оплаты.
- Миграция 0010, новые HTTP-маршруты и браузерные экраны.
- Документация, тесты сценариев и сверка Ledger. Live PostgreSQL/Rust не проверены.

# 0.6.0 — Валютная биржа и ценовой ориентир

- VLR как ориентир покупательной способности USD, серверные примеры цен без внешней конвертации.
- Мультивалютные счета Velora, генезис и обеспеченная NPC-ликвидность двух пар.
- GTC/IOC, price-time, частичные исполнения, self-trade prevention, резервы, PvP, отмена, idempotency.
- API стакана, сделок, OHLCV, заявок; новый раздел в текущем дизайне.
- Браузерные fixture tests пройдены; SQL/Rust ещё не проверены.

# 0.5.0 — Регулятор и межбанк

- Игровая роль регулятора, одобрение/отказ с причиной и запретом самопроверки.
- Активация депозитного банка, собственная книга, резервный актив и соответствующее обязательство ЦБ, капитал.
- Счета в активных банках, атомарные VLR-переводы RTGS, ежедневный грант из отдельного фонда.
- Новые веб-экраны, сверка резервов, интеграционные сценарии. Браузерные fixture tests пройдены, реальный SQL/Rust не проверен.

# 0.4.0 — Velora Pay

- Торговые точки, терминалы, платные регистрации.
- Платёжный автомат, резерв и возврат, expiration job, события и outbox.
- Новые веб-экраны в существующей стилистике, API и тесты.
- Серверная компиляция и живой SQL остаются непроверенными.

# v0.3.0

- Миграция 0005: реестр лицензий, выпуск/заморозка/закрытие тестовых карт с версиями и аудитом; взносы и выплаты компаний с раздельным балансом и журналом.
- Миграция 0006: платные заявки на учреждение банка, резерв капитала и залога, отмена с возвратом резервов; одобрение ещё не реализовано.
- Реальные веб-экраны карт, операций компании, заявок и реестра. Главный экран сохранён в утверждённой стилистике, карточный продукт и навигация обновлены.
- Расширены browser fixture tests, live smoke и сверка журнала. Rust/PostgreSQL не запускались.

# v0.2.0

- Переработан адаптивный веб-банк по референсу владельца: светлая и тёмная темы, мобильная плавающая навигация, крупный баланс, история, фильтр.
- Платное учреждение компаний: миграция 0004, API, отдельный капитал, сбор, проверка версии тарифа, идемпотентность, outbox, личный список.
- Browser fixture tests и новые интеграционные тесты для запуска с PostgreSQL. Backend не собран в текущей среде.

# Changelog

## 0.1.0 — Foundation
- Workspace backend + money, PostgreSQL migrations with registry/genesis, double-entry and narrow runtime permissions.
- Source for registration, login/logout, account/history, internal VLR transfers, transaction/outbox events.
- Responsive landing and web bank, light/dark theme, catalog, confirmation and error/retry states.
- Compose/Coolify setup, test scripts and requirements traceability.
- No compiled artifacts yet. Rust/DB/Compose validation pending; see docs/VALIDATION.md.
