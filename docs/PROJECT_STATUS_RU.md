# SQLite Candidate 9 — уточнение текущего статуса

Основной контур и активный QA теперь SQLite, без обязательного PostgreSQL. 12 fixture-сценариев адаптированы, 374 Python-проверки прошли. Миграция 0016 исправляет аудит и порядок событий. Полный Rust/HTTP паритет, перенос существующих данных, Docker и Telegram ещё не подтверждены. Исторические статусы ниже отражают соответствующие прошлые версии, а не новые фактические live-проверки.

# Velora Finance — состояние проекта на v0.22.0

**Полный текущий реестр, не обещание готовности.** Срез по архиву v0.22.0, текущим исходникам, историческим релизам и исходному ТЗ. Все валюты/активы — вымышленные. 1 VLR ≈ 1 USD только как игровой ориентир покупательной способности. Никаких реальных платежей. Статус **частично** означает наличие исходников и/или UI, но не прохождение всех критериев. Статус **открыто** означает отсутствующую основную реализацию. Ни один раздел ТЗ не закрыт как production: общий P0 блокер сохраняется. Полный детальный backlog с требованиями — `TODO.md`, неизменяемая первичная спецификация — `SPECIFICATION.md`.

## 1. Текущая версия — что сделано

v0.22.0: Git bundle, ручной CI, source guard, manifest/lockfile/binary verification, deployment preflight, hardened panel runner. 54 Python tests PASS; GitHub workflow, Rust, SQL, Docker, Telegram, mobile NOT RUN. Репозиторий обнаружен пустым, direct Git недоступен; импорт не выполнен удалённо. Новых денежных процедур и миграций нет. См. `RELEASE_V022.md`.

v0.21.0: bounded panel QA runner, disposable PostgreSQL without Docker, Telegram transport/preflight/trial, configurable DB and password slots. 22 Python tests PASS, actual remote/SQL/Rust/Telegram NOT RUN. See `RELEASE_V021.md`.

v0.20.0: TOTP/recovery, AES-GCM, атомарное потребление proof и отзыв сессий, step-up для пароля, developer keys и Mini consent, web settings и Tauri login, независимый build runner. Миграция 0026 не меняет Ledger. Исходники без server build, подробности в `RELEASE_V020.md`.

Предыдущий v0.19.0: Mini App read-only (HMAC, короткие scoped сессии, replay, согласие/повторная проверка пароля, отзыв, журнал, 4 экрана, команда бота, конфигурация и CSP); мобильные CRUD получателей/шаблонов/бюджетов, пагинация и исправление retry/session state. 22 пункта с уровнем проверки в `RELEASE_V019.md`. Миграция 0025, никаких новых денежных проводок. Из прежних версий все исходники сохранены.

## 2. Состояние всех 42 разделов ТЗ

| ID | Раздел | Что есть в исходниках | Что ещё не сделано / требуется | Статус |
|---|---|---|---|---|
| TZ-01 | Границы симуляции | SIM namespace, маркировка, вымышленные валюты/карты | Полный запрет cross-world, негативные тесты интеграций и real-data leakage | Частично |
| TZ-02 | Продукты и участники | Личные кабинеты, банки, ЦБ, бизнес, рынок, магазин, support | Связать все институты в единую полноценную экономику, универсальные роли и продукты | Частично |
| TZ-03 | Технологии | Rust/Axum/SQLx, PostgreSQL, HTML/JS, Tauri, Rust SDK | Компиляция, lockfiles, согласование Leptos/WASM, Rust matching, полноценные domain crates, WS, outbox | Частично |
| TZ-04 | Монорепозиторий | Корневой workspace backend/money/terminal; отдельный Tauri workspace внутри монорепозитория | Проверенные сборки компонентов и packaging, лицензия владельца | Частично |
| TZ-05 | Coolify/Traefik | Compose app/migrate/Postgres, два хоста, разделение credentials | Реальный Docker build/upgrade, проверка Coolify и TLS, external DB/restore | Частично |
| TZ-06 | Ledger | Double-entry posting pairs, idempotency, FX/PvP, DvP, reserve accounts, проверки | Полный COA, multi-leg accounting, replay/reconciliation, trial balance, close day, доказанные инварианты и concurrency | Частично |
| TZ-07 | Мир/валютные зоны | Стартовые VLR/NVA/ELN и три ЦБ | Платное учреждение новых валютных зон/ЦБ, внешнее обеспечение, отдельные миры/sandbox, жизненный цикл валют | Частично |
| TZ-08 | Тарифы и экономика | Гранты, сборы/капитал/залог компаний/банков, магазины и задания | Версионированный универсальный quote/TTL lifecycle, регулярные сборы, налоги, экономика производства, антифарм | Частично |
| TZ-09 | Коммерческие банки | Заявки, регулятор, активация, роли, balance, product drafts | Много учредителей, рабочие продукты новых банков, P&L, ликвидность, санация, гарантии вкладов, лицензии lifecycle | Частично |
| TZ-10 | Межбанк | VLR RTGS, счета в других банках | Все валюты/банки, очереди, клиринг/netting, комиссии, repo, межбанковские кредиты, ликвидность | Частично |
| TZ-11 | FX | Спот NVA/VLR и ELN/VLR, GTC/IOC, частичные исполнения, self-trade prevention, стакан, candles API, watchlist | Rust matching/recovery, отдельные биржи, order types, fee model, realtime WS/charts, market surveillance, риск/деривативы после spot | Частично |
| TZ-12 | Счета и идентификация | Username/Argon2, сессии, пароль, счета, Telegram link и Mini consent, TOTP/recovery source | Проверка TOTP и ротации ключей, passkeys, email verify/reset, joint accounts, account close/transfer, privacy export/deletion, sandbox | Частично |
| TZ-13 | Переводы | Внутрибанковские, VLR RTGS, адресная книга, шаблоны, запросы и приватные ссылки, receipts | Межвалютные, QR/hosted checkout, регулярные/mass, group split, публичные безопасные ссылки, полноценные reversal/fees | Частично |
| TZ-14 | Карты | Виртуальный ID, выпуск, freeze/unfreeze/close, несколько дизайнов | Мультибанк/типы/лимиты, internal PIN/tokens, подписки, category controls, переиздание и полноценные роли | Частично |
| TZ-15 | Velora Pay | Intent/hold/capture/cancel/refund/expiry, история | Мультибанк/FX, acquirer/issuer/clearing, partial/multi-capture, fees/interchange, disputes, signed webhooks и recurring | Частично |
| TZ-16 | POS/ATM | Точки, device API, ключи, Rust SDK/CLI, demo чек, виртуальный ATM/кошелёк | Кассовые смены, инкассация, самостоятельный ATM, отдельные ключи, принтер/QR/NFC, аппаратная интеграция | Частично |
| TZ-17 | Вклады | Срочные вклады, резерв процентов, погашение/досрочное закрытие | Накопительные, пополнение/частичное снятие, капитализация, авто-продление, плавающие ставки, все банки | Частично |
| TZ-18 | Кредиты | Потребительский кредит, частичное погашение, просрочка | Scoring, графики, кредитные линии/ипотека/бизнес, обеспечение, реструктуризация, риск и резервы | Частично |
| TZ-19 | Инвестиции | Доли, первичные/вторичные предложения, DvP, портфель, распределения сверх капитала | Фондовая биржа/matching, брокеры/депозитарий, облигации/фонды, права акционеров, дивиденды из проверенной прибыли | Частично |
| TZ-20 | Страхование/лояльность | Защита покупок Luma, резерв/премия/выплата, двухсторонний recall; кешбэк | Независимые лицензированные страховщики, иные случаи, solvency, споры/апелляции, категории бонусов/подписки | Частично |
| TZ-21 | Бизнес | Платное учреждение, капитал, взносы/выплаты, счета, POS, задания, доли | Много владельцев, employees/payroll, бюджеты/подписи, закупки, производство, налоги, отчётность, ликвидация | Частично |
| TZ-22 | Аналитика/документы | Фильтры/пагинация, точные сводки, CSV, бюджеты, категории/заметки, JSON receipts | Полноценные подписанные PDF, аналитика бизнеса/банков, P&L, календарь, категории auto, net budget/refund, market valuation | Частично |
| TZ-23 | Публичный сайт | Лендинг, каталог, портал разработчиков | Полные страницы продуктов, FAQ/правила/status/news, SEO, публичные страницы учреждений, редактор компонентов | Частично |
| TZ-24 | Веб-банк | Рабочие интерфейсы существующих API, responsive, роли, личные/бизнес/регуляторные кабинеты | Полный паритет всех будущих модулей, multi-role UX, сквозные сценарии на настоящем backend | Частично |
| TZ-25 | Android/iOS | Исходники Tauri: счета, история, отчёты, бюджеты CRUD, получатели/шаблоны CRUD, переводы, карты/сессии, рынки | Native build APK/IPA, secure storage/биометрия, restart-safe idempotency, push, QR, офлайн cache, market trading и business parity | Частично |
| TZ-26 | Telegram бот | Двусторонняя привязка, balance/unread, private sender checks, `/app`, getMe/webhook preflight, bounded Bot API transport and error diagnostics | Inline menu/callback/back, delivery/outbox, полноценные операции с step-up, webhook dedupe и реальный бот-тест | Частично |
| TZ-27 | Telegram Mini App | v0.19: read-only linked/opt-in, HMAC, TTL/replay, scoped sessions, счёт/история/уведомления/карты | Реальный Telegram запуск, регистрация/привязка внутри Mini App, безопасные денежные действия, scoped step-up, полный parity | Частично |
| TZ-28 | Owner Console | Telegram numeric allowlist, private read-only status/schema/jobs | Durable owner audit, role management, typed confirmations, policy/fund actions, jobs/incidents/backups/maintenance mode, owner Mini App | Частично |
| TZ-29 | Support/уведомления | Приватные тикеты, очередь/назначение/переписка, inbox и read markers | SLA, escalation/appeal/disputes, safe attachments, prefs, внешняя доставка email/push/Telegram, durable retries | Частично |
| TZ-30 | Developer platform | REST v1, OpenAPI preview, portal, scoped read-only keys, POS SDK | Sandbox изолированный, SDK TS/Python, полный контракт, scopes/rotation, signed webhook delivery, developer accounts | Частично |
| TZ-31 | UI/UX | Согласованный светлый финтех-референс, тёмная тема, адаптивность; Mini UI, mobile | Accessibility audit, консистентность всех будущих экранов, реальные E2E скриншоты, полноценная EN локализация | Частично |
| TZ-32 | Анимации/производительность | Некоторые адаптивные состояния и ограничение выдачи; Mini reduced motion | Полноценный perf budget, profiling backend/mobile/JS, lazy/virtualization, WS lifecycle и нагрузка | Частично |
| TZ-33 | Безопасность | Argon2, scopes, DB privileges, CSP/Host, session revocation, mini consent/replay/TTL, ограничение попыток, TOTP/recovery/step-up source | Живая MFA-проверка, key rotation, passkeys, password reset, comprehensive step-up, BOLA review, proxy trust, dependency audit/SBOM, pen test, privacy | Частично |
| TZ-34 | Антифрод | Базовые лимиты грантов/кешбэка, self-trade prevention, ограниченные risk checks | Системный антифарм, рыночный надзор/circuit breakers, кредитный риск, abuse, disputes/appeals и правила | Частично |
| TZ-35 | Данные/конфиг | 25 additive migrations, versioned отдельные тарифы, env, checksums | Полная конфигурируемость, world/sandbox, seed scenarios, retention/backup/restore, безопасные upgrade | Частично |
| TZ-36 | Локализация | Русский интерфейс по умолчанию, RU форматирование | Полноценные RU/EN словари, plural/date/amount policies и переводы всех страниц | Частично |
| TZ-37 | QA | Unit/smoke source, Ledger checks, fixture browser, disposable runner, bounded native Linux QA runner and 22 Python tooling tests | Rust/SQL/Docker live, upgrade/restart/concurrency, coverage, native/Telegram E2E, performance/security audit | Частично |
| TZ-38 | Эксплуатация | Healthcheck, request IDs, shutdown, durable DB-local maintenance, job diagnostics | Автоматические backups/проверенный restore, metrics/traces/alerts, внешний durable outbox, rollout/rollback | Частично |
| TZ-39 | Документация | README, архитектура, security, API, ledger, релизы, TODO, исходное ТЗ | Финализация RU/EN, подтверждённые схемы и инструкции, лицензия | Частично |
| TZ-40 | План разработки | Инкременты v0.1–0.19, backlog и traceability | Закрыть P0 и поэтапно весь scope; критерии приёмки каждого блока | Частично |
| TZ-41 | Передача | Полные ZIP, baseline, отчёты, тестовые скриншоты | Репозиторий/CI после согласования владельца, проверенные сборки и native артефакты | Частично |
| TZ-42 | Definition of Done | Критерии сформулированы | Сквозная рабочая система, все live tests, безопасный production, полный scope | Открыто |

## 3. P0 — обязательные блокеры до публичного запуска

1. Реальный Rust toolchain + cargo generate-lockfile (root и mobile), build/test/clippy, dependency audit; исправить фактические compile errors, форматирование.
2. PostgreSQL 17: clean installation 0001–0026, repeat startup, upgrade с данными, checksum/grants, fixed search_path и privileges, DB backup/restore. Не менять старые миграции.
3. Реальные smoke tests на disposable DB: финансовое ядро и все подсистемы, SQL reconciliation, double-spend/replay/race/crash/expiry, no cross-user data, Mini proof/consent/revocation, MFA TOTP/recovery concurrency и ACL. Текущие fixtures не заменяют эти проверки.
4. Реальный Docker/Coolify build/health/readiness/SIGTERM/network и Traefik, без публикации PostgreSQL или лишнего reverse proxy.
5. Security: живые TOTP/step-up тесты, key recovery/rotation, остальные sensitive actions, secure storage, password reset/passkeys, anti-abuse, runtime DB grants и глобальные лимиты, external durable outbox. Реальные Telegram Android/iOS/Web/desktop тесты, Tauri APK/IPA.

## 4. Наиболее крупные ещё не реализованные продуктовые подсистемы

Платное учреждение новых валютных зон и ЦБ; совместные счета и доли подписи; регулярные/массовые переводы и QR checkout; полноценная фондовая биржа, брокеры/депозитарий и облигации; независимые страховые организации; платёжный клиринг всех банков/валют, межбанковские кредиты/repo; универсальные банковские продукты всех лицензированных банков; полноценные P&L и отчётность, санация/ликвидация, гарантия вкладов; изолированный sandbox; полноценная глобальная Telegram Owner Console с управлением; аппаратный POS/ATM и NFC/принтер; мобильный parity, push/secure storage; durable внешние уведомления/webhooks. Отдельно: не подключать реальный финансовый контур ни на одном этапе.

## 5. Рекомендуемая очередность после v0.20

- P0: не продолжать бесконечно на одних fixtures — сначала реальная компиляция/миграции/тесты. Если серверные инструменты всё ещё отсутствуют, делать только проверяемые или изолированные изменения, не вводить рискованные проводки и не объявлять готовность.
- P1: Дальнейший step-up чувствительных действий, secure native storage и recovery незавершённых переводов; затем Mini App parity и доставка уведомлений, QR/links, совместные счета, scheduled transfers.
- P1: после подтверждения ядра — новые валютные зоны/ЦБ, расширение RTGS/FX, банковские продукты и ликвидность; полноценный рынок бумаг, страхование, business economy.
- P2: полировка всех интерфейсов по утверждённому референсу, RU/EN, accessibility, performance, native packaging, полная документация и QA.

**Не использовать процент готовности по числу файлов/маршрутов.** Успешная браузерная fixture подтверждает UI, но не backend/SQL/Telegram/Tauri. Наличие кода не означает прохождение Definition of Done.
