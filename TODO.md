# TODO — полный охват исходного ТЗ

Статусы: **частично** = написана часть исходников, но критерий полного раздела не выполнен; **открыто** = ещё не реализовано. Никакой раздел не отмечен завершённым. Приоритет P0 — корректность/безопасность и зависимости, P1 — продуктовые возможности, P2 — расширение и полировка. Этапы соответствуют §40 исходного ТЗ; работа может идти параллельно при соблюдении зависимостей.

## SQLite candidate 9 (текущий)

- [x] Перенести 12 оставшихся PostgreSQL fixture smoke-сценариев в SQLite runner; сохранить исходные сценарии отдельно.
- [x] Read-only проверка Ledger, SQL prepare contract, изолированные test fixtures, миграция 0016 и восстановление нескольких security/Mini App API error contracts.
- [ ] P0 собрать Rust и выполнить все 22 live HTTP smoke без skips; подтвердить response/status parity, Rust-тесты Telegram и scheduler.
- [ ] P0 полноценный импорт всех доменных данных PostgreSQL с верификацией и rollback; Docker, real Telegram, native builds; только затем снять development gate.

## SQLite candidate 8 (история)

- [x] Source-level switch default workspace, Docker and Compose to SQLite, explicitly archived PostgreSQL rollback sources and 26 migrations preserved.
- [x] HTTP route adapter, 137 declarations / 107 API paths, reporting/CSV/governance, Telegram/owner diagnostics, durable scheduler source, private explicit database initialization and new QA runner.
- [x] Read-only ledger reconciliation and source export; tests for mismatches. **Not a data importer.**
- [ ] P0 actual Rust build and tests (including prior Rust modules), compare API responses/status/error codes, fix compile and runtime defects; port all 12 legacy PostgreSQL-only HTTP fixtures, run all 22 scenarios without skips. Validate financial invariants and idempotency.
- [ ] P0 complete legacy data import with explicit mapping, full domain rows and historical events, verified backup/restore, permissions, reconciliation, upgrade and rollback; then approve production mode, Docker and real Telegram QA. Never discard historical data or auto-create a new bank on a path mistake.

## SQLite preview 7 (история)

- [x] Исходники bank applications, approval/rejection/cancellation, three-book activation, deposit licensing and regulator queue.
- [x] Исходники bank management roles, invitations, versioned draft/archive, owner/analyst/product_manager projections, audit/replay.
- [x] Исходники CB policy, proposals/review/history, daily issuance cap, isolated issuance/withdrawal in VLR/NVA/ELN, public reserve statistics and privacy threshold.
- [x] Исходники funded FX markets/wallets/hold/release, price-time matching and IOC/GTC, self-trade cancellation in Rust, PvP, partial fills, price improvement, book/candles/watchlist, private orders.
- [x] Исходники share issuance/primary/secondary fixed-price offers, DvP, distributions from excess capital and immutable snapshot; backup reconciliation for all new domains.
- [ ] P0: replace the active HTTP repository layer and background worker with SQLite, preserve exact response/status/error contracts, Telegram owner status, filtered reports/history/export, complete workspace/extension snapshots, scoped governance and route-level throttling. Compile and run Rust tests. Full import of existing PostgreSQL data with historical identifiers/allocations, reconciliation, recovery, then SQLite-only Compose/env and remove active PostgreSQL dependencies. No half-switched production runtime.
- [ ] Verify all new and old Rust wrappers with actual Cargo, including cross-bank/FX, role enforcement, replay and transaction rollback. SQL tests alone do not prove these wrappers.

## SQLite preview 6 (история)

- [x] Исходники восьми SQLite domain blocks: вклады, кредиты, daily grants, shop, jobs, cashback, recalls, purchase insurance. SQL triggers, dynamic configuration, ledger events, private reads, backup reconciliation.
- [x] Callable maturity/expiry routines for savings/jobs/protection; Rust integration scenario written (NOT RUN).
- [ ] Полный паритет ошибок API, подключение этих модулей к HTTP и job scheduler, runtime проверки. Regulator roles currently require trusted provisioning; management/establishment still missing. No production SQLite runtime.
- [ ] P0: bank establishment, licensing/reviews, bank management, central bank monetary policy, FX and securities/distributions, remaining report/API parity and durable worker, data import and full cutover.

## SQLite preview 5 (история)

- [x] Исходники Velora Pay: versioned fees, merchant/terminal registration, private list/detail, payment creation, card authorization, hold/capture/cancel/expire/refund, idempotency, ledger and event audit.
- [x] Исходники POS: token hash, scope, credential rotation and revoke, device commands and audit.
- [x] Исходники ATM: виртуальный кошелёк, capacity/daily limit, withdraw/deposit, snapshot, idempotency and audit.
- [x] 43 новых SQL-теста, backup/upgrade; Rust integration source (NOT RUN).
- [ ] P0: bank establishment and regulator/management/CB policies; grants, deposits/loans/jobs/shop, FX, securities, insurance and loyalty; durable jobs, full read-model/API parity, Rust/HTTP validation and safe data import/cutover. No production SQLite runtime yet.

## SQLite preview 4 (история)

- [x] Исходники компании: versioned quote, atomic formation, funded fee/capital, founder movements, idempotency, scoped reads.
- [x] Исходники карты: issuance, license/cap, state version, event audit, scoped Mini App projection.
- [x] Исходники запроса денег: create/pay/decline/cancel, exact amount, limits, expiry, private detail/list, notification projection, atomic settlement and replay.
- [x] 38 SQL-тестов, backup domain reconciliation and upgrade. Rust tests written, NOT RUN.
- [ ] P0: SQLite-only Rust/HTTP build, complete product parity, existing data import, cutover and removal of PostgreSQL from active deployment. Card payment network, bank licensing, FX, economy, investment and insurance remain open; see docs/SQLITE_PORT.md.

## SQLite preview 3 (история)

- [x] Исходники auth/MFA: Argon2id, лимит хеширования, login, TOTP/AES-GCM, enrollment/cancel, одноразовые recovery, смена/отключение, password change, step-up, developer API keys.
- [x] Исходники support/inbox: приватные тикеты, назначение/освобождение, закрытие/ответ, idempotency, уведомления из Ledger и support.
- [x] Исходники Telegram linking/consent/replay/session lifecycle, Mini App home/history/notifications; cards и HTTP-бот ещё не подключены.
- [x] Обобщённый многокнижный SQLite Ledger с целочисленными парами, атомарным RTGS, reserve reconciliation, открытием лицензированного VLR-счёта, общей историей, заметками и backup.
- [x] 45 новых SQL-тестов (106 SQLite, 166 Python всего); статические проверки. Rust integration tests написаны, NOT RUN.
- [ ] Полный паритет и переключение основного сервера: весь HTTP, импорт/сверка существующей БД, банк/компании/лицензирование, гранты, валюты/FX, карты/POS/ATM, вклады/кредиты, CB/management, инвестиции, insurance, запросы денег, jobs, все API и тесты.
- [ ] Полностью убрать PostgreSQL из рабочего Docker/Compose/env/tooling только после успешного cutover. `scripts/sqlite-cutover-check.py` пока возвращает 1.

## SQLite preview 2 (поверх 0.22.0)

- [x] Исходники SQLite planning/workspace: бюджеты, контакты, заметки, экспорт, категории, шаблоны, собственные счета/история/квитанции, каталог, проверка получателя. 27 SQL-тестов PASS. FX watchlist и money request detail не перенесены.
- [x] Исходники SQLite управления сессиями: публичные ID, история, лимит, отзыв, rate limit и очистка. 9 SQL-тестов PASS. Login/MFA не перенесены.
- [x] Online backup SQLite с проверкой Ledger, 4 теста; генератор двух доменов, 2 новых теста. Rust всё ещё NOT RUN.
- [ ] Полный перенос всех денежных процедур, FX, RTGS, карты, вклады, кредиты, инвестиции, страхование, компании, auth/MFA/Telegram, jobs, импорт и верификация. Удаление PostgreSQL из рабочего Compose только после паритета.

## Переход на SQLite (после 0.22.0)

- [x] Экспериментальный SQLite core: VLR genesis, регистрация, грант, атомарные переводы, сессии, outbox. 21 живой SQL-тест PASS; Rust NOT RUN.
- [ ] P0: компиляция SQLite crate, весь auth/MFA/API, перенос доменных процедур и multi-leg Ledger, безопасный импорт данных, полные smoke, затем переключение Compose. Старый PostgreSQL backend не удалять до полного паритета.
- [x] Генерация приватного .env для одного домена и инструкция arnos.dev.

## Инкремент 0.22.0

- [x] Источники GitHub manual CI и local CI runner; независимые этапы, lockfile, отчёт, проверяемые артефакты, опциональный strict и Docker live. 54 Python tests PASS, CI без cargo завершился ошибкой корректно.
- [x] Проверки manifest исходников, известных форматов секретов, SHA всех артефактов и lockfile, идентичности исходников при сборке, deploy preflight; panel environment allowlist и удаление старых бинарников перед сборкой, исключения Docker QA и Git.
- [x] Обновление короткой инструкции и подготовка локальной истории Git (baseline v0.21 + feature v0.22). Проверка удалённого репозитория: пустой, право push есть, direct Git DNS недоступен.
- [ ] P0: импортировать полный bundle, открыть PR, запустить manual Actions после включения workflow в default branch; реальная Rust компиляция, lockfiles, PostgreSQL, upgrade, Docker, Telegram. Не отмечать эти проверки PASS до фактического запуска. Hydrodactyl 1 CPU/2 ГБ/5 ГБ по-прежнему отдельная целевая среда.
- [ ] Все продуктовые и технические пункты ниже остаются открытыми.

## Инкремент 0.21.0

- [x] Исходники низкоресурсного panel runner: one-job, lockfile, сборка, tests, контроль диска, manifest, native disposable PostgreSQL 17, повтор миграций, smoke/Ledger, Telegram trial; 22 unit tests Python PASS, реальный build NOT RUN.
- [x] Исходники Telegram transport hardening: getMe/webhook preflight, 401/403/409/429, bounded response, sanitized diagnostics, scoped commands, delivery marker. Rust/actual Telegram NOT RUN.
- [x] Настраиваемые DB pool/password slots, короткая инструкция запуска `QUICKSTART.md`, SHA-256 всех 26 миграций.
- [ ] P0: подключение к выделенному Hydrodactyl, Rust build/lockfile, реальные PostgreSQL 17 tests, upgrade/backup/restore, Docker, Telegram commands и native. Не превышать 1 CPU/2 ГБ/5 ГБ, не использовать рабочие БД. DNS в текущей среде блокирует доступ. Все продуктовые пункты ниже остаются.

## Инкремент 0.20.0

- [x] Исходники 0026: opt-in TOTP, AES-GCM, 10-minute pending, atomic replay guard, recovery codes, rotate/disable, сессионный отзыв и аудит; SQL/Rust NOT RUN.
- [x] Вход и смена пароля с MFA, developer-key issue и Mini consent step-up, revoke старых SQL grants. Веб-настройка и Tauri login — browser fixtures PASS, backend/native NOT RUN.
- [x] Изолированные HTTP/ACL/concurrency smoke source, RFC vectors, независимый build-check runner, обновлённый статус и OpenAPI.
- [ ] P0: компиляция Rust, lockfiles, миграции 0001–0026, clean/upgrade 0.19→0.20, actual DB privilege/replay/concurrency checks, backup+restore ключа и БД, все smoke/Ledger, Docker/Coolify, native и Telegram live.
- [ ] MFA: QR provisioning, ключевая ротация/HA vault, проверка recovery policy при потере authenticator и кодов, step-up остальных рискованных операций и POS, security event coverage, distributed rate limits; secure storage, email/passkeys/reset и оставшиеся пункты.

## Инкремент 0.19.0

- [x] Исходники 0025: Telegram Mini App read-only, HMAC/TTL/replay, отдельная scoped session, linked opt-in с password step-up, revoke/cleanup/cap/audit. SQL/Rust NOT RUN.
- [x] Веб: consent/password confirmation/revoke/disable и история доступа; Mini App: отдельная страница, 4 read-only views, explicit entry/logout, темы и responsive; Chromium fixtures PASS.
- [x] Tauri CRUD получателей/шаблонов/бюджетов, пагинация, консервативный retry guard и исправление 401; fixtures PASS, native NOT RUN.
- [x] Исходники SQL smoke, HMAC unit tests, OpenAPI, baseline SHA всех 24 прежних миграций, версионирование Docker; static PASS.
- [ ] P0: компиляция Rust, lockfiles, миграции 0001–0025, чистая установка и upgrade 0.18→0.19, DB grants, live smoke/concurrency/Ledger, Docker/Coolify, реальный Telegram, native сборка.
- [ ] Mini App полноценные регистрация, привязка, операции, step-up, parity; TOTP, recovery/secure storage, QR, регулярные переводы, новые валютные зоны и ЦБ, external outbox и весь остальной backlog. См. [актуальный статус всех 42 разделов](docs/PROJECT_STATUS_RU.md).

## Инкремент 0.18.0

- [x] Исходники 0024: хранимые платёжные шаблоны, FX watchlist, приватные квитанции по проводкам, lookup конкретного запроса по session/participant. SQL NOT RUN.
- [x] Веб: шаблоны с обычным подтверждением перевода, избранные пары, JSON-квитанция, адресная ссылка без автосписания. Browser fixtures PASS.
- [x] Tauri: Rust draft и retry существующего `/transfers` (неизменяемый payload/key в памяти); контакты/шаблоны, история/квитанция, запросы, рынки/стакан/избранное/заявки, notification mark, freeze/unfreeze, отзыв сессии, навигация. Browser Tauri fixture PASS; native build NOT RUN.
- [x] Новые disposable workspace smoke, browser сценарии, OpenAPI, baseline SHA всех 23 прежних миграций; static и fixture PASS.
- [ ] P0: компиляция Rust, lockfiles, миграции 0001–0024, чистая установка и upgrade 0.17→0.18, права DB, live smoke и concurrency, Ledger, Docker/Coolify, native сборка. Сохраняется полный накопленный P0 долг.
- [ ] TOTP/step-up, secure storage, безопасное восстановление idempotency после restart, QR и hosted checkout, регулярные переводы, публично безопасная проверка подписанных документов/PDF, создание/оплата запросов в mobile, mobile FX торговля, расширение mobile CRUD, новые валютные зоны/ЦБ, Telegram Mini App и внешний Outbox. Полный backlog ниже.

## Инкремент 0.17.0

- [x] Исходники 0023: приватные бюджеты и gross debit за месяц UTC, раздельные валюты/типы, адресная книга, заметки и категории, точный preview получателя, JSON-экспорт метаданных.
- [x] Веб-интерфейс личных финансов, пагинация и поиск загруженных заметок, отображение бюджета и переход к существующему переводу. Browser fixtures PASS.
- [x] Исходники локального Tauri read-only bridge и разделов аналитики, бюджетов, уведомлений, карт, тема, freshness/session reset. Browser fixture PASS, native build NOT RUN.
- [x] Добавлены disposable planning smoke, браузерный сценарий, OpenAPI, baseline SHA всех 22 прежних миграций; static и fixture PASS.
- [ ] P0: реальная компиляция Rust, lockfiles, все 23 миграции, чистая установка и upgrade 0.16→0.17, права DB, live smoke и concurrency, Docker/Coolify, native сборка. Сохраняется полный накопленный P0 долг.
- [ ] Бюджеты/категории: backend поиск, правила автокатегоризации, календарь и произвольные периоды, net расход с учётом возвратов, пользовательские категории бюджетов, история и уведомления. Адресная книга для межбанка, шаблоны, QR/links и регулярные переводы. Не считать подразделы полностью реализованными.
- [ ] TOTP, Telegram Mini App, новые валютные зоны/ЦБ, полноценная внешняя доставка Outbox, mobile secure storage/биометрия и паритет. См. полный backlog ниже.

## Инкремент 0.16.0

- [x] Исходники core register/transfer/logout/cleanup, сессии ≤10, revoke raw grants, миграция 0021.
- [x] Исходники миграционного one-shot, runtime checksum gate, SIGTERM, request ID.
- [x] Исходники DB-local durable jobs, backoff, dead-letter/audit и read-only owner diagnostics, миграция 0022. Не внешний outbox.
- [x] Личная аналитика: фильтры, история с cursor, сводка валют/типов/дней, CSV без тихого усечения; браузерный fixture PASS.
- [x] Изолированный live runner, расширенные сверки и тесты; запуск НЕ выполнен из-за отсутствия Docker/PostgreSQL/Rust.
- [ ] P0: компиляция всего workspace, root/mobile Cargo.lock, PostgreSQL 17 migrations 0001–0022, чистая установка и upgrade, grants, live smoke, scheduler crash/concurrency/failure, SQL-сверки, Docker, Telegram, mobile; не считать исходники завершением.
- [ ] Полноценный внешний durable outbox, step-up/TOTP, anti-farm/proxy trust, Telegram Mini App, новые валютные зоны, QR/payment links, бюджеты/категории, паритет мобильного клиента.

## Инкремент 0.15.0

- [x] Исходники страхования покупок: котировка, версия, премия, лимит, резерв, срок, оформление, однократное покрытие чека, список полисов, подтверждение события, выплата, освобождение резерва.
- [x] Исходники двухстороннего отзыва товара: заявка регулятора, подтверждение/отказ вторым, проверка конфликтов, запрет продажи версии, история.
- [x] Исходники распределений по долям: сохранение первоначального капитала, snapshot держателей, сумма за долю, атомарные выплаты, история получателя и эмитента, Ledger.
- [x] Исходники запросов: создание без списания, подтверждение точной суммы, отказ/отмена, срок, лимиты, приватный список и уведомления.
- [x] UI, retry, OpenAPI, сверки, интеграционные сценарии и скрипт fail-on-discrepancy. Браузерные тесты fixtures пройдены.
- [ ] P0: компиляция Rust, миграция 0020, живые тесты, проверка гонок, изоляции и полномочий, сверка Ledger, аудит прежних функций.
- [ ] Полноценные страховщики, лицензии, независимые книги, дополнительные страховые случаи, споры и апелляции; полноценный P&L, подтверждённая прибыль, корпоративные голосования; запросы между другими банками, QR, ссылки, групповые сборы. Telegram Mini App, новые валютные зоны и TOTP остаются открытыми.

## Инкремент 0.14.0

- [x] Исходники ATM: реестр демонстрационного устройства, личный фонд, ограничение кассы, суточный лимит, два направления расчёта, идемпотентность и журнал.
- [x] История ATM, маркированный TXT-чек, вход в раздел через `/atm` или навигацию веб-банка.
- [x] Смена пароля с Argon2, проверкой старого хеша, отзывом сессий/API-ключей, ограничением попыток и аудитом; проверка хеша в момент выдачи сессии.
- [x] CSV-выписка по личным счетам: до 1000 записей, UTC, точные суммы, маркировка и авторизация.
- [x] API, документация и сценарии проверки; браузерные проверки с fixtures.
- [ ] P0: компиляция Rust, миграция 0019, живые HTTP-тесты и сверка; проверка гонок авторизации на живой БД.
- [ ] ATM: аппаратный/самостоятельный клиент, ключи устройств, инкассация, отдельная модель наличности ЦБ, переводы между кошельками. Выписки: диапазон, пагинация, PDF, проверка подлинности. Авторизация: TOTP, восстановление, passkeys, step-up.
- [ ] Страхование, Telegram Mini App, новые валютные зоны и дивиденды остаются открытыми.

## Инкремент 0.13.0

- [x] Исходники списка сессий, UUID, истории входов/завершений, отзыва сессий и очистки истории.
- [x] Исходники scoped ключей разработчиков: только собственные счета/история, одноразовый секрет, срок, отзыв и UI.
- [x] Исходники read-only Telegram Owner Console: отдельный числовой allowlist, личный чат, rate limit.
- [x] OpenAPI, браузерные тесты и live HTTP сценарии.
- [ ] Сборка Rust, исполнение миграции 0018, проверка HTTP и реального Telegram.
- [ ] Step-up при выпуске ключей/отзыве сессий, TOTP, восстановление, входы с ошибками и устройства, аудит ключей, per-key rate limit, sandbox.
- [ ] Telegram Mini App, owner callback/step-up, durable owner audit, страхование, банкоматы, новые валютные зоны и дивиденды.

## Инкремент 0.12.0

- [x] Исходники: отдельные ключи POS с хешированием, 30 дней, одноразовое отображение, выдача/ротация/отзыв, защита от устаревшей версии, аудит, запрет доступа к личному API и чужой кассе.
- [x] Исходники: scoped device API, создание счёта, повтор с тем же UUID, список, статус, списание резерва, отмена, без возвратов с устройства; существующий Ledger.
- [x] Исходники: `/terminal`, экран подключения, касса, ручная передача UUID покупателю, печать нефискального чека через браузер.
- [x] Исходники: Rust Terminal SDK/CLI, HTTPS и HTTP loopback, проверка суммы/UUID, без redirect.
- [x] Исходники: отдельное локальное приложение Tauri 2, вход, просмотр счетов и истории, выход, токен только в памяти Rust, фиксированный HTTPS origin, сборочные инструкции.
- [x] Chromium fixtures для кассы и мобильного UI, старые сценарии, OpenAPI preview, live smoke и сверка (live не исполнены).
- [ ] P0: компиляция Rust, lockfiles, миграции 0001–0017, live smoke, проверка SQL и Docker, сборка/проверка Tauri на Android и iOS.
- [ ] Активационные коды устройства, QR, драйвер термопринтера, NFC только собственных меток, смены кассиров, ATM, аппаратные испытания, полноценный rate limit и key lifecycle.
- [ ] Мобильный функциональный паритет, Android APK, iOS, secure storage, биометрия, push, QR, offline/stale, нативные жесты; глобальная админка только в Telegram, Mini App, страхование, API-ключи общего назначения, новые валютные зоны и фондовый matching остаются открытыми.

## Инкремент 0.11.0

- [x] Исходники: приватная лента из Ledger и ответов поддержки, 30 дней, непрочитанные, отметки одного/всех, UI и badge.
- [x] Исходники: Velora Rewards для Luma Market, версионированный тариф, окно 7 дней, ограничение 10 VLR/UTC, выплата из выручки, атомарность, защита от повторной выплаты, история и UI.
- [x] Исходники: опциональный бот Rust, private chat, `/start`, `/help`, `/balance`, `/notifications`, `/link`, таймауты и backoff; токен из env.
- [x] Исходники: двухэтапная привязка, хеш одноразового токена, 5 минут, уникальность Telegram ID, подтверждение в банке, отзыв, журнал и очистка.
- [x] Исходники: портал `/developers`, OpenAPI preview 8 маршрутов, ссылка с лендинга, адаптивность.
- [x] Chromium fixture tests, синтаксис JS/Python/YAML/TOML/JSON, новые live smoke и сверки (не исполнялись).
- [ ] P0: компиляция Rust, Cargo.lock, проверка всех 16 миграций на PostgreSQL, live smoke и проверка Bot API с тестовым токеном.
- [ ] Внешняя доставка уведомлений, outbox worker, preferences, email/push, более полная лента событий, retention.
- [ ] Telegram Mini App с проверкой initData, login/registration, меню/callback state, step-up, Owner Console; не включать финансовые команды до проверки.
- [ ] Лояльность: категории, cashback Velora Pay и отзыв при refund, подписки, баллы, антифрод.
- [ ] Страхование: лицензия, фонд, полисы, проверяемые страховые случаи, урегулирование и выплаты; не выдавать заглушки за готовый продукт.
- [ ] Developer API keys/scopes, webhook delivery, SDK, изолированная песочница.
- [ ] Android/iOS, терминалы, новые валютные зоны, полноценная фондовая биржа.

Визуальное направление: по явному указанию владельца используем утверждённый первый мобильный финтех-референс; исторический текст ТЗ про Unslop сохранён без изменения как исходный документ, не навязывается при разработке.

## Инкремент 0.10.0

- [x] Исходники: платный выпуск виртуальных долей компаний, версия сбора, реестр, портфель и резервы.
- [x] Исходники: первичные/вторичные предложения, частичная покупка, атомарный расчёт VLR и долей, отмена, проверка общего выпуска, история и UI.
- [x] Исходники: обращения, переписка, закрытие, отдельная роль поддержки, минимальная очередь, назначение и возврат, идемпотентность, UI.
- [ ] Живые тесты Rust/PostgreSQL, Cargo.lock, миграции 0013–0014, concurrency и аудит.
- [ ] Биржа активов с matching, брокеры, графики, дивиденды, облигации, фонды, права акционеров, P&L и отчётность, новые валютные зоны.
- [ ] Категории, SLA, эскалация, приватность/удаление, уведомления, привязка тикета к платежу и арбитраж; Telegram, Android/iOS, страхование, разработчики и терминалы.

## Инкремент 0.9.0

- [x] Исходники: кабинет активированного банка, разграничение владельца/аналитика/менеджера, приглашения, согласие, отказ, отзыв, версионирование.
- [x] Исходники: баланс VLR из Ledger, активы, обязательства, капитал, резервы, депозитные счета, сверка и лицензии.
- [x] Исходники: первоначальная доля учредителя, черновики продуктов, редактирование, архив, аудит, идемпотентность, UI.
- [ ] Rust, PostgreSQL, Cargo.lock, live management smoke и миграция 0012 на чистой БД/обновлении.
- [ ] Полноценный P&L, публикация продуктов новых банков, кадровые зарплаты, брендинг, доли нескольких акционеров, ценные бумаги и биржа активов, новые валютные зоны.

## Инкремент 0.8.0

- [x] Исходники: отдельная политика трёх ЦБ, ставки, коридор, ориентир резервов, версия и история.
- [x] Исходники: роли инициатора/утверждающего по ЦБ, предложения, запрет самопроверки, идемпотентность и аудит.
- [x] Исходники: изолированный фонд эмиссии, выпуск/изъятие, лимит UTC, две связанные книги, сверка резервов.
- [x] Агрегаты, подавление малых групп, мониторинг банков, API, адаптивный кабинет, браузерные проверки.
- [ ] Проверить Rust, Cargo.lock, миграцию 0011, live smoke, конкурентность, обновление с v0.7.0.
- [ ] Новые валютные зоны и платные заявки, полноценный надзор и расчёт нормативов, операции открытого рынка, распределение ликвидности, интеграция ставок с тарифами, статистика инфляции, кабинет владельца коммерческого банка и биржа активов.

## Инкремент 0.7.0

- [x] Исходники: версионированные вклады, прогноз процентов, резерв тела/процентов, досрочное закрытие, выплата при сроке.
- [x] Исходники: кредитный актив, фиксированная плата, частичное/полное погашение, просрочка, лимит и резервный пол.
- [x] Исходники: NPC-магазин, цены VLR, запасы, покупки, чеки.
- [x] Исходники: задания компаний, резерв оплаты, принятие, сдача, оплата, отмена, обработка сроков.
- [x] Экраны веб-банка, browser fixture tests, live smoke и сверки (live не запущены).
- [ ] Проверить миграцию 0010 на чистой БД и обновлении с 0.6.0, Rust, повторный запуск jobs, сверку всех проводок.
- [ ] Полноценный кредитный скоринг и P&L, накопительные счета, графики платежей, резервы потерь, дефолт, капитал банка, мультивалютные продукты.
- [ ] Инвентарь игрока, пользовательские магазины, возвраты, интеграция с Velora Pay, доказательства выполнения и арбитраж, зарплатные проекты.

## Инкремент 0.6.0

- [x] VLR: ориентир покупательной способности USD и каталог примерных цен (без реального курса).
- [x] Счета NVA/ELN, генезис ЦБ, NPC-инвентарь и котировки, две валютные пары.
- [x] Исходники GTC/IOC, price-time, частичные исполнения, запрет самоторговли, отмена.
- [x] Резерв buy/sell, улучшение цены, атомарный PvP, проверка залога, идемпотентность.
- [x] Стакан, история, OHLCV API, приватный список заявок, UI, валюта в истории и отображение резерва.
- [x] Browser fixture tests нового и старого UI; добавлены live smoke и SQL сверки.
- [ ] Проверить SQL 0009 на PostgreSQL, весь Rust и live smoke; Cargo.lock.
- [ ] Перенос matching в Rust, WS, свечной график, комиссия, FOK/stop, TTL, риск, пополняемый маркет-мейкер, межбанк и платный листинг.
- [ ] Полноценные магазины с ценами в VLR, работа/зарплаты и экономическая калибровка.

## Инкремент 0.5.0

- [x] Исходники роли игрового регулятора, решений с причинами, запрета самопроверки.
- [x] Исходники активации банка и отдельной книги, перемещения резервов ЦБ, депозитной лицензии.
- [x] Исходники открытия счетов и RTGS для VLR, сверки связанных резервов.
- [x] Исходники ежедневного гранта из предварительно профинансированного фонда.
- [x] Веб-экраны каталога банков, переводов, прогрессии и регулятора; браузерные fixture tests.
- [ ] Проверить миграцию 0008 и полный набор live smoke; Cargo.lock, компиляция, production hardening.
- [ ] Мультивалютное ядро, обеспеченная ликвидность NVA/ELN, matching engine и спотовая биржа.
- [ ] Полноценные рабочие контракты, кооперативный капитал, антифарм, капитализация, риск и надзор, роли банка, клиринг, межбанковские займы, multi-bank UI и продукты.

## Инкремент 0.4.0

- [x] Исходники платной регистрации торговых точек и логических терминалов.
- [x] Исходники платёжных намерений, карточного резерва, capture, отмены, полной компенсации, истечения и job.
- [x] Веб-банк: эквайринг, выставление и оплата счёта, история и отдельный резерв; browser fixture test.
- [ ] Проверка SQL 0007, live API, гонок и истечения на PostgreSQL; Cargo.lock и компиляция.
- [x] Базовый регулятор, активация банка и ежедневный грант добавлены в 0.5.0; расширения остаются в backlog.
- [ ] Терминальный SDK, устройство/ключи, QR, API торговца, частичные возвраты, комиссии и клиринг, dispute, webhook.

## Инкремент 0.3.0

- [x] Исходники карт, статусы, три дизайна, версия при обновлении, owner scope, проверка лицензии, аудит.
- [x] Исходники операций компаний: взнос владельца и выплата с отдельного счёта, идемпотентность, журнал.
- [x] Исходники платной заявки на банк и отмены, отдельные резервы, реестр стартовых лицензий.
- [x] Веб-экраны и browser fixture tests.
- [ ] Проверить миграции 0005–0006 и products_smoke на живой БД.
- [ ] Следом: полноценный регулятор, соучредители, активация банка, собственная книга банка и резервные счета ЦБ; общий механизм holds и расчётов.
- [ ] Карточный процессинг: payment intent, авторизация, резерв, capture, возвраты, merchants, расчёты; срок/токенизация и прочие требования §14–16.
- [ ] Механики заработка и прогрессии, чтобы учреждение банков стало доступным обычным игрокам без тестового финансирования.

## Инкремент 0.2.0

- [x] Исходники нового адаптивного интерфейса и browser fixture tests.
- [x] Исходники платного учреждения компании, отдельного капитала, версии тарифа, идемпотентности и owner-scoped списка.
- [ ] Проверить миграцию 0004 и companies_smoke с живой БД; независимый ledger компаний/казначейств, расходование капитала, роли, заявки, залоги, TTL, периодические сборы.

## Ближайшая очередь

- [ ] F-001: Cargo.lock, cargo fmt, clippy, unit tests, Docker build, исправление всех ошибок (P0; зависит от среды; приёмка: зелёные команды).
- [ ] F-002: Запуск чистой PostgreSQL, smoke, проверка runtime privileges, race и повторный запуск seed (P0; F-001; приёмка: все assertions, пустая сверка).
- [ ] F-003: Отделение migration credentials, trusted proxy rate limits, auth audit/email, устойчивое восстановление pending transfer (P0; F-002; security tests).
- [ ] F-004: Holds, idempotent jobs/outbox worker, компенсирующие операции, многокнижные проводки (P0; F-002; invariants).
- [ ] F-005: Реестр лицензий, котировки и оплата заявок, капитал/залог, учреждение банка, резервные счета и межбанк (P1; F-004; сценарии §37.2–4).
- [ ] F-006: Внутренняя карточная сеть и terminal emulator (P1; F-005; §37.1,3,13).
- [ ] F-007: Spot FX с резервом и PvP, стакан, реальные графики по сделкам (P1; F-004–5; §37.5–7).
- [ ] F-008: Telegram owner/user, Android Tauri, Leptos, дальнейшие продукты согласно трассировке (P1; проверенное API).

## Матрица трассировки

| ID | Раздел ТЗ | Этап | Приоритет | Зависимости | Статус / реализация | Код или тест |
|---|---|---:|---|---|---|---|
| TZ-01 | Миссия проекта и непреложные границы | 0 | P0 | — | частично: Изоляция по namespace; полная проверка отложена | — |
| TZ-02 | Продукты, участники и общая структура | 0 | P1 | — | частично: Один банк, реестр, личный кабинет | — |
| TZ-03 | Технологический стек и архитектурный подход | 1 | P0 | F-001 | частично: Axum/SQLx; совместимость не проверена | Cargo.toml; apps/backend/Cargo.toml |
| TZ-04 | Монорепозиторий | 1 | P0 | F-001 | частично: backend/money/terminal workspace, отдельный Tauri workspace внутри монорепозитория | Cargo.toml; apps/mobile/src-tauri/Cargo.toml |
| TZ-05 | Домены, Coolify, Traefik и Docker | 1 | P0 | F-001 | частично: Compose app/migrate/Postgres и два хоста; Docker NOT RUN | compose.yaml; migrations/0021–0025 |
| TZ-06 | Финансовое ядро: Ledger, деньги и инварианты | 2 | P0 | F-002 | частично: проводки, idempotency, FX/PvP, DvP, DB-local durable jobs; live invariants NOT RUN | migrations/; tests/ledger_checks.sql |
| TZ-07 | Модель виртуального мира и валютные зоны | 3 | P1 | F-002 | частично: Три валюты/ЦБ в реестре, genesis VLR | migrations/0002_genesis.sql |
| TZ-08 | Экономика стоимости действий: сборы, капитал, залоги и бюджет | 3 | P1 | F-002 | частично: Фонд и разовый грант; базовый сбор и капитал при учреждении компании; holds/TTL и другие заявки открыты | register(); tests/smoke.py |
| TZ-09 | Коммерческие банки, учреждение и конкуренция | 4 | P1 | F-004 | частично: заявка, решение регулятора, активация и кабинет | migrations/0006_bank_applications.sql; 0008; 0012 |
| TZ-10 | Межбанковская инфраструктура и денежный рынок | 4 | P1 | F-004 | частично | 0008, RTGS VLR |
| TZ-11 | Полноценная валютная биржа (FX) | 6 | P1 | F-004 | частично: GTC/IOC, обеспеченный спот и стакан | migrations/0009_fx.sql |
| TZ-12 | Счета, регистрация, идентификация и профиль | 1 | P0 | F-001 | частично: bearer, счета, password/session revocation, Telegram opt-in, TOTP/recovery source; passkeys открыты | main.rs; access.rs; mini.rs |
| TZ-13 | Переводы и платежи | 5 | P1 | F-004 | частично: переводы VLR/RTGS, запросы, адресные ссылки, шаблоны, квитанции | workspace.rs; migrations/0020,0023,0024 |
| TZ-14 | Собственные виртуальные карты | 5 | P1 | F-004 | частично: виртуальные идентификаторы, выпуск и статусы; процессинг открыт | migrations/0005_cards_business.sql; products.rs |
| TZ-15 | Собственная платёжная сеть | 5 | P1 | F-004 | частично: авторизация, резерв, списание, отмена, возврат | migrations/0007_payment_network.sql |
| TZ-16 | Торговые точки, эквайринг, терминалы и банкоматы | 5 | P1 | F-004 | частично: точки, POS SDK/CLI, базовый виртуальный ATM | migrations/0007_payment_network.sql |
| TZ-17 | Сбережения, вклады и накопления | 8 | P1 | проверенное API / базовые этапы | частично: срочные вклады | migrations/0010_economy_products.sql |
| TZ-18 | Кредитование и управление риском | 8 | P1 | проверенное API / базовые этапы | частично: фиксированный кредит | migrations/0010_economy_products.sql |
| TZ-19 | Биржа ценных бумаг и инвестиции | 9 | P1 | проверенное API / базовые этапы | частично: доли, фиксированные предложения, DvP, распределения сверх капитала; без полноценной биржи | migrations/0013_investments.sql; tests/investments_smoke.py |
| TZ-20 | Страхование, кешбэк, подписки и лояльность | 9 | P1 | проверенное API / базовые этапы | частично: кешбэк и защита покупки | migrations/0015_notifications_loyalty.sql, 0020_protection_distributions_requests.sql |
| TZ-21 | Бизнес, виртуальные компании и предприятия | 9 | P1 | проверенное API / базовые этапы | частично: платное учреждение, отдельный капитал, взносы и выплаты; без расширенных ролей | migrations/0004_companies.sql; companies.rs |
| TZ-22 | Аналитика, отчётность, документы | 9 | P1 | проверенное API / базовые этапы | частично: история/фильтры/CSV, аналитика, бюджеты, категории, заметки и JSON receipts | reports.rs; planning.rs; workspace.rs |
| TZ-23 | Основной сайт, каталог банков и публичная часть | 7 | P1 | проверенное API / базовые этапы | частично: Лендинг и реестр | apps/web/landing.html; tests/ui_static.py |
| TZ-24 | Веб-банк и кабинеты участников | 7 | P1 | проверенное API / базовые этапы | частично: веб-банк и кабинеты ролей, включая личные финансы и consent Mini App; fixtures PASS | apps/web; tests/ui_static.py |
| TZ-25 | Мобильное приложение Android и iOS | 11 | P1 | проверенное API / базовые этапы | частично: Tauri источники, личные views, transfers, CRUD, pagination; native NOT RUN | apps/mobile; tests/mobile_metadata_ui.py |
| TZ-26 | Telegram-бот | 10 | P1 | проверенное API / базовые этапы | частично: read-only bot, двусторонняя привязка, /app; live NOT RUN | telegram.rs; migrations/0016,0025 |
| TZ-27 | Telegram Mini App и единая идентификация | 10 | P1 | проверенное API / базовые этапы | частично: Mini App read-only, HMAC/TTL/replay/consent/scoped sessions, 4 views; live NOT RUN | mini.rs; migrations/0025; tests/mini_ui.py |
| TZ-28 | Единственная глобальная административная панель — Telegram Owner Console | 10 | P1 | проверенное API / базовые этапы | частично: Telegram Owner Console read-only status/schema/jobs; management открыт | owner.rs |
| TZ-29 | Поддержка клиентов, споры и уведомления | 10 | P1 | проверенное API / базовые этапы | частично: приватные тикеты, назначение и переписка | migrations/0014_support.sql; tests/support_smoke.py |
| TZ-30 | API и портал разработчиков | 12 | P1 | проверенное API / базовые этапы | частично: OpenAPI, портал, scoped keys, POS Rust SDK; sandbox/webhooks открыты | apps/web/api-specification.json; sdk/terminal |
| TZ-31 | UI/UX, бренд и дизайн-система (строго без AI-slop) | 7 | P1 | проверенное API / базовые этапы | частично: утверждённый финтех-референс, две темы, responsive, Mini App; fixtures | apps/web/style.css; mini.css |
| TZ-32 | Анимации и производительность | 13 | P2 | проверенное API / базовые этапы | частично: ограниченные выдачи и reduced motion; profiling открыт | apps/web; tests/ |
| TZ-33 | Безопасность и приватность | 13 | P0 | проверенное API / базовые этапы | частично: Argon2, scoped tokens, CSP/Host, DB privileges, mini consent/replay; TOTP и аудит открыты | SECURITY.md; mini.rs |
| TZ-34 | Антифрод, рыночный надзор и злоупотребления экономикой | 13 | P0 | проверенное API / базовые этапы | частично: базовые лимиты и self-trade prevention; системный антифрод открыт | migrations/0008–0015 |
| TZ-35 | Данные и конфигурация | 1 | P0 | F-001 | частично: Часть схемы и env | migrations/; .env.example |
| TZ-36 | Локализация | 7 | P1 | проверенное API / базовые этапы | частично: RU default и форматирование; EN словари открыты | apps/web; apps/mobile/ui |
| TZ-37 | Тестирование и критерии приёмки | 13 | P0 | проверенное API / базовые этапы | частично: Тесты написаны, backend не запускался | tests/ |
| TZ-38 | Наблюдаемость, эксплуатация и резервное копирование | 13 | P0 | проверенное API / базовые этапы | частично: health, shutdown, request IDs, DB-local durable maintenance, jobs diagnostics; backups/outbox открыты | maintenance.rs; compose.yaml |
| TZ-39 | Документация и спецификации | 13 | P2 | проверенное API / базовые этапы | частично: Начальная документация | docs/ |
| TZ-40 | План разработки и контроль объёма | 0 | P1 | — | частично: Трассировка разделов | TODO.md |
| TZ-41 | Правила работы ИИ-разработчика и передача результатов | 0 | P1 | — | частично: Архив и отчёт | CHANGELOG.md |
| TZ-42 | Definition of Done | 13 | P1 | проверенное API / базовые этапы | открыто | — |

## Декомпозиция требований

Подзадачи ниже сохраняют формулировки ТЗ. Все остаются открытыми до прохождения приёмки; частичные реализации указаны в матрице. Таблицы/примеры и условия, не выделенные в строку, остаются обязательными по полному `docs/SPECIFICATION.md`.

### TZ-01 — Миссия проекта и непреложные границы

Этап 0; P0; зависимости: —. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-01.01: Разработай с нуля полноценную многопользовательскую финансовую платформу, где пользователи могут пользоваться цифровыми банками, выпускать виртуальные карты, покупать товары в виртуальных магазинах, обменивать вымышленные валюты, создавать компании, учреждать собственные коммерческие банки, открывать биржи, управлять центральными банками и создавать новые валютные зоны по правилам общей экономики.
- [ ] TZ-01.02: Это не статичный mock-интерфейс и не набор независимых калькуляторов. Все продукты должны иметь общую серверную финансовую модель, реальные программные последствия, историю состояний, полномочия, аудит и ограничения. Действия одного пользователя должны корректно отражаться на других участниках системы.
- [ ] TZ-01.03: Все деньги, ценные бумаги, валюты, банковские лицензии, страховки, компании, юрисдикции и регуляторные решения существуют только внутри симулятора.
- [ ] TZ-01.04: Запрещены реальные платежи, депозиты в настоящих деньгах, вывод денег, покупка виртуальной валюты за деньги, обмен на криптовалюту, интеграции с реальными банковскими сетями, биржами и брокерами.
- [ ] TZ-01.05: Виртуальные единицы не имеют гарантированной стоимости вне системы. Не используй реальные валютные курсы как источник расчётного эквивалента и не обозначай виртуальные средства реальными валютными кодами или символами.
- [ ] TZ-01.06: Не принимай настоящие банковские карты, банковские реквизиты, настоящие документы для идентификации, фотографии паспортов, налоговые номера и иные ненужные чувствительные данные.
- [ ] TZ-01.07: Не копируй существующие банки, платёжные системы и государственные регуляторы. Разработай собственный бренд и оригинальные названия.
- [ ] TZ-01.08: На картах, платёжных страницах, чеках, выписках, лицензиях, инвестиционных инструментах и иных объектах, которые можно принять за реальные, должна присутствовать заметная постоянная маркировка «СИМУЛЯЦИЯ / НЕ НАСТОЯЩИЕ ДЕНЬГИ» или SIMULATION / NOT REAL MONEY.
- [ ] TZ-01.09: Публичные страницы и приложения должны прямо объяснять назначение симулятора. Никаких утверждений о реальной лицензии, страховании вкладов, доходности, настоящих средствах или финансовых гарантиях.
- [ ] TZ-01.10: Для секретов, аутентификации и персональных данных пользователей применяй настоящие стандарты инженерной безопасности, несмотря на виртуальность финансов.
- [ ] TZ-01.11: Изоляция от реальных платёжных систем должна обеспечиваться архитектурой, типами данных, реестрами и отсутствием соответствующих интеграций, а не единственным переключателем в `.env`.
- [ ] TZ-01.12: Нельзя сокращать функциональность до стартового MVP без согласования. MVP разрешён как промежуточный этап. Все требования остаются в общем backlog до завершения. Не утверждай, что проект готов, если часть функций не реализована.

### TZ-02 — Продукты, участники и общая структура

Этап 0; P1; зависимости: —. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-02.01: Роли: физлицо, представитель бизнеса, учредитель, акционер, сотрудник организации, директор, бухгалтер, оператор казначейства, риск-менеджер, руководитель центрального банка, регулятор, брокер, трейдер, оператор торговой точки, разработчик API, служба поддержки, владелец платформы. Один пользователь может иметь несколько ролей в разных организациях; полномочия всегда ограничены конкретной организацией, ресурсом и действием.
- [ ] TZ-02.02: Различай пользовательскую роль регулятора/руководителя ЦБ и глобальную роль владельца системы. Первая является частью симуляции и не даёт доступа к системным секретам, чужим аккаунтам или административному API.

### TZ-03 — Технологический стек и архитектурный подход

Этап 1; P0; зависимости: F-001. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-03.01: Основной язык реализации — Rust. Перед началом зафиксируй актуальные совместимые стабильные версии компонентов, проверив официальную документацию. Используй lock-файлы. Обосновывай замены, не меняй основной язык без согласования.
- [ ] TZ-03.02: Backend: Rust, Tokio, Axum, Serde, SQLx, PostgreSQL, Tracing, REST/JSON, WebSocket; OpenAPI для HTTP API. Redis — только для обоснованных задач кеширования, лимитов, краткоживущего состояния; не источник истины финансов.
- [ ] TZ-03.03: Web: Leptos/SSR + WebAssembly либо эквивалентный устойчивый Rust-стек. CSS с дизайн-токенами, SVG, ограниченный JS для браузерных интеграций. Общие компоненты, локализация и типы.
- [ ] TZ-03.04: Mobile: Tauri 2 с Rust-ядром и локально упакованным интерфейсом; Android и iOS. Используй нативные плагины/bridge для платформенных функций, если чистого Rust недостаточно. Не превращай приложение в простую обёртку удалённой страницы. Android — первая обязательная сборка; iOS — исходники, сборочная конфигурация и проверка на доступном macOS/Apple toolchain.
- [ ] TZ-03.05: Telegram: Rust + Teloxide либо совместимый стек, Bot API, Mini Apps, webhook, inline keyboard.
- [ ] TZ-03.06: Финансовое ядро и matching engine: Rust, детерминированная арифметика, проверяемые конечные автоматы, транзакционная персистентность.
- [ ] TZ-03.07: Тестирование: Rust test, proptest, интеграции с настоящим PostgreSQL, браузерные E2E, тестирование Android и Telegram.
- [ ] TZ-03.08: Предпочтительно модульный монолит. Все серверные модули работают в одном основном процессе либо под управляемым supervisor внутри одного контейнера приложения, если для этого есть техническое основание. Избегай десятков микросервисов, Kubernetes, брокеров сообщений и отдельной инфраструктуры без доказанной необходимости.
- [ ] TZ-03.09: Фоновые задачи: персистентная очередь/таблица задач, повторные попытки, блокировки исполнения, дедупликация, leases, dead-letter, восстановление после падения. Transactional outbox для событий и внешних уведомлений. Не полагайся на in-memory очередь для финансовой корректности.

### TZ-04 — Монорепозиторий

Этап 1; P0; зависимости: F-001. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-04.01: Используй Cargo Workspace и понятные границы модулей. Пример, адаптируй под фактическую реализацию:
- [ ] TZ-04.02: Не создавай пустые crates лишь ради структуры. Разделяй код по реальным зависимостям. Доменный слой не должен зависеть от Telegram, UI или HTTP. Публичный API не отдаёт внутренние сущности БД напрямую.

### TZ-05 — Домены, Coolify, Traefik и Docker

Этап 1; P0; зависимости: F-001. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-05.01: Основной хостинг — Coolify с уже существующим Traefik, который выполняет маршрутизацию и автоматическое получение/обновление TLS-сертификатов. Не устанавливай второй reverse proxy (Nginx, Caddy, отдельный Traefik), не добавляй Certbot, не создавай самоподписанные публичные сертификаты и не открывай порты 80/443 приложения на хосте. Существующий Traefik и есть необходимый reverse proxy.
- [ ] TZ-05.02: Домен выбирает владелец при развёртывании. Примеры ниже — placeholders, не жёстко заданные значения.
- [ ] TZ-05.03: Все веб-сайты, API, jobs, бот и платёжный процессинг размещаются в **одном контейнере `app`**, обслуживают один внутренний HTTP-порт (например, 8080). Различай приложения по Host и маршрутам; неизвестные хосты отклоняй. Мобильное приложение — устанавливаемый клиент, APK/IPA собираются отдельно, серверная часть общая. PostgreSQL и опциональный Redis — отдельные служебные контейнеры этого же Compose-проекта, без публикации их портов наружу. При необходимости поддержи внешнюю БД без изменения кода.
- [ ] TZ-05.04: Обязательно поставь `compose.yaml` (именно `.yaml`), многоэтапный Dockerfile, `.dockerignore`, `.env.example`, инструкции для Coolify и обычного Docker Compose. Не делай отдельный контейнер на каждое веб-приложение. Используй настройки доменов Coolify и при необходимости документируй Traefik labels под реально используемую конфигурацию; не навязывай конкретное имя Docker-сети, если оно зависит от установки. Не подключай Docker socket к приложению.
- [ ] TZ-05.05: Пример логической структуры Compose (реальные healthcheck, secrets, volumes, зависимости и параметры должны быть дописаны разработчиком и проверены):
- [ ] TZ-05.06: Это только иллюстрация структуры, а не готовый production Compose. Проверь путь volume на выбранной версии PostgreSQL. В итоговом Compose реализуй изолированную сеть БД и подключение `app` к сети существующего прокси через поддерживаемую конфигурацию Coolify. Учитывай порядок старта, retries подключения, миграции с блокировкой, readiness, graceful shutdown, перезапуск, постоянное хранение, непривилегированного пользователя, ограничения ресурсов и логов. Не добавляй наружный `ports` для app в production по умолчанию. Для локальной разработки допустим отдельный override с привязкой к loopback.
- [ ] TZ-05.07: Приложение доверяет forwarded-заголовкам только от настроенного доверенного прокси; корректно формирует HTTPS URL, cookie Secure и разрешённые origins. Для Telegram webhook используется публичный HTTPS-домен с TLS от Traefik. Не требуй вручную устанавливать зависимости на сервер.

### TZ-06 — Финансовое ядро: Ledger, деньги и инварианты

Этап 2; P0; зависимости: F-002. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-06.01: Ledger — фундамент всей экосистемы. Нельзя реализовывать деньги как изменяемое произвольным UPDATE поле `balance`.
- [ ] TZ-06.02: Двойная бухгалтерская запись: журнал операций, неизменяемые проводки, дебет/кредит, валюта, организация, бухгалтерская книга, тип события, идентификатор корреляции, источник, время, причинно-следственная связь.
- [ ] TZ-06.03: Каждая юридическая сущность симуляции имеет собственную бухгалтерскую книгу и план счетов: активы, обязательства, капитал, доходы, расходы, внебалансовые позиции при необходимости.
- [ ] TZ-06.04: Каждая операция сбалансирована в каждой валюте и каждой книге; межбанковские операции связывают несколько сбалансированных журналов через общий settlement ID. Не суммируй номиналы разных валют в один инвариант.
- [ ] TZ-06.05: Деньги: целые минимальные единицы или проверенная decimal-арифметика, явная точность, округление по типу операции, overflow checks. Никогда float для сумм и денежных цен. Время — UTC, хронология — серверная.
- [ ] TZ-06.06: Доступный, зарезервированный, учётный баланс, кредитный лимит и ожидающие средства — разные понятия. Резерв нельзя потратить дважды.
- [ ] TZ-06.07: Транзакции БД, блокировки в детерминированном порядке, идемпотентность, уникальные ключи бизнес-событий, контроль конкурентного доступа, восстановление после сбоев.
- [ ] TZ-06.08: Idempotency-Key привязывай к субъекту, endpoint и хешу payload; отличающийся повтор отклоняй. Финансовая операция и outbox фиксируются атомарно.
- [ ] TZ-06.09: Неизменяемость проводок на уровне прав БД приложения и правил домена. Исправление — сторно/компенсирующая проводка, никогда редактирование истории. Аудит дополнительно защищай от незаметного изменения; не обещай абсолютной неизменяемости при полном доступе к серверу.
- [ ] TZ-06.10: Балансы могут быть материализованными проекциями, но сверяются с журналом. Поддержи восстановление проекций, trial balance, сверку расчётов, финансовые отчёты, закрытие дня и повторный запуск jobs без дублирования.
- [ ] TZ-06.11: Счета клиентов коммерческого банка — обязательства этого банка перед ними, а резервы в ЦБ — активы банка и обязательства ЦБ. Не путай клиентский остаток с резервами и собственным капиталом банка.
- [ ] TZ-06.12: Различай денежную базу, депозитные деньги, обращающиеся токены, зарезервированные средства, кредиты, ценные бумаги. Выпуск кредита создаёт соответствующий актив и депозитное обязательство; погашение тела уменьшает их, проценты учитываются отдельно.
- [ ] TZ-06.13: Никто, включая владельца платформы, не меняет баланс напрямую. Любая выдача, удержание, погашение, корректировка и эмиссия — типизированное доменное событие с обоснованием и проводками.
- [ ] TZ-06.14: Документируй конкретные схемы проводок: внутренний перевод, межбанк, авторизация/списание/возврат карты, обмен валют, выдача/погашение кредита, депозит/проценты, комиссия, эмиссия, покупка капитала банка, ликвидация, дефолт и расчёт по сделке. Проведи property-based тестирование денежной сохранности и сверки на этих сценариях.

### TZ-07 — Модель виртуального мира и валютные зоны

Этап 3; P1; зависимости: F-002. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-07.01: Создай экономический движок с виртуальными юрисдикциями (не реальными государствами), валютными зонами, регуляторами, казначействами, банками, компаниями, населением и рынками. Поддержи несколько изолированных миров по конфигурации, но начальный мир один. Между мирами не должно быть переводов без специально спроектированного тестового механизма; sandbox полностью отделён.
- [ ] TZ-07.02: При первой инициализации создай не менее трёх оригинальных виртуальных валют, по одному собственному центральному банку и казначейству на каждую, начальный коммерческий банк, независимую платёжную сеть, валютную биржу, тестовые торговые точки и начальную ликвидность. Инициализация идемпотентная, версионируемая и журналируемая; повторный запуск не эмитирует средства заново.
- [ ] TZ-07.03: Валюта содержит: уникальный внутренний ID и код в собственном namespace, имя, символ, точность, статус, юрисдикцию, эмитента, центральный банк, правила денежной политики, график эмиссии, доступные рынки, комиссии, историю изменений и публичную документацию. Проверяй коллизии с реальными кодами/символикой, используй оригинальные обозначения. Не разрешай произвольное редактирование точности уже обращающейся валюты.
- [ ] TZ-07.04: Жизненный цикл валюты: proposal → review → approved → funded → active → restricted → retiring → retired. Предусмотри остановку новых выпусков, постепенное закрытие рынков, погашение обязательств и конверсию по заранее опубликованным правилам. Нельзя просто удалить валюту с остатками, кредитами или незавершёнными сделками.
- [ ] TZ-07.05: 7.1. Создание новой валюты и её ЦБ
- [ ] TZ-07.06: Пользователи/организации могут подать платную заявку на создание валютной зоны с новой валютой и центральным банком. Это крупное экономическое событие, не бесплатная настройка в админке.
- [ ] TZ-07.07: Заявка включает проект устава, название, параметры эмиссии, точность, режим курса, план резервов, состав управляющего совета, модель экономической устойчивости, стартовый капитал, схему начального распределения и политику ликвидации. Требуются регистрационный сбор в уже существующей виртуальной валюте, блокировка залога и установленного обеспечения. Запрещено платить за создание валюты её же ещё не выпущенными единицами.
- [ ] TZ-07.08: Одобрение по правилам регулятора (автоматические проверяемые критерии + уполномоченный игровой регулятор/владелец по политике). ЦБ и валюта активируются атомарно. У каждой валюты ровно один активный ЦБ, который имеет исключительное право на эмиссию денежной базы этой валюты. Коммерческие банки не могут создавать денежную базу произвольно. Управление ЦБ может быть делегировано совету, но не означает системного админ-доступа.
- [ ] TZ-07.09: 7.2. Центральные банки
- [ ] TZ-07.10: Для каждого ЦБ реализуй отдельный публичный сайт/раздел и рабочий кабинет:
- [ ] TZ-07.11: Баланс ЦБ, активы и обязательства, капитал, резервы, денежная база, денежная масса по определённым агрегатам, история эмиссии и изъятия.
- [ ] TZ-07.12: Ключевая ставка, депозитная и кредитная ставки ЦБ, процентный коридор, нормы обязательных резервов, требования к капиталу в рамках игровой модели.
- [ ] TZ-07.13: Эмиссия/изъятие только по утверждённому типу операции, политике и лимитам; первичные размещения, покупка/продажа вымышленных активов, операции открытого рынка, аукционы ликвидности, обеспеченные кредиты банкам, репо.
- [ ] TZ-07.14: Резервные счета банков, межбанковские расчёты, кредитор последней инстанции, ставки и обеспечение, требования к платёжеспособности.
- [ ] TZ-07.15: Управление виртуальными валютными резервами, интервенции исключительно через собственную биржу с доступными средствами, прозрачный учёт курсового риска.
- [ ] TZ-07.16: Режимы курса: плавающий, управляемое плавание, условная привязка к другой виртуальной валюте. Привязка не является гарантией: при исчерпании резервов действуют описанные правила прекращения интервенций.
- [ ] TZ-07.17: Инфляционные цели, индекс цен виртуальной корзины, показатели кредитования, ликвидности и экономической активности; методика расчёта и признаки неполных данных.
- [ ] TZ-07.18: Публикация решений, календарь заседаний, протоколы, заявления, версионируемые правила; изменения ставки вступают в силу в установленный момент и не переписывают прошлые операции.
- [ ] TZ-07.19: Совет ЦБ: предложения, голосования, кворум, сроки полномочий, делегирование, конфликты интересов и отзыв полномочий.
- [ ] TZ-07.20: Разделение полномочий: инициатор, утверждающий, исполнитель. Для крупных эмиссий и изменений правил — многостороннее подтверждение по конфигурации. Первоначальный мир может использовать прозрачное решение владельца с аудитом, пока нет совета.
- [ ] TZ-07.21: Различай ЦБ, казначейство и регулятора даже если в стартовой конфигурации ими управляет один игровой оператор. Казначейство не имеет права произвольно печатать средства.

### TZ-08 — Экономика стоимости действий: сборы, капитал, залоги и бюджет

Этап 3; P1; зависимости: F-002. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-08.01: В мире крупные действия должны требовать оплаты **исключительно существующими виртуальными средствами**. Создай единый движок цен/сборов и жизненного цикла заявок. Ни одной дорогостоящей операции через обходной бесплатный endpoint.
- [ ] TZ-08.02: Различай четыре компонента: невозвратный сбор за услугу, минимальный капитал организации (остаётся на её балансе), заблокированный залог (может возвращаться/удерживаться по правилам), периодическая плата за обслуживание. Сборы перечисляются в соответствующее виртуальное казначейство/оператору, а не исчезают без бухгалтерского основания. Уничтожение денежной базы — отдельная операция ЦБ.
- [ ] TZ-08.03: Пример стартовых параметров в минимально понятной условной базовой валюте `SIM:BASE` (замени на оригинальный код; все числа — настраиваемые игровые значения, а не реальные финансовые нормативы):
- [ ] TZ-08.04: Эти суммы иллюстрируют масштаб. Их необходимо откалибровать на тестах экономики, сделать редактируемыми и обеспечить прогрессию без необходимости покупать что-либо за реальные деньги. Не hardcode цены в UI и обработчиках.
- [ ] TZ-08.05: Заявка: draft → quoted → funded → under_review → approved/rejected → activated/cancelled/expired. Котировка сбора имеет версию и срок действия. Перед подтверждением покажи пользователю цену, валюту, получателя, возвратность, блокировки и итог. Резервирование средств/капитала/залога атомарно; повторная отправка не создаёт дубликат. При отказе освободи капитал и залог; сбор за рассмотрение удерживай лишь по заранее согласованной политике. При отмене/истечении обработай частично оплаченные и полностью оплаченные заявки. Новая организация не получает деньги дважды при ретрае.
- [ ] TZ-08.06: Периодические сборы: due, paid, overdue, grace, suspended. После срока — заранее заданные ограничения новых операций, уведомления, возможность погашения, а при необходимости регулируемая ликвидация. Не блокируй законные возвраты или расчёты уже исполненных сделок без специальной процедуры.
- [ ] TZ-08.07: 8.1. Начало игры и отсутствие экономического тупика
- [ ] TZ-08.08: Новый игрок получает ограниченный стартовый грант из заранее профинансированного игрового фонда. Поддержи внутриигровую работу/контракты, зарплаты от компаний, задания, торговлю виртуальными товарами и услугами, доход от банковских продуктов, публичные гранты и конкурсы. Каждая награда финансируется из конкретного счёта; фонд пополняется прозрачной эмиссией или доходами. Не требуй реальной оплаты. Не выдавай бонус повторно при переустановке приложения или повторной привязке Telegram.
- [ ] TZ-08.09: Создай сценарные NPC-организации/поставщиков виртуальных товаров, если без них экономика не запускается. Их операции происходят в Ledger, маркируются как автоматизированные и не выдаются за реальных пользователей. Ограничивай субсидии, следи за накоплением денег и доступностью прогрессии, предотвращай фарм стартовых бонусов с уважением к приватности. Разреши кооперативное учреждение банка несколькими инвесторами за счёт их реальных внутриигровых остатков.
- [ ] TZ-08.10: 8.2. Казначейство, бюджет и экономические события
- [ ] TZ-08.11: Виртуальные налоги и сборы: настраиваемые ставки, категории, налоговые периоды, начисление, возвраты, льготы, задолженность, отчётность. Это собственные правила симуляции, не копия действующего законодательства. Казначейство ведёт бюджет доходов и расходов, фонд развития, гарантийный фонд и гранты, публикует отчёты. Сценарии инфляции, дефляции, кризисов, ликвидности, падения валюты, банкротств и восстановления запускаются с заранее заданной моделью, seed и аудитом; не подменяй реальные рыночные данные случайными графиками. Ускоренное игровое время разрешено только по документированному календарю; изменение времени не должно повторно начислять проценты или сборы.

### TZ-09 — Коммерческие банки, учреждение и конкуренция

Этап 4; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-09.01: Любой подходящий пользователь или группа учредителей вправе создать собственный коммерческий банк, если выполнены правила и хватает виртуальных средств. Первый банк платформы работает на тех же финансовых инвариантах, что и остальные. Не давай ему необъяснимых привилегий.
- [ ] TZ-09.02: 9.1. Учреждение
- [ ] TZ-09.03: Мастер создания банка: выбор юрисдикции и базовой валюты, название и уникальный slug, логотип, дизайн, тип банка (розничный, коммерческий, инвестиционный, универсальный), устав, список учредителей, доли, распределение управленческих прав, бизнес-план, тарифы, план резервов, необходимые лицензии. Верифицируй бренд на отсутствие имитации реального учреждения и конфликтов имён.
- [ ] TZ-09.04: Создай возможность собирать капитал несколькими участниками через подписку на доли. Участники подтверждают взносы; деньги блокируются до выполнения минимального порога. При успешном учреждении капитал зачисляется на баланс банка, выдаются доли, создаётся бухгалтерская книга, резервный счёт в ЦБ, идентификатор участника сети, лицензия и стартовый набор допустимых продуктов. При недостатке средств к дедлайну взносы освобождаются по правилам. Нельзя создать акции без соответствующего события реестра капитала.
- [ ] TZ-09.05: Состояния банка: proposed → funding → under_review → licensed → active → restricted → resolution → liquidating → closed. Каждое изменение проверяет полномочия, требования и последствия для клиентов.
- [ ] TZ-09.06: 9.2. Кабинет владельца банка
- [ ] TZ-09.07: Это игровой кабинет организации, а не глобальная административная панель. Владелец банка управляет только своей организацией:
- [ ] TZ-09.08: Настройка бренда, публичной страницы банка, тарифов, дизайна виртуальных карт, кредитных и депозитных продуктов, программ лояльности, минимальных остатков, комиссий и валют обслуживания.
- [ ] TZ-09.09: Найм сотрудников из пользователей, приглашения, штатное расписание, должности, зарплаты, разграничение ролей (директор, казначей, бухгалтер, поддержка, кредитный сотрудник, риск-менеджер, разработчик API), право первой/второй подписи, согласование расходов.
- [ ] TZ-09.10: Клиенты и их согласованные договоры, заявки, обращения, лимиты, риск-профиль по внутриигровому поведению; запрещено видеть пароли, защитные коды и данные чужих банков.
- [ ] TZ-09.11: Баланс, отчёт о прибылях и убытках, движение средств, структура активов/обязательств, капитал, резервные счета, портфель кредитов, просрочка, сроки вкладов, прогноз оттока, валютная позиция.
- [ ] TZ-09.12: Выпуск и обслуживание карт, управление лицензиями, подключение к платёжной сети, регистрация эквайринга, филиалов, терминалов и собственных продуктов.
- [ ] TZ-09.13: Межбанковские заимствования, депозиты, кредиты ЦБ, обмен валют, управление ликвидностью, бюджетами и инвестиционным портфелем, ограничения рисков.
- [ ] TZ-09.14: Совет директоров, голосования акционеров, протоколы, дивиденды из доступной прибыли при выполнении требований, увеличение капитала, передача долей, контролируемая продажа или слияние банка.
- [ ] TZ-09.15: Заявки на расширение лицензии, ответы регулятору, предписания, отчёты, журнал действий и история изменений.
- [ ] TZ-09.16: Не разрешай владельцу банка произвольно изымать клиентские депозиты, создавать резервы, переписывать проводки, использовать права сотрудников другого банка или менять контракт задним числом. Версионируй тарифы и договоры; изменение применяется по заранее описанным условиям.
- [ ] TZ-09.17: 9.3. Лицензии, надзор и банкротство
- [ ] TZ-09.18: Введи игровые лицензии: депозитная, кредитная, карточная, эквайринговая, валютно-обменная, брокерская, страховая, межбанковская, расширенная. Разрешение проверяется на backend перед действием, а не только скрытием кнопки. Сроки действия, территориальные/валютные ограничения, лимиты, сборы, продление, приостановка, отзыв, апелляция и публичный статус.
- [ ] TZ-09.19: Надзор: минимальный капитал, норматив ликвидности, обязательные резервы, риск-взвешенные активы по прозрачной упрощённой игровой методике, концентрация кредитов, валютный риск, лимиты на связанные стороны, нарушения отчётности. Опиши формулы и пороги; не называй модель соответствующей реальному банковскому регулированию.
- [ ] TZ-09.20: При дефиците ликвидности банк может привлекать межбанковский кредит или обеспеченную ликвидность ЦБ, продавать активы, увеличивать капитал. При неплатёжеспособности — ограничения новых рискованных операций, уведомления, план восстановления, санация, назначение игрового управляющего, передача активов и обязательств, конкурсное распределение средств по заранее заданной очередности, ликвидация. Не удаляй остатки клиентов. Симулированная система гарантирования вкладов финансируется взносами банков, имеет лимит на клиента/банк, правила выплат, недостатка фонда и суброгации. Не выдавай её за реальную страховку.
- [ ] TZ-09.21: 9.4. Выбор банка пользователем
- [ ] TZ-09.22: Единая учётная запись платформы, но независимые отношения с каждым банком. Пользователь открывает счета в нескольких банках, выбирает банк по тарифам, ставкам, продуктам и публичным показателям, переключается между ними, видит консолидированные остатки только по собственным счетам. История и реквизиты содержат банк-эмитент. У каждой организации — свой бренд и публичная карточка в каталоге банков. Домены пользователей не добавляются автоматически в Traefik; используй безопасные маршруты по slug внутри платформы. Поддержи перевод остатка, закрытие счёта, перенос шаблонов и смену основного банка.

### TZ-10 — Межбанковская инфраструктура и денежный рынок

Этап 4; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-10.01: Создай самостоятельный слой расчётов, независимый от розничного банка.
- [ ] TZ-10.02: Реестр банков-участников, идентификаторы, доступные валюты, корреспондентские отношения, резервные счета соответствующего ЦБ, условия подключения и обеспечения.
- [ ] TZ-10.03: Внутрибанковские переводы не требуют перемещения резервов ЦБ; межбанковские — изменяют обязательства банков перед клиентами и их расчётные активы. Пример: клиент A в банке A переводит клиенту B в банке B; банк A уменьшает депозитное обязательство и резервы, банк B увеличивает резервный актив и депозитное обязательство; ЦБ переносит обязательства по резервам между банками. Все связанные проводки атомарны либо проходят формализованный расчётный автомат.
- [ ] TZ-10.04: Режимы: RTGS (валовой расчёт в реальном времени), пакетный взаимозачёт с финальным settlement, очередь при недостаточной ликвидности, приоритеты, cutoff, истечение, частичное исполнение только если предусмотрено протоколом.
- [ ] TZ-10.05: Межбанковские сообщения: уникальные IDs, подписанный payload, тип сообщения, участники, сумма, валюта, время, статус, ссылка на оригинал. Форматы собственные, не выдавай их за настоящие банковские стандарты.
- [ ] TZ-10.06: Клиринг, комиссии, сверка, settlement finality, отчёт по чистым позициям, повторный запуск batch без дублирования, обработка отказов участника и недостатка средств.
- [ ] TZ-10.07: Рынок межбанковских кредитов: предложения и запросы, сроки, ставки, обеспеченные/необеспеченные займы по лимитам, погашение, проценты, дефолт, рейтинг контрагента, кредитные линии.
- [ ] TZ-10.08: Репо: резервирование/передача виртуального обеспечения, haircut, оценка залога, обратная сделка, margin calls при изменении цены в игровой модели, дефолт и реализация залога по правилам.
- [ ] TZ-10.09: Расчёт валютных сделок по принципу payment-versus-payment: обе валютные стороны переходят одновременно в одном расчётном контуре; при невозможности расчёта не происходит одностороннего списания. Для бумаг — delivery-versus-payment.
- [ ] TZ-10.10: Разделяй операционные состояния, обязательства клиринга и финальные проводки. Не позволяй банкротству или перезапуску создать деньги либо потерять зарезервированные активы.

### TZ-11 — Полноценная валютная биржа (FX)

Этап 6; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-11.01: Реализуй отдельную валютную биржу, доступную через веб, мобильное приложение, Mini App и документированный API. Она обслуживает исключительно валюты платформы. Это не просто обменник по вручную установленному курсу, а реальный внутри симуляции рынок с заявками, встречными участниками, ценами, объёмами, ликвидностью и расчётами.
- [ ] TZ-11.02: 11.1. Рынки и листинг
- [ ] TZ-11.03: Валютная пара BASE/QUOTE: цена выражает количество QUOTE за одну единицу BASE. У пары есть ID, статус, tick size, lot size, минимальный объём и номинал, точность, торговые часы, комиссии, допустимые типы заявок, правила ценовых ограничений и settlement. Не допускай коллизий, дублирующих обратных рынков без обоснования, нулевых/отрицательных цен, overflow и нарушений точности.
- [ ] TZ-11.04: Листинг новой пары — платное действие, требующее двух активных валют, одобрения биржи, начальной ликвидности/маркет-мейкера по правилам, обеспечения и опубликованного тарифа. Делистинг — остановка новых заявок, отмена открытых, завершение расчётов, освобождение резервов, архив рынка. Не удаляй историю.
- [ ] TZ-11.05: Пользователи и организации могут создавать свои биржи по лицензии и после оплаты сборов/капитала. У каждой биржи свой оператор, правила, рынки, комиссии, собственные стаканы и учёт. Общая расчётная инфраструктура и реестр валют остаются едиными. Позднее поддержи маршрутизацию ордеров по доступным площадкам с явным согласием пользователя и учётом полной цены.
- [ ] TZ-11.06: 11.2. Торговый терминал
- [ ] TZ-11.07: Список валютных пар, поиск, избранное, текущая цена, изменение за период, bid/ask, spread, объём, high/low, ликвидность, торговый статус.
- [ ] TZ-11.08: Профессиональный график OHLCV, свечи, линейный режим, таймфреймы, crosshair, масштабирование, история, объём торгов. Источник — исполненные сделки. Не рисуй фиктивные свечи при отсутствии торгов; показывай gaps или явно отмеченные индикативные данные.
- [ ] TZ-11.09: Стакан заявок с агрегацией по ценам, глубина рынка, лента сделок, открытые заявки, исполнения, балансы, доступные/заблокированные средства, комиссии.
- [ ] TZ-11.10: Форма покупки/продажи, лимитная цена, объём, итог, ожидаемая комиссия, доступность средств, предупреждение о проскальзывании. Чётко различай количество BASE и QUOTE.
- [ ] TZ-11.11: История заявок, отмена, редактирование через cancel/replace с потерей приоритета по правилам, экспорт сделок, уведомления по цене, исполнению, остановке рынка, watchlist.
- [ ] TZ-11.12: Упрощённый режим «обменять валюту» для обычного клиента и расширенный терминал для трейдера. Показать котировку с TTL, оценку комиссии и проскальзывания; не гарантировать цену без обеспеченной фиксации.
- [ ] TZ-11.13: API real-time market data: snapshot + инкрементальные события с sequence number, восстановление после разрыва, контроль stale data. Раздельные публичные и приватные потоки.
- [ ] TZ-11.14: 11.3. Matching engine
- [ ] TZ-11.15: Детерминированное сопоставление по price-time priority. Хранение журналируемых команд, последовательностей и событий; восстановление стакана из snapshot + журнала. Серверное упорядочивание, а не клиентский timestamp.
- [ ] TZ-11.16: Типы: market, limit, stop, stop-limit, post-only. Time in force: GTC, IOC, FOK, GTD. Расширенные OCO и iceberg — отдельные проверяемые конечные автоматы.
- [ ] TZ-11.17: Перед принятием buy резервируй quote-сумму с максимальной комиссией, перед sell — base-объём. Для market buy задай максимальный бюджет/ценовой предел; не допускай неограниченного списания. Stop-ордера либо резервируются заранее, либо при триггере повторно проверяются по опубликованным правилам.
- [ ] TZ-11.18: Частичные исполнения, освобождение остатка, отмена, истечение, гонка cancel/fill, price improvement, предотвращение self-trade между счетами одного владельца по политике площадки, rate limit на ордера.
- [ ] TZ-11.19: Состояния: pending → accepted → open → partially_filled → filled/cancelled/expired/rejected; исполнение и settlement имеют свои статусы. Не сообщай filled как финальный расчёт до фиксации обязательств.
- [ ] TZ-11.20: Каждое исполнение получает trade ID, maker/taker, цену, объём, комиссии, ссылку на ордера и расчёт. Обе стороны имеют одинаковое событие сделки; недопустима ситуация, когда один ордер исполнен, а другой нет.
- [ ] TZ-11.21: Атомарный PvP settlement между резервированными средствами. При отдельном процессе — durable state machine и идемпотентные переходы; потеря связи не позволяет повторно исполнить сделку.
- [ ] TZ-11.22: Порядок округления: заранее опубликованный и одинаковый для UI/API/matching. Для остатков округления — специальные счета по политике; не допускай систематической скрытой эмиссии.
- [ ] TZ-11.23: Комиссии maker/taker, уровни по обороту, скидки, изменение тарифов версионируется; комиссия должна быть известна до отправки заявки.
- [ ] TZ-11.24: Matching engine не обращается к внешним рынкам. Стресс-тестируй конкурентные заявки, тысячи отмен, восстановление после crash, сохранность средств и воспроизводимость журнала.
- [ ] TZ-11.25: 11.4. Курсы, ликвидность и маркет-мейкинг
- [ ] TZ-11.26: Курс формируется преимущественно из внутренних сделок и котировок. Различай last price, best bid/ask, mid, VWAP, индикативный курс, официальную фиксинг-ставку ЦБ. Для каждого значения публикуй источник, timestamp, методику, freshness и торговую пару. Если сделок нет, не выдумывай цену: используй отдельно обозначенный стартовый индикативный курс или отсутствие данных.
- [ ] TZ-11.27: Начальная ликвидность предоставляется ЦБ, казначейством и/или лицензированными NPC-маркет-мейкерами из реально выделенного им виртуального инвентаря.
- [ ] TZ-11.28: Маркет-мейкер имеет лимиты риска, баланс, целевой spread, управление запасами, правила остановки при недостатке средств. Его котировки являются настоящими обеспеченными заявками; не накручивай фиктивный оборот и не совершай бесконечные сделки с самим собой.
- [ ] TZ-11.29: Пользователи, банки и компании могут предоставлять ликвидность по правилам площадки. Вознаграждение финансируется из прозрачного источника.
- [ ] TZ-11.30: Кросс-курс строится по маршруту через ликвидные пары с учётом комиссий, объёма и проскальзывания. Для многоплечевого обмена — атомарное исполнение либо явный сценарий неполного исполнения с согласованным риском.
- [ ] TZ-11.31: История курсов, агрегирование OHLCV, валютные индексы, расчёт стоимости корзины и портфеля; отображай неполную оценку, если ликвидного курса нет.
- [ ] TZ-11.32: Защита рынка: price collars, circuit breakers, торговые паузы, аукцион открытия/возобновления, ограничения частоты, обнаружение аномальных заявок, конфликтов интересов и манипуляций по правилам симуляции. Чётко объясняй участникам, почему операция остановлена.
- [ ] TZ-11.33: 11.5. Дополнительные валютные продукты
- [ ] TZ-11.34: Спот — обязательная первая реализация. После проверенного спота добавь виртуальные форварды, FX swaps, обеспеченные фьючерсы и опционы как расширение с отдельным risk engine, маржой, экспирацией, variation margin, settlement и процедурой дефолта. По умолчанию торговля с плечом выключена; не включай её без проверки финансовых инвариантов. Никаких реальных деривативов, криптоактивов, депозитов, внешних брокеров или реальных денежных наград.
- [ ] TZ-11.35: Валютный обмен в банке и покупка в другой валюте используют тот же слой котировок и расчётов, а не независимый произвольный курс. Банк может предложить собственную обеспеченную котировку и наценку, либо направить ордер на биржу с согласия клиента.

### TZ-12 — Счета, регистрация, идентификация и профиль

Этап 1; P0; зависимости: F-001. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-12.01: Система глобальных аккаунтов: email/password, username, Telegram, passkeys при поддержке клиента. Подтверждение email, восстановление, 2FA TOTP, резервные коды, смена пароля, управление активными сессиями и устройствами, журнал входов, уведомление о новом устройстве, завершение сессий, привязка/отвязка Telegram, экспорт/удаление данных с сохранением минимально необходимых обезличенных финансовых записей.
- [ ] TZ-12.02: Идентификация внутриигровая: вымышленное отображаемое имя, внутренний ID, симулированный статус проверки, лицензии и роли. Не требуй настоящих удостоверений, реальных налоговых сведений и фотографий документов. При регистрации через Telegram не запрашивай пароль от Telegram.
- [ ] TZ-12.03: Счета: текущие, основные, накопительные, сберегательные, мультивалютные, совместные, кредитные, инвестиционные, бизнес, резервные, казначейские, технические. Открытие, закрытие при урегулированных остатках, переименование, архив, заморозка, история, выписки PDF/CSV, лимиты, доступ участников, реквизиты собственного namespace, финансовые цели, копилки, округление покупок, автопополнение между своими счетами. Стартовый грант — через механизм из раздела 8.
- [ ] TZ-12.04: Совместные счета: приглашения, доли/права, подписи, лимиты, история, выход участника, урегулирование остатка. Не предоставляй доступ к личным счетам других участников.

### TZ-13 — Переводы и платежи

Этап 5; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-13.01: Внутри одного банка, между своими счетами в разных банках, между пользователями и организациями, по username, внутреннему ID счёта/карты, QR и платёжной ссылке. Избранные, шаблоны, комментарии, запрос средств, разделение чека, совместный сбор, массовые выплаты, отложенные/регулярные переводы, автоплатежи, предварительная проверка реквизитов с минимальным раскрытием информации, подтверждение и квитанция. Каталог виртуальных услуг (связь, подписки, коммунальные услуги, транспорт и т. п.) только для тестовых поставщиков.
- [ ] TZ-13.02: Перед выполнением показывай сумму, валюту, получателя, банк, комиссии, курс, общий расход и условия отмены. Любые изменившиеся данные требуют повторного подтверждения. Состояния: draft, pending_confirmation, processing, settled, failed, cancelled, reversed, expired. История, retry, идемпотентность, корректные ошибки. Отмена после финального расчёта — только предусмотренный возврат/компенсация, а не удаление проводки.

### TZ-14 — Собственные виртуальные карты

Этап 5; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-14.01: Поддержи дебетовые, кредитные, предоплаченные, одноразовые, мультивалютные, премиальные, корпоративные и дополнительные карты. Каждый банк выпускает карты при наличии лицензии и членства в собственной ПС.
- [ ] TZ-14.02: Мгновенный выпуск, выбор дизайна банка, собственный дизайн с модерацией, привязка счёта, срок действия, статус, лимиты, заморозка/разморозка, перевыпуск, закрытие, категории операций, интернет-оплаты, подписки, токены кошелька, история авторизаций, уведомления, кешбэк.
- [ ] TZ-14.03: Карточные идентификаторы в выделенном тестовом диапазоне **с собственным форматом**, например `SIMCARD-<issuer>-<serial>-<checksum>`. Не выпускай идентификаторы, которые могут быть приняты реальными карточными сетями как PAN. Если адаптеру тестового UI нужен числовой номер, используй отдельное поле/внутренний allowlist с явно обозначенным тестовым контекстом, никогда реальный BIN и никогда валидность алгоритма Луна как условие приёма.
- [ ] TZ-14.04: Симулированный защитный код и PIN только для внутреннего протокола, отдельные от реальных карт. Храни проверяемые секреты защищённо; не логируй, не отправляй в Telegram, не отображай посторонним. Введи лимиты попыток, ротацию, повторную аутентификацию для чувствительных операций.
- [ ] TZ-14.05: Система принимает только зарегистрированные, активные, выпущенные внутри мира карты и токены. Обычные банковские номера/карты отклоняются до сохранения, аналитики и логирования. Формы ввода явно маркированы как внутренний тестовый идентификатор, не создавай универсальную форму сбора реальных карточных реквизитов.
- [ ] TZ-14.06: Токенизация: отдельный scoped токен для конкретного устройства/торговца, срок действия, отзыв, защита от повторного использования, одноразовые токены для оплаты и привязка к сумме/мерчанту/намерению платежа.

### TZ-15 — Собственная платёжная сеть

Этап 5; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-15.01: Разработай независимую ПС с оригинальным именем и логотипом, открытой спецификацией внутреннего протокола, реестром банков-эмитентов/эквайеров, merchants, торговых точек, терминалов, карт и токенов. Никакой связи с настоящими платёжными сетями.
- [ ] TZ-15.02: Жизненный цикл: payment intent → проверка мерчанта и терминала → валидация внутренней карты/токена → проверка лицензий, лимитов, доступности средств и рисков → при необходимости подтверждение клиентом → authorization/hold → capture → clearing → settlement → чек/уведомление. Поддержи отказ, отмену, истечение, частичное/множественное списание в пределах резерва, частичный/полный возврат, dispute, chargeback, апелляцию, арбитраж и финализацию. Опиши неизменяемые события, переходы и TTL каждого состояния.
- [ ] TZ-15.03: Платёжный шлюз, hosted checkout, QR, ссылки, виртуальная бесконтактная оплата через собственный токен, интернет-магазины, рекуррентные платежи, предавторизация, разделение платежа, массовые выплаты и расчёт с торговой точкой.
- [ ] TZ-15.04: Мультивалютные платежи, явное раскрытие курса и комиссий, фиксация котировки либо безопасная повторная проверка, settlement валюты торговца.
- [ ] TZ-15.05: Клиринг, interchange в рамках симуляции, комиссия сети, эквайера и эмитента, возврат комиссий по тарифам, клиринговые файлы/отчёты, взаимозачёт, гарантийное обеспечение участников.
- [ ] TZ-15.06: Участники регистрируются после оплаты сбора, проверки лицензии и внесения требуемого обеспечения; ключи на участника, ограниченные разрешения и отзыв.
- [ ] TZ-15.07: Контракты API: version, request ID, idempotency key, timestamp, nonce, authentication, подпись, payload schema, status, error code. Используй проверенные криптобиблиотеки и каноническое представление данных, не изобретай криптографию.
- [ ] TZ-15.08: Платёжные ссылки и QR содержат непрозрачный ID либо подписанное намерение, но не секреты. Срок действия, сумма, валюта, получатель и защита от подмены. Нельзя вызвать платёж просто просмотром ссылки.
- [ ] TZ-15.09: Webhook: подпись, уникальный event ID, replay protection, retry с backoff, dead-letter, журнал доставки, повторная доставка по запросу. Статус платежа проверяется на backend.
- [ ] TZ-15.10: Не разрешай сторонним разработчикам задавать произвольный баланс, самостоятельно эмитировать деньги или обходить Ledger через API.
- [ ] TZ-15.11: Документируй собственную платёжную сеть как отдельный продукт: схема участников, onboarding, сообщения, эндпоинты, state machine, примеры успешной/отклонённой оплаты, возврата, клиринга, подписок, idempotency, ошибок, авторизации, безопасности, тестовые векторы и sandbox.

### TZ-16 — Торговые точки, эквайринг, терминалы и банкоматы

Этап 5; P1; зависимости: F-004. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-16.01: Торговый эквайринг и интернет-эквайринг: регистрация организации/магазина/точки, платные лицензии и подключение, договор и тариф, checkout, счета на оплату, QR, ссылки, кассиры, отчёты, возвраты, споры, выплаты на бизнес-счёт, список терминалов, управление API-ключами и webhooks, аналитика продаж и комиссий.
- [ ] TZ-16.02: Создай Terminal SDK на Rust для Linux, Windows и Android; первым делом — Linux. Эмулятор физического POS-терминала и банкомата с самостоятельным пользовательским интерфейсом. Возможность в будущем запустить на небольшом Linux-устройстве с дисплеем, клавиатурой/тачскрином и термопринтером.
- [ ] TZ-16.03: POS: регистрация устройства, уникальный ID, одноразовый activation code, device key, привязка к торговой точке, кассир, создание платежа, QR/тестовый токен, отказ, отмена, возврат, история, смены, X/Z-отчёты симуляции, печать демонстрационного чека, диагностика, удалённая настройка допустимых параметров, отзыв устройства, обновления. Офлайн нельзя считать финансовую операцию завершённой; повтор после восстановления связи идемпотентный.
- [ ] TZ-16.04: Поддержи безопасный аппаратный адаптер к термопринтеру и считыватель собственных тестовых меток NFC/QR. Не считывай банковские EMV-данные, магнитные дорожки, реальные PIN или карты; не эмулируй реальные платёжные карты и не подключайся к реальной банковской инфраструктуре. Для бесконтактной оплаты — собственный токенизированный протокол с подтверждением клиента. Физические чеки не являются фискальными, содержат заметную маркировку симуляции.
- [ ] TZ-16.05: ATM: зарегистрированный эмулятор, просмотр баланса, переводы, виртуальное внесение/снятие средств из внутренней кассы, проверка доступности виртуальной наличности, инкассация как учётное действие, чек. Никаких реальных купюр, устройств выдачи денег и внешних ATM-сетей.

### TZ-17 — Сбережения, вклады и накопления

Этап 8; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-17.01: Срочные, накопительные, пополняемые, с частичным снятием, фиксированной/плавающей ставкой, капитализацией и автопродлением. Версионированный договор, выбор банка и валюты, график начисления, прогноз доходности, досрочное закрытие и пересчёт по условиям, выплата процентов, цели, копилки, автосбережения, округление покупок. Проценты отражаются как расход банка и обязательство/выплата клиенту, не появляются без соответствующих проводок. Привязка плавающих ставок к опубликованной ставке ЦБ по правилам договора. Jobs начисления идемпотентны, учитывают даты, точность, закрытие и изменение ставки.

### TZ-18 — Кредитование и управление риском

Этап 8; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-18.01: Потребительские кредиты, кредитные карты, кредитные линии, овердрафт, рассрочка, виртуальная ипотека на внутриигровое имущество, бизнес-кредиты, рефинансирование и реструктуризация. Заявка, лимит, игровая кредитная история, прозрачный скоринг исключительно по данным симуляции, автоматическое/ручное решение, предложение, договор, выдача, аннуитет/дифференцированные платежи, график, льготный период, процент, частичное/полное досрочное погашение, просрочка, штраф по правилам, кредитные каникулы, закрытие, обеспечение и дефолт.
- [ ] TZ-18.02: Кредитование ограничено капиталом, ликвидностью, лицензиями, риск-лимитами банка и платёжеспособностью игровой модели. Считай эффективную стоимость кредита и показывай её как условный показатель симуляции. Не используй чувствительные реальные атрибуты пользователей для скоринга. Не заставляй людей погашать виртуальный долг настоящими средствами. Изменение условий после заключения — только по предусмотренной процедуре. Опиши учёт основного долга, процентов, резервов потерь, списания без удаления истории.

### TZ-19 — Биржа ценных бумаг и инвестиции

Этап 9; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-19.01: Не смешивай валютную биржу с рынком ценных бумаг. Используй общий проверенный matching engine при разных правилах инструментов и settlement.
- [ ] TZ-19.02: Вымышленные компании, банки, акции, облигации, фонды, индексы, виртуальные драгоценные металлы и товарные инструменты. Не привязывай к настоящим активам или биржам.
- [ ] TZ-19.03: Регистрация эмитента, платный выпуск/листинг, проспект с маркировкой симуляции, размещение, аукцион IPO, доли акционеров, реестр владельцев, корпоративные события, дробление, выкуп, дивиденды из средств эмитента, купоны, погашение, дефолт, делистинг.
- [ ] TZ-19.04: Брокерский счёт, лицензированные брокеры, портфели, доступный и заблокированный инвентарь, котировки, графики, заявки market/limit, история, комиссии, DvP-расчёт, депозитарный учёт, отчёты доходности и налогов симуляции.
- [ ] TZ-19.05: Сбор капитала для реальных внутриигровых организаций, а не выпуск декоративных акций. Акция банка имеет права по уставу, не даёт системного доступа. Прибыль/убыток организации, дивиденды и стоимость активов рассчитываются по реальным событиям симуляции.
- [ ] TZ-19.06: Рыночные события и NPC-эмитенты могут обеспечивать разнообразие рынка, но их отчёты, сделки и выплаты должны быть воспроизводимыми и финансово учтёнными.
- [ ] TZ-19.07: Торговые ограничения, защита от самоторговли, остановки, корпоративные действия, тесты сохранности количества бумаг. Без плеча/шортов по умолчанию; расширение только после полноценной модели обеспечения.

### TZ-20 — Страхование, кешбэк, подписки и лояльность

Этап 9; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-20.01: Лицензированные виртуальные страховщики: страхование игрового имущества, покупок, транспорта, путешествий, бизнеса, задолженности; оформление полисов, срок, премия, условия, франшиза, заявление, доказательства из симуляции, ручное/автоматическое решение, апелляция, выплата из страхового фонда, резервы, история. Никаких настоящих медицинских или страховых документов.
- [ ] TZ-20.02: Лояльность: категории кешбэка, повышенные предложения, месячный выбор, лимиты, бонусные баллы, уровни, премиальные планы, промокоды, рефералы, подарочные сертификаты, подписки, история начислений, отзыв при возврате. Любое вознаграждение имеет источник финансирования. Защита от циклических платежей ради бесконечного кешбэка и реферального фарма. Подписку можно отменить, условия и ближайшее списание видны заранее.

### TZ-21 — Бизнес, виртуальные компании и предприятия

Этап 9; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-21.01: Платное учреждение компаний, устав и доли, выбор юрисдикции, регистрационный номер собственной системы, виды деятельности, счета в нескольких банках, корпоративные карты, управление сотрудниками, зарплатный проект, массовые выплаты, бюджеты, согласование расходов, отчёты, документооборот, виртуальные налоги, инвойсы и платёжные ссылки, подписки, договоры, каталог товаров/услуг, магазины, запасы, продажи, возвраты, эквайринг, терминалы, кассы, API, webhooks.
- [ ] TZ-21.02: Пользователи могут открывать виртуальные магазины, производственные/сервисные организации, маркетплейсы, обменники, страховые компании, брокеров и биржи по лицензиям. Каждая организация ведёт учёт и имеет ограниченные роли. Поддержи предложения о работе, контракты, заработную плату, закупки, счета между организациями, дивиденды, смену владельцев и ликвидацию. Не допускай реального коммерческого расчёта за товары вне симуляции.

### TZ-22 — Аналитика, отчётность, документы

Этап 9; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-22.01: Личные и бизнес-отчёты: категоризация операций, поиск и фильтры, доходы/расходы, регулярные платежи, подписки, бюджеты, лимиты категорий, финансовый календарь, прогноз остатка, динамика долгов/накоплений, сравнение периодов, экспорт PDF/CSV. Консолидированный баланс нескольких банков с отдельными валютами и явно оценённой конвертацией. Графики только из данных симуляции; прогноз маркируй как прогноз.
- [ ] TZ-22.02: Отчёты институтов: баланс, P&L, cash flow, капитал, ликвидность, резервы, структура кредитов и вкладов, просрочка, комиссии, надзорные показатели. Публичная статистика мира: эмиссия, денежная масса, инфляция игровой корзины, курсы, объёмы торгов, число активных компаний, агрегированные показатели банков. Не раскрывай личные данные в публичной статистике; применяй пороги агрегирования.
- [ ] TZ-22.03: Документы: выписки, чеки, договоры, лицензии, счета, инвойсы, полисы, отчёты, подтверждения. Генерация на сервере, идентификатор, дата, валюта, организация, версия условий, проверка подлинности внутри симулятора и заметная маркировка. Доступ строго владельцу/уполномоченному участнику; никаких публичных прямых URL к чужим документам.

### TZ-23 — Основной сайт, каталог банков и публичная часть

Этап 7; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-23.01: Создай профессиональный лендинг первого банка и всей экосистемы. Полноценные страницы, оригинальная идентичность, понятная навигация, SEO для публичных материалов, адаптивность. Не используй выдуманные отзывы, реальные финансовые гарантии, ложные лицензии и неподтверждённые показатели.
- [ ] TZ-23.02: Страницы основного банка: главная, о банке, карты (дебетовые/кредитные/виртуальные/премиальные), вклады, накопления, кредиты, рассрочка, инвестиции, страхование, переводы, бизнес, эквайринг, тарифы, новости, контакты, помощь, FAQ, правила симуляции, приватность, статус сервисов. Интерактивные калькуляторы кредитов/вкладов, сравнение продуктов, демонстрация карт, текущие курсы собственных валют, ссылки на веб-банк, биржу, Telegram, мобильное приложение и документацию.
- [ ] TZ-23.03: Публичные разделы экосистемы: каталог банков, каталог валют, ЦБ и их решения, реестр лицензий, реестр компаний, биржи, платёжная сеть, условия основания банка и других организаций, тарифы регулятора, внутриигровая экономика, статистика, календарь экономических событий, правила рынка, статус сервисов. Детальная страница каждого банка с брендом, активными продуктами, ставками, тарифами, валютами, лицензией, статусом и публикациями. Все опубликованные данные берутся из backend и версионируются. У владельцев организаций — редактор своих публичных страниц с ограниченным безопасным набором компонентов (не произвольный HTML/JS).

### TZ-24 — Веб-банк и кабинеты участников

Этап 7; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-24.01: Главный экран: баланс выбранного банка, переключатель банков, счета, карты, быстрые платежи, последние операции, предстоящие платежи, вклад/кредит, уведомления, финансовые цели и компактная аналитика. Персонализация порядка разделов без потери читаемости.
- [ ] TZ-24.02: Полноценные разделы: главная, счета, карты, история, переводы, платежи, обмен валют, биржа, накопления, кредиты, инвестиции, страхование, кешбэк, совместные счета, бизнес, каталог организаций, мои организации, лицензии, заявки, поддержка, профиль и безопасность.
- [ ] TZ-24.03: Отдельные маршруты/пространства: личный кабинет, компания, банк, ЦБ, биржа, регулятор. Явный переключатель текущей организации и роли. Не смешивай собственные личные деньги с деньгами банка, которым управляет пользователь. Всегда показывай источник средств при совершении операции. Ролевые кабинеты институтов доступны в обычном веб-приложении согласно игровым правам; глобальная админка сервера — только в Telegram (раздел 28).
- [ ] TZ-24.04: Обеспечь полный рабочий путь учреждения организации: каталог тарифов → калькуляция сборов и капитала → учредители → документы симуляции → внесение средств → рассмотрение → лицензия → рабочий кабинет. Пользователь видит причину отказа, состояние блокировок и возможность исправить заявку.

### TZ-25 — Мобильное приложение Android и iOS

Этап 11; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-25.01: Функциональный паритет с веб-банком для личного клиента, торговля валютами и ценными бумагами, бизнес-операции и просмотр/управление организациями в пределах прав. Сложные рабочие формы адаптируй под мобильный экран, не просто сжимай desktop. Нижняя навигация: главная, платежи, рынки, продукты, профиль (или обоснованный эквивалент); переключатель банков и организаций в доступном месте.
- [ ] TZ-25.02: Локально упакованные assets, быстрый cold start, системные жесты, safe area, edge-to-edge при поддержке, правильное поведение клавиатуры, нативная кнопка назад, поддержка экранного диктора.
- [ ] TZ-25.03: Биометрическая разблокировка и локальный код доступа как средство защиты сессии, не замена серверной аутентификации. Токены в Android Keystore/iOS Keychain через подходящий bridge; не хранить секреты в открытом web storage.
- [ ] TZ-25.04: Push через доступные системные каналы, без передачи секретов и полных реквизитов; при отсутствии настроенных push credentials — явно сообщать ограничение и использовать in-app/Telegram уведомления. Не подключать внешние платежи, даже если платформа предлагает такие SDK.
- [ ] TZ-25.05: QR-сканер, генерация QR, системный share sheet, безопасные deep links/app links, подтверждение платежей, экран операции, анимация выпуска карты, управление лимитами и подписками.
- [ ] TZ-25.06: Слабая сеть, offline/stale индикаторы, ограниченный кеш разрешённых данных, очистка при выходе, запрет считать офлайн-перевод завершённым. Не сохраняй чувствительные реквизиты в открытом кеше.
- [ ] TZ-25.07: Производительные таблицы/стаканы, WebSocket подписки только на активные экраны, остановка неважных обновлений в фоне.
- [ ] TZ-25.08: APK для тестирования Android, конфигурация подписания release, инструкция сборки для Windows/Linux. iOS: source, конфигурация и инструкция macOS/Xcode, не заявляй о готовом IPA при отсутствии сборки/подписи.

### TZ-26 — Telegram-бот

Этап 10; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-26.01: Реализуй бота на Rust как часть единого контейнера. `/start`, помощь, регистрация через Telegram или безопасная привязка существующего аккаунта, выбор банка, баланс, счета, маскированные карты, последние операции, переводы, запрос средств, QR/ссылки, заморозка карты, обмен валют с предварительным подтверждением котировки, просмотр котировок, уведомления, заявки организаций, поддержка и запуск Mini App.
- [ ] TZ-26.02: Используй Inline Keyboard — кнопки прямо под соответствующим сообщением. Редактируй одно меню при переходах там, где это возможно, добавь «Назад», «Главное меню», подтверждение и отмену. Не дублируй сообщения без причины. Callback содержит короткий непрозрачный идентификатор серверного состояния, привязанный к пользователю, действию, ресурсу и TTL; проверяй его на backend. Callback не заменяет авторизацию. Старые кнопки не должны повторно списывать средства. Обрабатывай ограничения Telegram API и повторную доставку updates.
- [ ] TZ-26.03: Не отправляй полные данные карты, PIN, пароли, токены, чувствительные документы в сообщения. Значимые денежные действия требуют явного подтверждения, при необходимости — защищённый Mini App. Уведомления настраиваемые, с минимальным раскрытием данных. Отдельно информационные уведомления, поддержка, безопасность, платежи и рынки. Не позволяй боту управлять чужим счётом через подмену chat ID/username.

### TZ-27 — Telegram Mini App и единая идентификация

Этап 10; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-27.01: Полноценное банковское Mini App: главная, счета, карты, переводы, платежи, история, биржа валют, инвестиции, вклады, кредиты, кешбэк, аналитика, мои организации, заявки, поддержка, настройки. Дизайн согласован с основным банком и системной темой Telegram; поддержи Back Button, safe area, Haptic Feedback, Main Button только где уместно.
- [ ] TZ-27.02: Пуск в Mini App возможен только для аккаунта, зарегистрированного через Telegram, или аккаунта с предварительно подтверждённой привязкой Telegram. Если привязки нет — покажи безопасный путь регистрации/привязки, не сопоставляй аккаунты автоматически по совпадению имени или email.
- [ ] TZ-27.03: Проверяй Telegram initData строго на backend по актуальной официальной спецификации, подпись, auth_date, TTL, повторное использование, правильный bot token; не доверяй initDataUnsafe и клиентскому user ID.
- [ ] TZ-27.04: Одноразовый обмен подписанного initData на короткую scoped сессию; защита от replay; отдельные audience/права для пользовательской и owner-сессии.
- [ ] TZ-27.05: Привязка требует подтверждения аутентифицированным банковским пользователем и проверенным владельцем Telegram ID; одноразовый токен, срок, запрет повторного использования/подмены. Один Telegram ID не привязывается к двум аккаунтам без явной процедуры разрешения конфликта.
- [ ] TZ-27.06: Отвязка отзывает Telegram-сессии и соответствующие токены; запрети оставить аккаунт без безопасного способа восстановления. Не отправляй пароль в бот.

### TZ-28 — Единственная глобальная административная панель — Telegram Owner Console

Этап 10; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-28.01: Только владелец платформы получает доступ к системному администрированию. Реализуй два интерфейса одной серверной модели прав: inline-меню непосредственно в Telegram и закрытый административный Mini App, запускаемый из бота. Не создавай публичную страницу входа в глобальную админку, роль админа по регистрации или обычный веб-кабинет системного администратора.
- [ ] TZ-28.02: Username используется как дополнительный проверяемый идентификатор/отображение владельца; основная проверка — неизменяемый числовой Telegram User ID, который владелец задаёт доверенным способом. При несовпадении настроенного username (если включена строгая проверка), неверном/отсутствующем ID или неправильной подписи доступ закрыт. Изменение username не даёт прав другому аккаунту. Без настроенного ID глобальная админка отключена. Никакого «первый вошедший становится владельцем».
- [ ] TZ-28.03: Административные команды работают только в приватном чате с ботом. Проверяй права на каждый callback и HTTP-запрос, не только при открытии меню. Admin Mini App — отдельный scoped токен, короткая сессия, step-up подтверждение критических действий, запрет публичного доступа к данным через прямой URL. Скрытие маршрута не является защитой. Уведомляй об ошибочных попытках без раскрытия секретов. Не реализовывай произвольные shell/SQL-команды, Docker socket, файловый браузер всего сервера или просмотр секретов через бота.
- [ ] TZ-28.04: 28.1. Разделы owner-консоли
- [ ] TZ-28.05: Inline-бот должен позволять искать пользователя/организацию, просматривать карточки, управлять статусами и заявками, утверждать/отклонять операции в рамках политики, работать с поддержкой, смотреть ключевые метрики, подтверждать действия. Сложные таблицы, отчёты, формы и графики — в Admin Mini App. Никаких декоративных кнопок, открывающих несуществующие функции.
- [ ] TZ-28.06: 28.2. Критические действия
- [ ] TZ-28.07: Для эмиссии, коррекции, отзыва лицензии, блокировки банка, изменения тарифов, запуска экономического события, восстановления резервной копии и массовых операций: предварительная калькуляция, причины, затронутые сущности, одноразовое подтверждение, TTL, step-up, аудит, идемпотентность, ограничение частоты. Даже владелец не может обойти денежные инварианты. Эмиссия выполняется от имени ЦБ по предусмотренному типу события, а не изменением поля баланса. Системное восстановление данных выполняется отдельной защищённой операционной процедурой; кнопка в боте может запросить/показать состояние, но не должна давать произвольный доступ к файловой системе или бесконтрольному восстановлению production.

### TZ-29 — Поддержка клиентов, споры и уведомления

Этап 10; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-29.01: Система тикетов с категориями, приоритетами, статусами, историей, вложениями, назначением, ответами, SLA внутри симуляции, эскалацией. Каналы: web, mobile, Telegram и кабинеты организаций. Сотрудники банка видят только относящиеся к их организации обращения. Глобальный owner получает уведомление в Telegram о системных вопросах. При споре по платежу связать тикет с операцией, доказательствами, решениями и компенсирующими проводками; не раскрывать лишние данные контрагентов.
- [ ] TZ-29.02: Уведомления in-app, Telegram, email и мобильные push по настройкам: платежи, входы, лимиты, сроки вкладов/кредитов, заявки/лицензии, рыночные события, исполнения ордеров, решения ЦБ, изменения правил, поддержка. Outbox, дедупликация, статус отправки, повтор, шаблоны, локализация, unsubscribe для необязательных рассылок. Финансовая транзакция не зависит от успешной доставки уведомления.

### TZ-30 — API и портал разработчиков

Этап 12; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-30.01: Версионированное REST API `/api/v1`, типизированные запросы/ответы, OpenAPI/Swagger, WebSocket market data, стабильные коды ошибок, пагинация, rate limits, changelog, политика совместимости, request IDs. Раздельные области: auth, accounts, transfers, cards, merchant, payment network, clearing, FX, securities, organizations, licensing, institutions, webhooks, developer sandbox, закрытый owner API. Публичный API не получает доступ к глобальному администрированию.
- [ ] TZ-30.02: Пример групп маршрутов (утвердить контракты после моделирования):
- [ ] TZ-30.03: Портал: Quick Start, архитектура, документация API и ПС, интерактивные примеры, sandbox console, создание приложений, API keys со scopes, срок/отзыв/ротация, журнал запросов, доставка webhooks, тестовые транзакции, SDK downloads, квоты и статистика. SDK минимум Rust, TypeScript, Python; Terminal SDK с эмулятором и примером интеграции Linux-устройства. Примеры интеграции магазина, стороннего виртуального банка, обменника, биржевого клиента, POS и webhook receiver.
- [ ] TZ-30.04: Песочница — отдельный tenant/мир, отдельные ключи, данные, ledger, карты и валютные идентификаторы; не имеет доступа к основному виртуальному миру. Не создавай впечатление, что production проекта работает с реальными деньгами: обе среды исключительно виртуальные. Тестовые средства выдаются только по правилам конкретной среды.

### TZ-31 — UI/UX, бренд и дизайн-система (строго без AI-slop)

Этап 7; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-31.01: Современный профессиональный финтех с собственной идентичностью. Перед кодом определи визуальное направление, аудитории, карту экранов, сценарии и иерархию. Используй принципы Unslop: https://github.com/heydamir/unslop. Изучи их, применяй при проектировании и ревью. Не копируй визуальную идентичность реального банка.
- [ ] TZ-31.02: Собственный логотип, название банка и ПС, палитра, типографика с кириллицей, дизайн виртуальных карт, SVG-иконки, графики и банковские документы. Единая визуальная система, возможность ограниченного брендирования банков-участников. Маркировка симуляции остаётся видимой при любом брендинге.
- [ ] TZ-31.03: Дизайн-токены: semantic colors, поверхности, уровни контраста, spacing, сетка, радиусы, шрифты, веса, line heights, motion, состояния, графики. Табличные цифры для сумм и котировок. Читаемый минус, плюс, валюта и дробная часть; цвет не единственный индикатор статуса/изменения курса.
- [ ] TZ-31.04: Desktop web bank: компактная осмысленная навигация, приоритет балансов и операций, детальные данные по требованию. Exchange desktop: рабочая компоновка график/стакан/ордер/история, достаточно плотная, без случайного декоративного пространства. Mobile: адаптированные экраны, нижняя навигация, нативные паттерны, безопасные зоны, крупные области касания. Telegram: компактность, системная тема, удобство пальцем.
- [ ] TZ-31.05: Светлая/тёмная темы с продуманной контрастностью; без бессмысленных градиентов, свечений, избыточного blur/glassmorphism, эмодзи вместо иконок, карточек для каждого отдельного абзаца, случайных скруглений, огромных текстовых заголовков, чрезмерных декоративных бейджей и фальшивых графиков.
- [ ] TZ-31.06: Состояния loading/empty/error/success/disabled/offline/stale/processing/restricted/hover/focus/active. Ошибки понятны и сохраняют безопасно введённые данные. Для операций: подтверждение, прогресс, финальный результат, квитанция, повтор только при допустимости, объяснение задержек.
- [ ] TZ-31.07: Доступность: клавиатура, логичный tab order, focus, семантика, labels, экранные дикторы, достаточная контрастность, отсутствие зависимости только от цвета, prefers-reduced-motion. Проверяй критические интерфейсы на реальных viewport.
- [ ] TZ-31.08: Никаких placeholder-текстов, фейковых банковских показателей и бессмысленных кнопок в завершённом продукте. Если модуль ещё не готов — явно пометь и не рекламируй как работающий.

### TZ-32 — Анимации и производительность

Этап 13; P2; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-32.01: Добавь красивые осмысленные анимации: переходы экранов, переключение банков и вкладок, выпуск/переворот карты, анимированное изменение баланса после подтверждённой операции, успех платежа, раскрытие деталей, плавные графики, прогресс целей, skeleton, микроотклик кнопок, уведомления и нативная haptic feedback на телефоне. Не показывай успешную оплату до серверного финального статуса. Для биржи анимируй изменение цены ненавязчиво, не мешая чтению и вводу ордера.
- [ ] TZ-32.02: Преимущественно transform/opacity, минимум layout thrashing, отмена анимаций при уходе с экрана, ограничение количества одновременно анимируемых элементов, отключение тяжёлой графики на слабых устройствах, reduced motion. Цель — 60 FPS на типичных устройствах, подтверждаемая профилированием; не обещай универсальные 60 FPS без тестов. Не используй постоянные декоративные анимации на торговом экране.
- [ ] TZ-32.03: Lazy loading, code splitting, минимальный WASM bundle, кеш статических файлов с хешами, сжатие, оптимизация изображений, пагинация, виртуализация длинных списков, оптимальные индексы, SQL EXPLAIN, connection pooling, backpressure, bounded queues, batching, WebSocket coalescing, rate limits. Не отправляй весь стакан при каждом изменении. Не блокируй UI в ожидании тяжёлых операций; финансовые операции нельзя оптимизировать путём отключения проверок.
- [ ] TZ-32.04: Целевые бюджеты, проверяемые на зафиксированном тестовом окружении: первые интерактивные действия мобильного клиента не должны неоправданно задерживаться; отдельно измеряй cold start, загрузку web, P95 API, задержку matching/settlement, FPS, память, объём bundles, количество запросов. Задай численные SLO после baseline-тестов и фиксируй регрессии. Проведи нагрузочные сценарии малого мира, роста до тысяч пользователей и пиков торговли. Не выдавай результаты тестов за реальные при отсутствии запуска.

### TZ-33 — Безопасность и приватность

Этап 13; P0; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-33.01: Сделай threat model: активы, границы доверия, роли, abuse cases, атаки на финансовую корректность и внешний API. Отдельно web, mobile, Telegram, webhook, рынок, организации и ledger.
- [ ] TZ-33.02: Argon2id, криптографически стойкие токены, защищённые cookie HttpOnly/Secure/SameSite по сценарию, CSRF, строгий CORS/CSP, защита от XSS/SQLi/SSRF/IDOR/BOLA, mass assignment, replay, brute force, account enumeration, session fixation, privilege escalation, гонок и повторного исполнения.
- [ ] TZ-33.03: RBAC/ABAC с tenant/world/institution scope, проверка принадлежности ресурсов и лицензий на backend. Тестируй пользователь A против B, сотрудник банка A против B, брокер против ЦБ, игровой регулятор против owner API.
- [ ] TZ-33.04: Храни секреты через env/secrets, не включай их в клиентские bundles. Разные ключи для разных целей, ротация, отзыв, сроки. Не изобретай криптографию. Чувствительные данные шифруй по необходимости; не логируй токены, полный ввод карточных идентификаторов, пароли, защитные коды и initData.
- [ ] TZ-33.05: Webhook/внешние URL: защищай от SSRF, ограничивай исходящие соединения, запрещай private/link-local/metadata назначения и опасные редиректы для пользовательских callback URLs; повторно проверяй DNS/IP при соединении. TLS для внешних интеграций.
- [ ] TZ-33.06: База: отдельные ограниченные роли, отсутствие публичных портов, безопасные миграции, резервные копии с контролем доступа и шифрованием по необходимости, проверка восстановления. Audit Log с субъектом, ресурсом, причиной, результатом, timestamp, request ID.
- [ ] TZ-33.07: Секреты и реальные персональные данные не попадают в тестовые fixtures. Минимизируй собираемую информацию, определяй сроки хранения и удаление. Вложения: размеры, MIME, безопасное хранение, защищённая выдача. Не собирай лишние fingerprint-данные пользователей.
- [ ] TZ-33.08: Исключи взаимодействие с реальными платёжными сетями на уровне зависимостей, API, namespace карт/валют и egress policy. Тестируй негативные сценарии без настоящих карточных данных — с синтетическими запрещёнными форматами. Не оставляй переключатель, который включает настоящие платежи.

### TZ-34 — Антифрод, рыночный надзор и злоупотребления экономикой

Этап 13; P0; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-34.01: Настраиваемые прозрачные правила: частота платежей, превышение лимитов, неизвестные карты/терминалы, множественные ошибки, необычная активность, подозрительная эмиссия, бонусный фарм, циклический кешбэк, поддельные организации, конфликт интересов, self-trading, искусственный оборот, аномальные ордера и нарушения лицензий. Риск-скоринг на данных симуляции, журнал срабатываний, ограничения, ручное рассмотрение, объяснение и апелляция. Не используй реальные чувствительные признаки людей. Ложное срабатывание не должно уничтожать деньги или историю.
- [ ] TZ-34.02: Механика предотвращения экономических эксплойтов: неограниченного создания кредитов/депозитов, арбитража округления, двойного возврата, повторной регистрации для гранта, отмены заявки после исполнения, повторного клиринга, использования залога дважды, оплаты лицензии средствами ещё не активированного банка/валюты, продажи несуществующих ценных бумаг. Добавь автоматические проверки инвариантов и отчёты о расхождениях; при критическом нарушении перевод затронутого контура в ограниченный режим с сохранением данных и уведомлением владельца.

### TZ-35 — Данные и конфигурация

Этап 1; P0; зависимости: F-001. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-35.01: Не хардкодь домены, секреты, username, тарифы, ставки, суммы гранта, валютные параметры, лицензии или тексты в обработчиках. Конфигурация валидируется на старте, без небезопасных fallback.
- [ ] TZ-35.02: Это шаблон переменных, не реальные значения. Разработчик обязан документировать обязательность, формат и безопасное получение каждого параметра. Для опциональных SMTP/Redis/push применяй явный disabled state. Защита от real money жёсткая в коде и архитектуре, не конфигурационный режим.
- [ ] TZ-35.03: Минимальные доменные сущности БД: users, identities, sessions, organizations, memberships, roles, jurisdictions, currencies, central_banks, treasury_accounts, licenses, applications, fee_schedules, fee_quotes, capital_subscriptions, collateral, banks, reserve_accounts, financial_products, agreements, ledger_books, ledger_accounts, journal_entries, postings, holds, transfers, cards, card_tokens, merchants, terminals, payment_intents, authorizations, captures, refunds, disputes, clearing_batches, settlements, fx_markets, orders, trades, market_events, securities, holdings, corporate_actions, loans, repayments, deposits, accruals, policies, notifications, support_tickets, audit_events, outbox, jobs. Это ориентир, не требование копировать названия. Спроектируй ограничения, уникальные ключи, связи, индексы, статусы, tenant scope и retention. Опубликуй ERD и обоснуй модель хранения.

### TZ-36 — Локализация

Этап 7; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-36.01: Русский по умолчанию, английский как второй полноценный язык; поддержка переключения в web/mobile/Telegram. Все пользовательские тексты, ошибки, уведомления, продукты, документы и доступные языковые версии статей через систему локализации. Формат чисел и дат по locale, точность по валюте, часы по пользовательскому часовому поясу; финансовый расчёт выполняется по зафиксированным серверным правилам. Избегай хардкода текстов, обрезания длинных русских слов, неправильного множественного числа.

### TZ-37 — Тестирование и критерии приёмки

Этап 13; P0; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-37.01: Unit, integration с PostgreSQL, property-based, end-to-end, concurrency, security, API contract, load, recovery, UI, mobile, Telegram и экономические сценарии. Создай воспроизводимые fixtures и seed, сценарии с несколькими пользователями, банками и валютами. Отдельные тестовые БД, отсутствие реальных данных.
- [ ] TZ-37.02: Новый пользователь регистрируется, получает ровно один виртуальный грант, выпускает карту, делает покупку в тестовом магазине, получает чек, видит списание и возврат. Повтор запроса не дублирует списание.
- [ ] TZ-37.03: Пользователь создаёт компанию, зарабатывает виртуальные средства, вместе с другими учредителями вносит капитал, оплачивает сбор и получает лицензию коммерческого банка. При недостатке суммы банк не создаётся; при отказе возврат и удержание сбора соответствуют тарифу.
- [ ] TZ-37.04: Второй банк подключается к ПС, выпускает карту, принимает клиента, проводит перевод в первый банк и карточный платёж через другого эквайера. Сверяются книги каждого банка и резервные счета ЦБ.
- [ ] TZ-37.05: Пользователь создаёт новую валютную зону, оплачивает сбор существующей валютой, блокирует обеспечение, получает ровно один ЦБ и новую валюту. Неавторизованный пользователь не может эмитировать её. Перезапуск seed не создаёт дубликатов денег.
- [ ] TZ-37.06: Биржа принимает два встречных FX-ордера с обеспечением, исполняет частично/полностью, рассчитывает обе стороны атомарно, взимает комиссию, обновляет стакан и OHLCV. Отмена освобождает остаток, конкурирующая отмена не ломает fill.
- [ ] TZ-37.07: Недостаток ликвидности: рыночная заявка не тратит больше max budget, FOK не исполняется частично, пустой стакан не показывает выдуманный курс, остаток средств не исчезает.
- [ ] TZ-37.08: Перезапуск между reserve/match/settlement/notification: восстановление без повторных расчётов, потерь активов или вечных блокировок. WebSocket восстанавливает sequence после разрыва.
- [ ] TZ-37.09: Клиент открывает вклад, получает проценты единожды за период, берёт кредит, погашает частично/полностью. Весь цикл отражается в учёте банка и клиента, корректно при смене ставки.
- [ ] TZ-37.10: Банк не соблюдает норматив, получает предписание, восстанавливает ликвидность или проходит санацию/ликвидацию с выплатами по правилам. Нельзя скрыть убыток изменением баланса.
- [ ] TZ-37.11: Пользователь покупает вымышленную акцию, получает дивиденд из прибыли компании, продаёт актив; количество выпущенных бумаг и остатки сходятся.
- [ ] TZ-37.12: Telegram-регистрация и привязка, Mini App, обычный пользователь получает отказ в owner API. Проверка поддельного/просроченного initData, replay и переназначенного username. Настоящий владелец управляет через inline и Admin Mini App.
- [ ] TZ-37.13: Неизвестный тестовый идентификатор, запрещённый формат карты, чужой токен, чужой банк, чужой мир и sandbox credentials отклоняются. Не обрабатывай реальные карточные данные в тестах.
- [ ] TZ-37.14: Сторонний виртуальный магазин проходит интеграцию по публичной документации, а Linux terminal emulator проводит оплату/возврат и печатает маркированный виртуальный чек.
- [ ] TZ-37.15: Compose запускается с пустой БД, миграциями, healthcheck, существующим Traefik/Coolify и нужными доменами; БД не доступна из интернета. Backup восстанавливается в отдельную проверочную среду.
- [ ] TZ-37.16: Android APK устанавливается и проходит основные сценарии; desktop/mobile web, Mini App и интерфейсы организаций проверены на ошибки, доступность, длинные русские тексты и слабую сеть.
- [ ] TZ-37.17: Финансовые инварианты проверяй после каждой случайно генерируемой цепочки операций: баланс проводок, доступность средств, резервы, уникальность событий, количество ценных бумаг, ограничения эмиссии, отсутствие необъяснимого появления денег. Проведи тесты исчерпания лимитов и злоупотреблений. Функция не считается готовой без рабочей backend-логики, UI/API по назначению, контроля доступа, обработки ошибок, персистентности, тестов и документации.

### TZ-38 — Наблюдаемость, эксплуатация и резервное копирование

Этап 13; P0; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-38.01: Структурированные логи Tracing, request ID, correlation ID, transaction ID, метрики, health/readiness, закрытый Prometheus-совместимый endpoint, алерты владельцу через Telegram, состояние БД, latency, очередь jobs, доля ошибок, память, диск, сверка Ledger, незавершённые расчёты и аномалии matching engine. Не раскрывай приватные метрики и детали инфраструктуры через публичный status page. Публичный статус — агрегированное состояние сервисов и опубликованные инциденты.
- [ ] TZ-38.02: Автоматические резервные копии PostgreSQL и необходимых файлов, отдельно защищённая конфигурация секретов, политика хранения и ротации, контроль целостности, инструкции восстановления и тестовое восстановление. Не копируй работающий volume БД как единственную стратегию backup. Согласованность между данными и журналами. Документируй RPO/RTO как целевые параметры, измеряй их. Предусмотри режим обслуживания, безопасную миграцию, rollback версии с учётом совместимости схем, план восстановления при сбое после миграции.
- [ ] TZ-38.03: Скрипты запуска, обновления, backup/restore, проверки окружения, локальной разработки и генерации тестового мира. Сборка reproducible насколько позволяет toolchain. Минимальный runtime образ, непривилегированный пользователь, graceful shutdown, healthcheck, ограничения логов, закрытая БД. Coolify/Traefik — единственный внешний слой маршрутизации/TLS, без дублирующего прокси.

### TZ-39 — Документация и спецификации

Этап 13; P2; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-39.01: Создай подробную документацию для пользователя, владельца платформы, владельца банка, администратора ЦБ, торговца и разработчика. Минимальный комплект:
- [ ] TZ-39.02: Добавь ERD, диаграммы последовательностей, state machines, схемы проводок, описание ролей и матрицу полномочий, формулы ставок/курсов/резервов/комиссий и rounding, примеры API, правила версионирования, ограничения симуляции. Для собственной ПС и межбанковских сообщений предоставь формальную спецификацию, тестовые векторы и рабочие примеры интеграции. Сторонний разработчик должен суметь написать тестовый терминал или банковский клиент без чтения внутреннего исходного кода.
- [ ] TZ-39.03: README на русском и английском: назначение, скриншоты реального интерфейса, предупреждение о виртуальности, установка, структура, ссылки на документацию, известные ограничения. Добавь лицензию проекта по согласованию с владельцем; не заявляй прав на сторонние ресурсы. Не публикуй секреты, персональные данные и чужие проприетарные материалы.

### TZ-40 — План разработки и контроль объёма

Этап 0; P1; зависимости: —. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-40.01: Разработай подробный TODO.md, декомпозируй каждую функцию данного ТЗ на проверяемые задачи. Для каждой: ID, зависимости, приоритет, этап, критерии приёмки, статус, ссылка на тест/код, известные ограничения. Веди матрицу трассировки «раздел ТЗ → реализация → тест». Не удаляй требования при сложностях и не отмечай незавершённые задачи выполненными.
- [ ] TZ-40.02: После каждого этапа запускай реально доступные проверки: `cargo fmt --check`, `cargo clippy` с согласованным набором предупреждений, `cargo test`, интеграции, сборки приложений, frontend/E2E, `docker compose config`, build и smoke tests, если окружение позволяет. Версии и зависимости проверяй по официальным источникам. Не обещай будущую фоновую работу; выполняй доступную работу в текущей сессии, сохраняй состояние и позволяй продолжить с конкретной задачи.

### TZ-41 — Правила работы ИИ-разработчика и передача результатов

Этап 0; P1; зависимости: —. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-41.01: Не подменяй реализацию макетами, случайными данными, заглушками API, неработающими кнопками или фиктивными успешными ответами. Демоданные допускаются только как помеченные seed/fixtures с воспроизводимым финансовым учётом.
- [ ] TZ-41.02: Не принимай критические архитектурные решения незаметно. Веди ADR для финансовой модели, выбора стека, денежных инвариантов, торгового движка, безопасности и deployment. Незначительные детали выбирай самостоятельно; блокирующие вопросы формулируй конкретно.
- [ ] TZ-41.03: При уже существующем репозитории сначала прочитай README, TODO, архитектуру, код и историю; сохраняй рабочую функциональность, не переписывай проект без причины. Не сливай PR в основную ветку без разрешения. Если репозиторий не предоставлен — создай локальный проект, подготовь архив и инструкции Git.
- [ ] TZ-41.04: Не скрывай ошибки сборки, непроверенные мобильные возможности, ограничения SDK/среды и отсутствующие credentials. Не выдумывай результаты тестов и скриншоты. Не добавляй настоящие интеграции платежей «на будущее».
- [ ] TZ-41.05: После каждого этапа обновляй TODO.md, CHANGELOG.md, архитектурные решения и документацию, предоставляй версию, что реализовано, результаты проверок, известные проблемы, что осталось, команды запуска и изменённые переменные окружения.
- [ ] TZ-41.06: Передавай актуальный архив исходников или ссылку на конкретную ветку/PR при доступе к репозиторию, сборочные артефакты Android, реальные скриншоты новых интерфейсов, примеры API и краткую инструкцию ручной проверки. Не включай `.env`, ключи, базы с реальными пользовательскими данными, build cache и лишние гигабайты зависимостей.
- [ ] TZ-41.07: Общайся с владельцем на русском. Отчёт — конкретный, без рекламного текста. Для каждого ограничения укажи, что именно проверено и что нет. Не требуй вручную настраивать то, что можно безопасно автоматизировать.

### TZ-42 — Definition of Done

Этап 13; P1; зависимости: проверенное API / базовые этапы. Приёмка: выполнить соответствующий раздел ТЗ и относящиеся сценарии §37.

- [ ] TZ-42.01: Проект считается завершённым только после выполнения всех требований и проверяемых сценариев. Пользователь должен иметь возможность с нуля зарегистрироваться, заработать виртуальные средства, открыть счета в разных банках, выпустить карту, заплатить через собственную ПС, торговать вымышленными валютами на бирже, оформить вклад и кредит, создать компанию, накопить/собрать капитал, оплатить учреждение своего банка, получить лицензию, управлять банком, участвовать в межбанковском рынке и подать заявку на собственную валютную зону с отдельным центральным банком. Каждое действие обязано иметь корректные экономические последствия, аудит, права доступа и возможность восстановления после сбоя.
- [ ] TZ-42.02: Владелец платформы управляет инфраструктурой только через защищённые Telegram-интерфейсы. Сайты и сервер работают в одном контейнере `app`, служебная БД — в том же Compose-проекте, существующий Traefik предоставляет TLS и маршрутизацию. Обычные банковские карты и реальные деньги не принимаются нигде.
- [ ] TZ-42.03: Начни с этапа 0, создай структуру репозитория и полный план, затем переходи к реализации этапов. Не останавливайся на красивом интерфейсе, если финансовое ядро и экономика не работают.
