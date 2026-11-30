# SQLite candidate 9 — текущий статус перехода

- Стандартный сервер, Cargo workspace, Compose, ENV и активный live QA используют SQLite. Все 22 smoke-сценария подготовлены без пропуска PostgreSQL fixtures. Исходные PostgreSQL smoke сохраняются отдельно в `tests/legacy_postgres/`.
- `tests/sqlite_fixture.py`: typed fixtures на строго выделенной временной базе, проверка nonce, путей и режима, транзакционная подмена времени только для тестов; проверка и восстановление защитных триггеров. Никаких новых production SQL endpoints.
- `0016_security_audit.sql`: перенос прежних session events, запись `password_changed` в рамках транзакции смены пароля, sequence для порядка сообщений и выбора старых Mini App-сессий. Для старых записей порядок восстанавливается по доступным rowid, не по выдуманным точным timestamp.
- Проверка SQLx-запросов на реальной SQLite через EXPLAIN; это проверка SQL, не Rust typing/bind semantics. `scripts/check-ledger.py` открывает SQLite read-only.
- Исправлены отдельные коды ошибок пароля, состояния MFA, текущей сессии, согласия и replay Mini App; исходники Rust ещё не скомпилированы. Сценарии signed initData и scheduler retries/dead-letter добавлены в Rust tests, не выполнены. Telegram smoke в обычном runner проверяет отключённую интеграцию и отзыв тестовых сессий; отдельная проверка внешнего Telegram остаётся обязательной.
- Полная Python regression: 374/374 (25 новых); полный HTTP run НЕ выполнен — отсутствует собранный бинарник. Полный PostgreSQL data import, Docker, production gate и live Telegram не завершены. Исторический контур сохранён только для сравнения/rollback; удалять единственную старую БД нельзя. Не считать переход полностью проверенным.

---

# SQLite candidate 8 — исторический статус

- **Default runtime source cutover:** root Cargo workspace включает SQLite core и `apps/sqlite-server` вместо `apps/backend`. Dockerfile собирает SQLite binary `velora-server`; Compose имеет один `app` и `sqlite_data`. В `.env.example` нет переменных PostgreSQL. `--init` создаёт файл явно; обычный запуск проверяет существование, права и идентичность схемы. Только development.
- Все 137 прежних деклараций маршрутов, включая 107 API-путей, сохранены; 112 API-обработчиков подключены к SQLite-операциям. Сохранены web/mini/POS assets. Совпадение маршрутов не доказывает совпадение HTTP-семантики, payload и ошибок. Объединение нескольких read models в отдельных транзакциях пока может давать разные snapshots.
- Отчёты: собственные проводки, фильтры, cursor, CSV, точные i128 суммы и дневная аналитика. Governance: роль и приватная очередь. Telegram: polling, link/summary, mini и owner read-only диагностика. Миграция 0015: пять расписаний, audit, retry/dead-letter; одна транзакция с savepoint; outbox пока не имеет полной внешней доставки.
- Default QA runner использует временный SQLite file и изолирует секреты. Из 22 исторических HTTP smoke 12 содержат PostgreSQL-specific fixtures и пока не конвертированы; runner явно сообщает NOT RUN и возвращает nonzero. Rust-тест scheduler добавлен, не исполнен.
- PostgreSQL-миграции 0001–0026 и старый backend не удалены: это сохранённый исходник для сравнения и восстановления, вне default workspace / Compose. `Dockerfile.postgres-legacy`, `compose.postgres-legacy.yaml`, `docs/postgres-legacy.env.example` и legacy QA/ENV скрипты требуют явного выбора. Исторический вариант не проверен после изменения workspace. Старые описания ниже — история, не текущие инструкции.
- `docs/POSTGRES_EXPORT_LEDGER_READONLY.sql` и `scripts/sqlite-reconcile.py` — проверка ledger snapshot по ID, владельцам, валютам, остаткам и проводкам. Это **не импортёр**. История/генезис SQLite отличается от PostgreSQL. Нужны mapping и перенос каждого доменного объекта/события, включая старые сессии, счета, резервные позиции и настройки. Никакого автоматического запуска на пустой БД вместо старой. SQLite не имеет PostgreSQL-ролей: доступ к файлу административный.
- Осталось: реальная Cargo сборка, Rust tests, конверсия 12 legacy fixtures, точный API parity audit (включая ошибки, replay и многокнижные проводки), production-ready импорт/rollback, Docker и Telegram live test. Не обещать релиз до прохождения.

---

# SQLite preview 7 и ранние этапы (исторический отчёт)

По запросу владельца начинается переход с PostgreSQL на SQLite. **Рабочий HTTP-сервер v0.22.0 пока использует PostgreSQL.** Нельзя заменить `DATABASE_URL` на SQLite или удалить PostgreSQL из Compose до завершения переноса. Существующие 26 миграций остаются неизменными. Не запускать новую схему на копии production без проверенного экспортера.

## Реализовано

В `experiments/sqlite-core` находится отдельный Rust/SQLx workspace с собственными миграциями и SQLite-хранилищем: локальный файл, WAL, FULL synchronous, foreign keys на каждом соединении, recursive triggers, 5-second busy timeout, два соединения; денежное ядро с атомарными парными проводками, совместимыми представлениями journal/postings/account_balances; фиксированный genesis, стартовый грант, учетные записи, сессии, перевод VLR, outbox, проверка лицензии, идемпотентность и отзыв сессии. Один writer сериализует проверку прав и списание. Суммы — целые minor units, ограничены сверху; не допускаются отрицательные расходуемые балансы. Сессии здесь только уже выданные хешированные токены: проверка пароля, TOTP и HTTP-слой еще не перенесены.

SQLite не имеет SQL-ролей PostgreSQL: доступ к файлу БД равен административному доступу. Нужна приватная директория (0700), файлы БД и sidecar вне веб-каталогов и Git, один backend instance, локальный диск, а не сетевой filesystem. SQL-триггеры не являются защитой от человека, которому доступен файл или произвольный SQL. У Rust-кода нет публичного HTTP API для этой экспериментальной БД. Не использовать ее для реальных пользовательских данных.

## Второй инкремент

- 0002_personal: бюджеты с фактическим расходом из проводок, контакты, заметки, категории, экспорт, платёжные шаблоны, проверка получателя, счета, история, квитанции и динамический каталог. Новые записи не меняют Ledger. Точные SQL-запросы вынесены в `queries/`, они же исполняются в тестах Python. Приватные функции Rust получают владельца из токена в той же транзакции. Чужие данные отсекаются предикатами и триггерами. Лимиты и суммы сохраняются из 0023/0024.
- 0003_session_security: публичные UUID сессий без раскрытия хеша, история входов и завершений, 10 активных сессий, отзыв одной/остальных, rate limit, очистка. Старые SQLite-сессии получают идентификаторы без выдуманной истории входов. Выпуск сессий через HTTP login/MFA пока не переносится.
- `scripts/sqlite-backup.py` — backup SQLite через online backup API (учитывает WAL), приватный новый файл, проверка целостности, FK, проводок и остатков, отказ от перезаписи. Только для экспериментальной схемы; backup содержит приватные данные.
- Основной backend, API, UI, Compose и PostgreSQL-миграции сохранены. Нет SQLite HTTP-сервера; чтение счетов пока без ещё не перенесённых резервов, история пока без фильтров/пагинации, watchlist и запросы денег ждут переноса FX и денежных запросов. Это реальные функции отдельной Rust-библиотеки, не полная замена продукта.

## Проверки

```sh
python3 tests/sqlite_core_test.py
python3 tests/sqlite_personal_test.py
python3 tests/sqlite_sessions_test.py
python3 tests/sqlite_backup_test.py
cargo test --manifest-path experiments/sqlite-core/Cargo.toml
```

21 тест Python прошел на SQLite 3.46.1: чистая схема, баланс genesis, грант, откат регистрации, повтор переводов и конфликт payload, неверные суммы, недостаток средств, чужие/неизвестные/другие валюты, отмена лицензии, истекшая/отозванная сессия, неизменяемость, FK, журнал, concurrent double spend, concurrent replay, повторное открытие и outbox. Это реальные SQL-тесты, но не Rust/API-тесты. Rust-тесты написаны, Cargo недоступен. Существующий PostgreSQL backend не проверялся заново живым запуском.

Дополнительно 27 тестов личных данных, 9 тестов сессий и 4 теста backup прошли на SQLite. Полный Python suite — 121 тест. Rust остаётся NOT RUN; SQLite запросы и триггеры проверены, Rust-обёртки и HTTP-интеграция нет.

## Обязательные этапы до переключения Compose

1. Перенести auth, MFA, access, user-scoped reads, HTTP routes, rate limits и account lifecycle в Rust поверх SQLite. Не допустить обхода MFA через экспериментальный register.
2. Перенести все остальные доменные процедуры PostgreSQL в транзакционный Rust, сохраняя инварианты (RTGS/FX, карты и POS, кредиты/вклады, компании, инвестирование, страхование, банкоматы, планирование, поддержка, Telegram, outbox и jobs). В новых схемах учесть многовалютные, многобанковые и многоногие операции; текущий two-leg VLR core покрывает только первый инкремент.
3. Реализовать export/import существующих данных с сохранением всех идентификаторов, audit, исторических timestamps и reconciliation. Не повторять genesis при переносе. Проверить копии данных и восстановление backup; SQLite backup API вместо копирования только основного файла при активном WAL.
4. Реальная Rust-сборка, clean/upgrade/restart, concurrency, crash recovery, security и все HTTP smoke tests с SQLite. После полного паритета обновить Docker/Compose на единственный app + постоянный volume SQLite, убрать POSTGRES_*/RUNTIME_DB_PASSWORD, настроить backup и permissions; исключить SQLite-файлы из ZIP/репозитория.

В этой итерации активная схема PostgreSQL и Compose не меняются. Переключение до прохождения всех этапов запрещено.

## Третий инкремент: security, support, Telegram, RTGS

Миграции 0004–0006 сохраняют первые три SQLite migrations. Подключены библиотеки Rust `auth`, `support`, `inbox`, `telegram`, `settlement`.

- Auth: Argon2id, ограничение параллельных хеширований, random tokens, пароль перепроверяется внутри writer transaction; AES-GCM с AAD user/factor, TOTP replay counter, hashed recovery codes, recovery consumption and session issuance atomic. Смена пароля/фактора отзывает сессии, ключи и Mini consent. Pending state session-bound. Developer keys с ограниченными scopes, expiry/cap, revocation; чтение не раскрывает token hash.
- Support: закрытые тикеты, права агента и владельца, private queue, append-only messages, idempotency, лимиты 10 тикетов и 200 сообщений. Inbox вычисляется из проводок и ответов агента, read markers приватны.
- Telegram: двухсторонняя привязка, 5-minute challenge, HMAC initData verification (исходный алгоритм), отдельные Mini tokens, consent with password + TOTP, replay/cap/expiry/revocation. Home/history/notifications доступны на экспериментальном API библиотеки; cards отсутствуют. Реальный бот и HTTP остаются в старом backend.
- Settlement: один неизменяемый batch с pair journals, каждая пара относится к одной книге и валюте; целочисленные суммы, gross bounds, spendable balances, cross-store journal uniqueness, reserve reconciliation after full insert. RTGS воспроизводит исходные VLR 1/3 пары и работает с данными лицензий/резервов; bank activation и FX не перенесены. Общие views поддерживают историю, inbox и заметки, включая миграцию старых notes. Это не готовый универсальный multi-currency matching engine. JSON views нуждаются в оптимизации/нагрузочных тестах. БД доступна только доверенному коду: generic batch insertion is not a public API, raw file/SQL access can bypass application authorization.
- Backup: дополнительные проверки согласованности резервов, journal uniqueness, notes ownership and orphan RTGS batch.

45 новых SQL-тестов PASS (106 SQLite / 166 Python total); Rust тесты и компиляция NOT RUN. `scripts/sqlite-check.py` — изолированный SQLite QA, `--sql-only` не проверяет Rust. `scripts/sqlite-cutover-check.py` — инвентаризация реальных PostgreSQL-зависимостей (выход 1 до cutover); отсутствие совпадений не доказывает функциональный паритет.

**Не завершено:** активный HTTP backend/Compose/env всё ещё PostgreSQL. Не выдавать этот архив за полностью SQLite-версию. Не удалять старые данные/функции. Следующий этап требует остальных доменных процедур, интеграции HTTP, импорта и полной проверки.


## Четвёртый инкремент: компании, карты, запросы денег

- 0007: учреждение компании по существующим versioned settings, капитал и невозвратный сбор в одной settlement batch, два отдельных journal event types с общей корреляцией. Имена нормализуются Unicode lowercase в Rust; исходная PostgreSQL collation может отличаться, это требуется проверить при импорте. Founder-only вклад/выплата, idempotency, история и проверка получателя. No new issuance. Company guards require the funded pair shape. Raw SQL is trusted internal access; backup additionally detects missing settlements.
- 0007: бесплатный выпуск карты в Velora/VLR, три дизайна, лицензия, лимит пять незакрытых, срок три года, optimistic version, freeze/unfreeze/close, replay issuance and immutable events. Read model uses real stored cards. Mini App gets only design/status/timestamps (no card or account IDs). Payments/holds/POS/refunds are not yet ported.
- 0008: адресные VLR money requests (requester and payer, no balance change on create), 7-day expiration, 20 active requests and 5/day per recipient, immutable terminal states, explicit amount confirmation, payer-only pay/decline and requester-only cancel; payment is exactly one validated settlement, request state and idempotency are in the same writer transaction. Scoped reads and notification events. Request action idempotency is local to this port, not yet unified with unported insurance/distribution operations. Private detail matches the original linked-request projection.
- Backup verification rejects orphan company movement, unfunded company, missing card audit, missing or orphan money request settlement. SQLite 0001–0006 preserved. Three Rust integration test sources added, NOT RUN.
- 38 new Python SQLite tests PASS, including upgrade from preview 3, backup corruption detection, concurrent request payment, privacy and balances. SQL test fixtures execute real migrations/queries but do not execute Rust business wrappers. Full suite and static checks recorded in VALIDATION.md.

**Remaining before switching runtime:** full bank application/review/activation, bank management, regulator and monetary policy, daily grants, FX, all payment holds/capture/refund/merchant/device/ATM, economy/loans/savings/jobs, investments/insurance/loyalty, report filters and API parity, full HTTP integration and migration/import/reconciliation. PostgreSQL runtime and deployment are deliberately unchanged; the existing 26 migrations are retained. The cutover checker still reports 14 runtime/config files with PostgreSQL indicators. This is not a deployable SQLite backend.


## Пятый инкремент: Velora Pay, POS и ATM

- 0009: тарифы acquiring из `settings`, оплата учреждения торговой точки и терминала со счёта компании, действующая лицензия, лимит терминалов, уникальные idempotency keys. После регистрации SQL-триггер создаёт атомарную проводку и outbox; старый сбор не повторяется в Rust при replay.
- 0009: платежи VLR, неизменяемые сумма/описание/terminal, 15-minute TTL, приватная история, checkout по ID для авторизованных пользователей, card ownership/expiry/status/license and explicit amount. `payment_actions` — append-only; вставка события создаёт резервный счёт при авторизации, проводку и outbox и меняет состояние в той же SQLite statement. Capture/refund/cancel/expiry reproduce the existing state restrictions. Неполученный ответ обрабатывается в Rust повтором по прежнему ключу или состоянию действия. Expiry — вызываемая функция, не запущенный worker. Hold is included in `accounts_network.sql`, FX reservations not yet ported. Journal correlation remains payment ID; expiry has no user actor in the journal view (internal batch uses buyer to satisfy non-null actor constraint). No partial refund/capture added beyond original model.
- 0010: POS credentials separate from bank/developer/Mini sessions, CSPRNG token, SHA-256 hash, 30 days, compare-and-swap revoke/rotate, terminal scope, private device info/list/detail/create/capture/cancel, no refund from device. Credential and financial command run in the same writer transaction; network/ATM rate limits from HTTP still need to be wired during integration. Device audit is written by Rust in the same transaction, not automatically for arbitrary direct SQL credential writes.
- 0010: virtual ATM cash vouchers, original capacity and per-user UTC day limits, withdrawal/deposit and zero-issuance ledger pairs, private history/snapshot, no actual cash, no real ATM devices. Database-backed settings, machine stock and balances, not fake UI. Full private file access remains a trusted boundary.
- Backup now checks network fee linkage, payment events/state, holds, ATM settlement/stock/wallet balances. Tested actual migration upgrade from 0008 and SQLite online backup. SQL triggers and query fixtures verified; Rust wrappers, device command replay and actual HTTP integration remain NOT RUN. New `experiments/sqlite-core/tests/network.rs` exercises the intended combined Rust lifecycle when toolchain is available.
- 43 new tests PASS, 187 SQLite / 247 Python total. Original PostgreSQL migrations and first eight SQLite migrations unchanged. No new UI or HTTP routes; existing PostgreSQL backend still serves all functions.

**Remaining before switching runtime:** establishment/licensing and regulatory/bank management, central-bank monetary operations, daily grants, FX, savings/loans/jobs/shop, investment/shares and protection/insurance/loyalty/distribution; durable worker integration, history/report filters and full API parity; verified data import/reconciliation, Rust compilation, full HTTP/Telegram integration, tests and Compose/env replacement. The 14 active PostgreSQL indicator files are still present. No full removal has been accomplished.


## Шестой инкремент: восемь финансовых направлений

- 0011: finite progression/interest/insurance allocations are immutable two-leg system transfers from the existing starter fund, not issuance. All account role IDs are mapped in `economy_funds`. The seed allocation sequence is a preview-specific sequence (FX/monetary funds not yet ported); a future PostgreSQL import must restore historical allocations and not re-run genesis.
- Daily grant: one UTC day per user, current amount from settings, finite fund. Savings: versioned quote, integer interest, reserved principal/interest, early close releases interest, maturity pays funded interest. Loans: loan asset (stored using the existing immutable equity storage kind, explicitly classified as `loan_asset` in `account_balances`), licensing, credit cap, reserve ratio, partial/full interest-first repayment and overdue projection. Historical contract terms are immutable. No floating-point money.
- Shop: real stock, versioned price, purchase receipts, paid from user to Luma fund. Jobs: company-funded holds, independent worker, accept/submit/approve/cancel/withdraw/expiry and automatic payment after review deadline. Cashback: purchase-time policy, UTC cap, expiry, finite shop revenue. Recall: two distinct regulator members, reject/approve, conflict of interest; blocks sale of recalled versions. Protection: purchase eligibility, versioned premiums/coverage, finite reserve, eligible recall claim, expiry and release. Same extension idempotency journal as money requests in Rust.
- `economy_expected` and immutable `economy_legs` verify each business event's corresponding ledger pair; triggers reject orphan pairs, and multiple legs commit within one statement/transaction. `sqlite-backup.py` verifies expected legs, retail positions, job and protection holds. Worker functions are callable internal routines only; the actual background scheduler has not been wired. Original API error-code mapping, unified extension snapshot including shareholder distributions, regulator administration, FX/central bank/bank management and HTTP routing still remain open.
- SQLite migration 0011 is additive. Loan role is a compatibility representation within this isolated crate; import and production account type mapping are unverified. Privileged file/SQL access remains a trusted boundary. No new UI, no SQLite HTTP runtime, no PostgreSQL removal. Python SQL tests exercise actual triggers and read queries; Rust integration test is NOT RUN.

40 new SQLite tests PASS; 227 SQLite / 287 Python total. Original SQLite migrations 0001–0010 unchanged. See VALIDATION.md for the tested groups and limitations.


## Седьмой инкремент: учреждения, рынки и акционеры

- 0012: original three-part bank tariff (fee, capital, collateral) and version from settings, private escrow accounts, immutable bank-journal links, funded applications, cancellation/rejection with fee retained, regulator approval with self-review denial, activation with an atomic three-book settlement and deposit license. Bank staff invitations, acceptance/decline/revocation, versioned products and archival, owner/analyst/product-manager access, audit and idempotent management requests in Rust. SQL tests exercise bank transactions and read projections, not Rust management authorization.
- 0012 + 0014: all existing central banks have versioned rates, scoped proposer/reviewer decisions, immutable policy history, segregated facility, actual multi-book issuance/withdrawal, dynamic per-proposal and daily caps, public monetary base/indicators and suppressed small-population deposit aggregates. Historical policy changes, not fake market data. Existing loan-policy reserve floor is still separate from CB policy, as in the older product; no claim of a fully integrated prudential engine.
- 0013: paid share issue, conserved holdings, reserved fixed-price offers, primary/secondary DvP, exact price confirmation, partial fills, immutable trade history, no self-trading. Founder distributions snapshot holdings, preserve initial capital and create individually balanced ledger legs in the same statement. Distribution amount is not audited net profit. The original product was not a full stock order-book exchange; that remains backlog.
- 0014: two original FX markets, foreign genesis, finite VLR allocations from starter fund and funded NPC bid/ask orders, zero trades at startup. Rust matcher uses a single writer transaction, price-time priority and self-trade cancellation, SQL triggers verify fills and atomic PvP/price improvement. GTC/IOC, private order history, cancellation/release, real candles, reserves in account summary, watchlist. Current lot units are immutable once orders exist; zero fee matches original product. A PostgreSQL importer must restore historical FX allocations and avoid reissuing genesis. The preview-specific initialization sequence is not identical to historical PostgreSQL genesis. New account IDs for internal reserve roles are SQLite text identifiers; public customer/command IDs are UUIDs. Full historical identifier mapping remains required.
- Backup checks bank escrow/link state, CB decisions/history, share supply/offer fill/distribution, foreign reserves and FX hold/fill/settlement. Privileged file/SQL access remains a trusted boundary. No new UI or HTTP routes; the old backend still serves all traffic. Error mapping, exact wire projections (e.g. joined workspace/extension snapshot, governance and report endpoints), owner diagnostics and workers must be integrated; no production readiness claimed.
- Rust source tests added; toolchain unavailable. Actual SQLite test results in VALIDATION.md. No GitHub update attempted in this iteration. SQLite 0001–0011 and PostgreSQL 0001–0026 unchanged.
