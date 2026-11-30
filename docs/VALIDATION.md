# SQLite candidate 9 — текущий отчёт

- PASS: 374 Python tests in five disjoint groups (131 + 81 + 56 + 46 + 60), including 25 new tests (16 disposable fixtures, 3 SQL contract checks, 6 audit/order checks). The larger combined group timed out; individual groups were rerun successfully. This includes SQL/fixture and static checks, not Rust or live HTTP.
- PASS: SQLite migration 0016 clean install and upgrade from 0015 with prior session events intact; atomic password audit and rollback, stable same-second support messages, Mini session cap order and cascading deletion. All 15 previous SQLite migrations unchanged (archive comparison). SQL prepare checks cover inline SQLx queries and SQL files against actual schema; the SQLx bookkeeping table is represented for EXPLAIN only. No claims about Rust parameter types or dynamic API behavior.
- PASS: 22 smoke files exist, no previous `PG_FIXTURES` skip mechanism; all 12 formerly blocked scripts adapted. Their actual HTTP execution is NOT RUN. The ordinary engagement/mini smoke checks disabled bot endpoints and local revocation; signed Telegram protocol test is Rust source only.
- NOT RUN: `python3 scripts/live-check.py --confirm-disposable --require-all` exited 2 before testing because server binary is missing. Cargo/rustc/Docker unavailable. Rust signed protocol / scheduler retries tests, real API comparison, Telegram, mobile, Docker and full data import not verified. No GitHub push or deployment.

# SQLite candidate 8 — текущий отчёт

- PASS: полный Python regression run, 344/344, 73.044 s (273 прежних SQLite-теста, 11 новых adapter/config checks и 60 прежних QA tool tests); отдельно 5/5 reconciliation tests. Итого 349 Python checks (две группы), из них 289 SQLite/adapter/reconciliation checks, включая статические проверки. Это не Rust/HTTP execution.
- PASS: 137 HTTP route declarations copied exactly (107 API paths), new report SQL filters/cursor/privacy, governance role SQL, scheduler schema/savepoint/upgrade, env generator and rejection of legacy variables, reconciliation exact/missing/changed/duplicate/no-float.
- PASS: `scripts/static-check.py`, `scripts/sqlite-cutover-check.py` (zero matching indicators in default runtime source/config; not a Cargo dependency resolution or parity proof). Historical SQL preserved. Rust compiler unavailable.
- NOT RUN: cargo generate-lockfile, compile, Rust unit/integration, all live HTTP, Docker build, real Telegram, native builds, full import. Attempt to run `scripts/live-check.py --confirm-disposable` returned nonzero: no binary. 12 legacy fixtures need conversion; all current HTTP smoke are unexecuted. No GitHub push or deployment.

---

# SQLite preview 7 — исторические результаты

- PASS: `PYTHONDONTWRITEBYTECODE=1 python -m unittest discover -s tests -p '*_test.py'` — 333/333 tests, including 273 SQLite tests (46 new in `tests/sqlite_institutions_test.py`), SQLite 3.46.1. Actual final full run: 69.429 seconds. Initial regression detected the additional FX finite allocations; the conservation assertion now includes the FX funding amount. Initial new FX tests exposed an unsupported correlated ORDER BY reference; corrected to reference the taker via its immutable ID. Final suite passes.
- PASS: bank tariff version and dynamic fee/capital/collateral, escrow, ownership, self-review denial, approval/3-book reserve, rejected/cancelled release, private role projections, draft bounds, CB policy/version/privacy and emission/withdrawal in VLR/NVA/ELN, dynamic caps, share supply/reservations, primary and secondary DvP, competing purchase, capital-preserving distributions, FX funded initial liquidity with no artificial trade volume, price-time, partial fill, price improvement, cancellation, private orders and watchlist cap, upgrade/backup and corruption detection.
- PASS: `python scripts/static-check.py`, original 26 PostgreSQL migrations, original specification, Python/JS/JSON/TOML/YAML. SQLite 0001–0011 unchanged. New 0012–0014 clean and upgrade from preview 6 exercised. Read-only smoke for cb_public, cb_detail, regulator_queue executed.
- FAIL (expected, still open): `python scripts/sqlite-cutover-check.py` returns 1 (14 active PostgreSQL runtime/config files; 122 historical function declarations). The SQLite code is not yet attached to the original HTTP routes.
- NOT RUN: Rust compile/test (cargo and rustc unavailable); Rust integration scenario `experiments/sqlite-core/tests/institutions.rs` source only. SQL tests validate database transactions/queries; role management Rust wrapper and match loop/IOC behavior require Rust execution. No Docker, real Telegram, native builds, data import or HTTP end-to-end verification. No GitHub push or production deployment.

---

# SQLite preview 6 — текущие результаты

- PASS: 287 Python tests in three sequential groups (121 + 83 + 83); 227 SQLite tests including 40 new in `tests/sqlite_economy_test.py`; SQLite 3.46.1. A single full-suite invocation timed out; groups independently passed, with no omitted `_test.py` modules.
- PASS: migrations 0011 from a clean database and preview 5, old journal rows intact, three finite fund allocations, grants, savings/loans, shop/stock, jobs, cashback, recalls and protection. Dynamic terms/limits, idempotency constraints, ownership, expiry/maturity with controlled fixture clock, competing purchases/grants, backup verification and tampered leg rejection.
- PASS: `python3 scripts/static-check.py`, original PostgreSQL migrations 0001–0026 and original specification hashes, Python/JS/JSON/TOML/YAML syntax. Previous SQLite 0001–0010 migration hashes unchanged. Two historical upgrade test loops explicitly pinned to their named preview endpoints; new test checks preview 5 to 6 preserving old journal and validating the new allocations.
- FAIL (expected): `python3 scripts/sqlite-cutover-check.py`, 14 active PostgreSQL runtime/config files. No SQLite HTTP cutover.
- NOT RUN: Rust compile/test (cargo and rustc unavailable), real HTTP integration, Docker, Telegram and mobile. The Rust economy integration test is source only. No user DB imported. No production deployment. GitHub not updated by this release.

Reproduce the complete Python regression (or run the following three groups separately if execution time is limited):

```sh
python3 -m unittest discover -s tests -p '*_test.py'
PYTHONPATH=tests python3 -m unittest deploy_preflight_test init_env_test panel_tools_test source_guard_test sqlite_core_test sqlite_personal_test sqlite_sessions_test sqlite_backup_test
PYTHONPATH=tests python3 -m unittest sqlite_auth_support_test sqlite_settlement_test sqlite_business_test
PYTHONPATH=tests python3 -m unittest sqlite_network_test sqlite_economy_test
python3 scripts/static-check.py
python3 scripts/sqlite-check.py  # requires a real Rust toolchain, includes Rust tests
```

---

# SQLite preview 5 — текущие результаты

- PASS: `python3 -m unittest discover -s tests -p '*_test.py'` — 247 tests, including 43 new SQLite tests (187 SQLite total); 33 seconds in the development container. Actual SQLite triggers and read SQL, not Rust or HTTP execution.
- PASS: payment hold/capture/refund, cancel and expiry, concurrency and insufficient funds rollback, ownership/card/license/amount checks, POS scope and immutable revocation, ATM stock/limit/cash checks, schema upgrade and backup reconciliation.
- PASS: static syntax and previous migration/specification integrity checks. Existing 26 PostgreSQL migrations and first 8 SQLite migrations unchanged.
- FAIL (expected): cutover checker, 14 active runtime/config files with PostgreSQL indicators. PostgreSQL still required by main backend.
- NOT RUN: cargo/rustc unavailable; added Rust test source only. Docker, live HTTP, Telegram and Android not run. No production data imported, no full SQLite cutover, no public deployment. Existing UI unchanged.

---

# SQLite preview 4 — текущие результаты

- PASS: full Python suite, 204 tests (144 SQLite); 38 new SQLite tests in `tests/sqlite_business_test.py`; actual SQLite 3.46.1.
- PASS: `python3 scripts/static-check.py` (26 previous migrations and original specification preserved).
- FAIL (expected): `python3 scripts/sqlite-cutover-check.py` — 14 runtime/config files have PostgreSQL indicators; 122 historical SQL function declarations. Not a complete cutover.
- NOT RUN: Rust compile/test, HTTP SQLite end-to-end, Docker, Telegram, mobile; cargo/rustc unavailable. No public deployment, no existing data imported. No fake product fallbacks.

---

# SQLite preview 3 — текущие результаты

- PASS: `python3 -m unittest discover -s tests -p '*_test.py'` — 166 tests, включая 45 новых живых SQLite тестов.
- PASS: `python3 scripts/sqlite-check.py --sql-only` — 106 SQLite tests. Это тесты SQL/ограничений/конкурентности, не Rust.
- PASS: `python3 scripts/static-check.py` — неизменность всех 26 PostgreSQL migrations и original SPECIFICATION; Python/JSON/TOML/JS/YAML и static Compose/API.
- FAIL (ожидаемо): `python3 scripts/sqlite-cutover-check.py` — PostgreSQL остаётся в runtime. Не считать переход завершённым.
- NOT RUN: SQLite Rust crate compile/tests, HTTP API with SQLite, real Telegram, Docker, full data import/reconciliation. No toolchain or runnable SQLite HTTP backend. Browser code unchanged; browser tests NOT RUN.

---

# SQLite preview 2 — текущая проверка

- Python `python3 -m unittest discover -s tests -p '*_test.py'`: 121 tests PASS; SQLite SQL tests execute actual migrations and read queries, not Rust wrappers.
- SQLite migration 0001 is unchanged; 0002/0003 are additive. Existing 26 PostgreSQL migrations and SPECIFICATION unchanged.
- Rust compilation, end-to-end HTTP with SQLite, data import from PostgreSQL, Docker, Telegram and production parity: NOT RUN / NOT COMPLETE. Existing server still uses PostgreSQL. No ready-to-run SQLite server delivered.

---

# SQLite groundwork (post-v0.22.0)

- `python3 tests/sqlite_core_test.py`: 21 PASS, actual SQLite 3.46.1; no Rust HTTP integration.
- `python3 -m unittest discover -s tests -p '*_test.py'`: 79 PASS including existing tooling and new domain env generator.
- `python3 scripts/deploy-preflight.py --env <private env>`: PASS for arnos.dev without bot; production readiness warning.
- Rust compilation and SQLite crate Rust tests: NOT RUN (Cargo missing). PostgreSQL server, Docker, Telegram, mobile: NOT RUN. Existing PostgreSQL migrations unchanged.

# Проверки v0.22.0

| Проверка | Статус | Команда / окружение |
|---|---|---|
| Python QA + source/artifact + deploy preflight (54 tests) | PASS | `python3 -m unittest discover -s tests -p '*_test.py'` |
| Все 26 миграций, ТЗ, Python/JS/JSON/TOML/YAML и static API/Compose | PASS | `python3 scripts/static-check.py` |
| Проверка шаблонов секретов в исходниках | PASS | `python3 scripts/source-guard.py scan` (не полный security audit) |
| CI runner без toolchain | PASS negative / Rust NOT RUN | `python3 scripts/ci-check.py` → exit 1; report.json: static/tools PASS, Cargo/Rust missing |
| Panel build без toolchain | PASS negative / Rust NOT RUN | `python3 scripts/panel-check.py build` → exit 1, cargo missing |
| GitHub connector metadata | PASS | repo size 0, branches [], push permission true |
| Direct Git | NOT RUN | git ls-remote → DNS github.com unavailable |
| Git bundle / ZIP | PASS | local clone, manifest, branch comparison, push to isolated local bare repo |
| Live Rust/PostgreSQL/Docker/Telegram/Actions, native APK/IPA | NOT RUN | no toolchain / DNS; no binaries generated |
| Browser regressions | NOT RUN in this iteration | no changes to banking JS; landing text/version only |

---

# Проверки v0.21.0

| Проверка | Статус | Команда / окружение |
|---|---|---|
| Python QA tooling (22 tests: mock Bot API, disk guard, isolated env, manifest, timeout/exit) | PASS | `python3 tests/panel_tools_test.py` |
| SHA-256 всех 26 миграций и исходного ТЗ, Python/JS/JSON/TOML/YAML и static API/Compose | PASS | `python3 scripts/static-check.py` |
| MFA web/mobile regression, обе темы и пять ширин | PASS / fixture only | `python3 tests/mfa_ui.py` |
| Panel build entrypoint | NOT RUN (exit 1) | `python3 scripts/panel-check.py build` — cargo missing |
| Native PostgreSQL entrypoint | NOT RUN (exit 1) | `python3 scripts/panel-check.py live --confirm-disposable` — initdb missing |
| Telegram preflight without credential | PASS negative case (exit 1) | `python3 scripts/telegram-check.py` — invalid token format |
| Hydrodactyl access | NOT RUN | `curl -I --connect-timeout 5 --max-time 10 https://panel.arnos.dev` — Could not resolve host (exit 6) |
| Telegram actual API access | NOT RUN | `curl -I https://api.telegram.org` — Could not resolve host (exit 6); no real token transmitted |
| Rust/SQL/Docker/upgrade/Telegram live/Android/iOS | NOT RUN | No environment, no binaries/lockfiles generated |
| Other browser suites | NOT RUN this iteration | UI unchanged except version; older reports below |

Neither external credentials nor production resources were used. No financial/schema changes. Native runner itself is not proof of working PostgreSQL or Rust. Previous reports retained.

---

# Проверки v0.20.0

| Проверка | Статус | Команда / окружение |
|---|---|---|
| SHA-256 предыдущих 25 миграций + оригинального ТЗ | PASS | `sha256sum -c tests/baseline_019.sha256` и сравнение с v0.19 ZIP |
| Python AST, JS, JSON/TOML/YAML, static API/Compose/key scope | PASS | `python3 scripts/static-check.py` |
| Web MFA enrollment/cancel/errors/recovery/step-up/rotate/disable, mobile login, 5 ширин и две темы | PASS / fixture only | `python3 tests/mfa_ui.py` |
| Регрессия предыдущих шести browser suites | PASS / fixture only | `ui_static.py`, `devices_ui.py`, `planning_ui.py`, `workspace_ui.py`, `mobile_metadata_ui.py`, `mini_ui.py` |
| Генерация независимых секретов init-env, mode 0600 | PASS | Тест во временной директории, без сохранения секретов в архиве |
| Build gates | NOT RUN (exit 1; static stage PASS) | `python3 scripts/build-check.py --mobile` — cargo/rustc/docker отсутствуют |
| Live MFA HTTP + SQL ACL + Ledger | NOT RUN (exit 2) | `python3 scripts/live-check.py --confirm-disposable --test mfa_smoke.py` — Docker Engine + Compose v2 required |
| RFC 6238 Rust unit vectors, AES-GCM context/tamper, native Tauri | NOT RUN | Rust/Cargo отсутствуют |
| Clean/upgrade SQL, Docker/Coolify, actual Telegram, APK/IPA | NOT RUN | Среда отсутствует |

Никакой live server success не заявляется. Предыдущие отчёты сохранены ниже.

---

# Проверки v0.19.0

| Проверка | Статус | Команда / окружение |
|---|---|---|
| SHA-256 всех 24 прежних миграций и оригинального ТЗ | PASS | `sha256sum -c tests/baseline_018.sha256`, сравнение с v0.18 ZIP |
| Python AST, JS syntax, JSON/TOML/YAML, static Compose separation, mini scope/route/version | PASS | `python3 scripts/static-check.py` |
| Mini App 4 views, no Telegram mode, explicit login, replay/expiry/logout failure, 5 ширин и две темы | PASS / fixture only | `python3 tests/mini_ui.py` |
| Mobile contacts/templates/budgets CRUD, pagination, uncertain retry guard, 5 ширин | PASS / fixture only | `python3 tests/mobile_metadata_ui.py` |
| Web Mini consent wrong password/enable/revoke/disable, предшествующие workspace/mobile flows | PASS / fixture only | `python3 tests/workspace_ui.py` |
| Регрессия предыдущих web / POS / mobile / planning экранов | PASS / fixture only | `python3 tests/ui_static.py`; `python3 tests/devices_ui.py`; `python3 tests/planning_ui.py` |
| Rust HMAC unit tests, compile/clippy/lockfiles и Tauri native | NOT RUN | cargo/rustc отсутствуют, DNS загрузки недоступен |
| SQL 0025, clean/upgrade/grants/consent/replay, Ledger, Docker | NOT RUN | `python3 scripts/live-check.py --confirm-disposable --test mini_smoke.py`: Docker Engine + Compose v2 required |
| Telegram actual Bot API, embedded Web SDK, Android/iOS, APK/IPA | NOT RUN | нет тестовой среды, bot/SDK/toolchain отсутствуют |

Не выдавать fixture за живой Telegram/SQL/Tauri. См. [RELEASE_V019.md](RELEASE_V019.md), [PROJECT_STATUS_RU.md](PROJECT_STATUS_RU.md). Исторические результаты ниже сохранены.

# Проверки v0.18.0

| Проверка | Статус | Команда / окружение |
|---|---|---|
| SHA-256 всех 23 прежних миграций и оригинального ТЗ | PASS | `sha256sum -c tests/baseline_017.sha256` / `python3 scripts/static-check.py` |
| Python AST, JS syntax, JSON/TOML/YAML, static Compose separation, новые API routes | PASS | `python3 scripts/static-check.py` |
| Регрессия прежних веб-сценариев | PASS / fixture only | `python3 tests/ui_static.py` |
| Регрессия POS и локального клиента | PASS / fixture only | `python3 tests/devices_ui.py` |
| Регрессия личных финансов и прежних mobile views | PASS / fixture only | `python3 tests/planning_ui.py` |
| Шаблоны CRUD, prefill без списания, watchlist, receipt download, fragment request, отказ/чужой запрос, mobile draft/cancel/retry, cards/sessions/notifications/FX/history, 5 ширин и обе темы | PASS / fixture only | `python3 tests/workspace_ui.py` (Chromium, фактические JS/HTML/CSS, подставные API/Tauri ответы) |
| Настоящая HTTPS-навигация и clipboard | NOT RUN | Chromium запрещает внешнюю/loopback origin navigation: ERR_BLOCKED_BY_ADMINISTRATOR; fixture использует about:blank |
| Cargo.lock, Rust build/test/clippy, Tauri compile, APK/IPA | NOT RUN | cargo/rustc отсутствуют; DNS static.rust-lang.org недоступен |
| PostgreSQL migration 0024/upgrade, SQL grants, concurrency, live Ledger, Docker/Coolify | NOT RUN | `python3 scripts/live-check.py --confirm-disposable --test workspace_smoke.py` отказался до запуска: Docker Engine + Compose v2 required |
| Telegram live | NOT RUN | нет тестовой среды/бота |

Все новые скриншоты — результат браузерного рендера UI с fixtures, не native APK и не живой сервер. Результаты не доказывают работу Rust/SQL/Tauri. См. [RELEASE_V018.md](RELEASE_V018.md). Устаревшие отчёты ниже сохранены как история.

# Проверки v0.17.0

| Проверка | Статус | Команда |
|---|---|---|
| SHA-256 22 прежних миграций и ТЗ | PASS | `sha256sum -c tests/baseline_016.sha256` |
| Статический синтаксис Python/JS/JSON/TOML/YAML, Compose separation, API routes | PASS | `python3 scripts/static-check.py` |
| Старые веб-сценарии | PASS / fixture only | `python3 tests/ui_static.py` |
| Старый POS и mobile | PASS / fixture only | `python3 tests/devices_ui.py` |
| Новые бюджеты/категории/заметки/контакты/preview/JSON, 5 ширин, 2 темы, мобильные read-only разделы и ошибки | PASS / fixture only | `python3 tests/planning_ui.py` |
| Rust, lockfiles, native APK/IPA | NOT RUN | cargo/rustc/SDK отсутствуют |
| PostgreSQL 17, migration 0023/upgrade, SQL grants, concurrency, ledger | NOT RUN | psql/postgres/Docker отсутствуют |
| Docker/Coolify и live smoke | NOT RUN | `python3 scripts/live-check.py --confirm-disposable --test planning_smoke.py` отказался до запуска из-за отсутствия Docker |
| Telegram live | NOT RUN | нет тестовой среды/бота |

Результаты не доказывают работоспособность Rust/SQL/Tauri. Скриншоты являются рендером фактического UI с fixtures. См. [RELEASE_V017.md](RELEASE_V017.md).

# Проверки v0.16.0

| Проверка | Статус | Команда / окружение |
|---|---|---|
| Исходный ZIP и 20 миграций + ТЗ | PASS | `unzip -t`, `sha256sum -c tests/baseline_015.sha256`; SHA входного архива совпадает с handoff |
| Python AST, JSON, TOML, Node JS, YAML, структура Compose, routes/OpenAPI | PASS | `python3 scripts/static-check.py` (Python 3, Node 22.16.0, PyYAML) |
| Старые веб-сценарии + новый экран отчётов | PASS / fixture only | `python3 tests/ui_static.py`, Chromium/Playwright; фильтры, пагинация, CSV, reset, обе темы и 320/360/390/768/1366 px |
| POS/мобильный UI | PASS / fixture only | `python3 tests/devices_ui.py`, Chromium с тестовым API/Tauri bridge |
| Реальный Rust toolchain, root/mobile Cargo.lock, fmt/clippy/test | NOT RUN | `rustc`, `cargo` отсутствуют; DNS static.rust-lang.org недоступен. Не создавали lockfile вручную |
| PostgreSQL 17, 0001–0022, upgrade, grants, SQL constraints, scheduler, ledger, concurrency | NOT RUN | `psql`, `postgres`, Docker отсутствуют. Исходники и тесты не являются подтверждением выполнения |
| Docker build/compose config/Coolify | NOT RUN | Docker отсутствует; `python3 scripts/live-check.py --confirm-disposable --test reports_smoke.py` корректно отказался запускаться до любых операций. Rust base image 1.98 оставлен без утверждения доступности |
| Реальный Telegram API, Tauri runtime, APK/IPA | NOT RUN | нет тестового bot token и native toolchain/SDK |

Новые тесты: `tests/reports_smoke.py`, `tests/maintenance_smoke.py`, расширенные `tests/ledger_checks.sql`. `scripts/live-check.py` организует отдельную disposable БД на каждый сценарий, включая старые, но сам запуск не подтверждён. P0 остаётся открытым. Не развёртывать публично. Скриншоты `reports-mobile-light.png`, `reports-mobile-dark.png`, `reports-desktop.png` — действительный браузерный рендер с явно подставленным API, не живой аккаунт. Все 25 изменений и ограничения: [RELEASE_V016.md](RELEASE_V016.md).

# Проверки v0.15.0

- PASS: Chromium `tests/ui_static.py`: прежние сценарии, оформление полиса, получение выплаты, создание и подтверждение отзыва, калькулятор и распределение по долям, запрос денег с имитацией потери ответа и повтором исходного UUID, оплата и отмена. Проверка новых экранов на ширинах 320, 360, 390, 768, 1366 px. Ответы API — fixtures; не живые расчёты. Скриншоты — фактический рендер веб-кода.
- PASS: Chromium `tests/devices_ui.py`: регрессия терминала и мобильного клиента с fixtures.
- PASS: Node `--check`, Python AST, TOML, JSON, YAML; неизменность предыдущих 19 миграций и оригинального ТЗ, целостность архива.
- НЕ ЗАПУСКАЛИСЬ: Rust/Cargo (компиляция, тесты, Cargo.lock), PostgreSQL (миграция 0020, проверки старых миграций, live smoke и сверка), Docker, реальный Telegram, сборка APK/IPA. Инструменты отсутствуют. Не развёртывать публично.
- Ограничения: страхование только сценарий отзыва виртуальной покупки и внутренний фонд; не лицензированный независимый страховщик. Выплаты по долям из доступного остатка сверх первоначального капитала, без проверки бухгалтерской прибыли. Запросы денег только Velora VLR, без QR/ссылок и межбанка. Telegram Mini App, новые валютные зоны и TOTP остаются открытыми.

# Проверки v0.14.0

- PASS: Chromium `tests/ui_static.py`: предыдущие функции, снятие 100 VLR, возврат 40 VLR, TXT-чек с маркировкой, CSV-загрузка, неверный текущий пароль, успешная смена с локальным выходом, повторный вход, адаптивность ATM 320–1366 px. Ответы API — тестовые fixtures, не фактические финансовые операции. Скриншоты — реальный браузерный рендер.
- PASS: Chromium `tests/devices_ui.py`: существующие POS и мобильный интерфейс с fixtures.
- PASS: Node `--check` всех JS, Python AST, JSON, TOML, YAML; 18 предыдущих миграций и оригинальное ТЗ сохранены побайтно.
- НЕ ЗАПУСКАЛИСЬ: Rust/Cargo (включая компиляцию, тесты, Cargo.lock), PostgreSQL (миграция 0019, функции и инварианты), Docker, `tests/atm_security_smoke.py`, SQL-сверки, реальный Telegram, сборка APK/IPA. Инструменты недоступны. Не развёртывать публично до проверок.
- Известные ограничения: ATM внутри веб-банка, только VLR, виртуальные кассовые единицы, без инкассации и физических устройств; CSV ограничен последними 1000 проводками, без PDF; нет TOTP и восстановления пароля. Страхование, Telegram Mini App, новые валютные зоны и дивиденды не добавлены. См. ATM_SECURITY_V014.md.

# Проверки v0.13.0

- PASS: Chromium `tests/ui_static.py`: прежние сценарии + список и завершение другой сессии, выпуск и отзыв ключа разработчика, отсутствие секрета после ухода со страницы, адаптивность API-ключей на 320–1366 px. API использует тестовые ответы.
- PASS: Chromium `tests/devices_ui.py`: регрессия кассы и мобильного интерфейса с тестовыми API и Tauri bridge.
- PASS: синтаксис всех JS (Node), Python AST, TOML, JSON, YAML; все 17 предыдущих миграций и оригинальное ТЗ сохранены побайтно.
- НЕ ЗАПУСКАЛИСЬ: Rust/Cargo, PostgreSQL, Docker, Cargo.lock, реальный Telegram API, Tauri runtime, APK/IPA, `tests/access_smoke.py`, миграция 0018, проверка ограничений прав в живой БД. Инструменты отсутствуют. Не развёртывать публично до проверок.
- Owner Console только для чтения; без Mini App, TOTP, полноценного аудита и step-up. Страхование, ATM, дивиденды и новые валютные зоны не реализованы в данной версии. См. ACCESS_V013.md.

# Проверки v0.12.0

- PASS: Chromium `tests/devices_ui.py`: выпуск/отзыв ключа, потерянный ответ и повтор с тем же UUID, списание, отмена, маркировка чека, мобильный интерфейс входа/выбора валюты/выхода; пять ширин 320–1366 px. API и Tauri bridge заменены тестовыми ответами; скриншоты — фактический рендер HTML/CSS/JS.
- PASS: `tests/ui_static.py`: предыдущие сценарии, включая платёжный процессинг, биржу, управление и Telegram UI.
- PASS: Node `--check`, Python AST, TOML, JSON, YAML; все 16 предыдущих миграций и оригинальное ТЗ сохранены побайтно.
- НЕ ЗАПУСКАЛИСЬ: Rust/Cargo, PostgreSQL, Docker, Cargo.lock, live smoke, SDK, реальный Telegram API, Tauri runtime, Android/iOS сборки. Инструменты отсутствуют. Не развёртывать публично до проверок. См. DEVICES_MOBILE_V012.md.

# Проверки v0.11.0

- PASS: Chromium `tests/ui_static.py` с тестовыми ответами API. Все прежние сценарии + прочтение уведомления, кешбэк, двухшаговый UI привязки/отвязки Telegram (заявка бота симулируется), портал разработчиков, адаптивность 320–1366 px. Скриншоты — фактический рендер кода; никакой генерации изображений.
- PASS: Node `--check`, Python AST, TOML, YAML, JSON; все 14 предыдущих миграций и исходное ТЗ сохранены побайтно. ZIP проверен при упаковке.
- НЕ ЗАПУСКАЛИСЬ: Cargo/Rust, PostgreSQL, Docker, Cargo.lock, миграции 0015–0016, живой smoke и сверка, реальный Telegram API. Инструменты отсутствуют, попытка загрузки Rust не удалась из-за DNS/недоступности внешней сети. Тестовые сценарии находятся в репозитории. Не развёртывать публично до проверок.
- Отложены страхование (страховые случаи/урегулирование), Mini App, Owner Console, внешняя доставка, SDK, sandbox. См. ENGAGEMENT_V011.md.

# Проверки v0.10.0

- PASS: Chromium fixture tests (`python tests/ui_static.py`), включая предыдущие сценарии, регистрацию выпуска, первичное предложение/резерв, отмену, покупку вторичного предложения, создание обращения, ответ и закрытие. Проверена адаптивность новых экранов на ширинах 320, 360, 390, 768 и 1366 px; исправлено переполнение заголовка. Скриншоты — фактический рендер веб-кода с тестовыми данными, не генерация. Браузерный тест не проверяет серверный расчёт или права SQL.
- PASS: Node `--check` для всех веб-скриптов, Python AST, TOML и YAML. Все 12 предыдущих миграций и оригинальное ТЗ побайтно совпадают с v0.9.0. Обновлены контрольные SQL-запросы для казначейства, компаний, сохранности долей, сделок и тикетов.
- НЕ ЗАПУСКАЛИСЬ: Rust/Cargo (включая компиляцию и Cargo.lock), PostgreSQL (включая миграции 0013–0014 и отложенные инварианты), Docker, живые `tests/investments_smoke.py`, `tests/support_smoke.py` и SQL-сверки; инструменты отсутствуют. Нет подтверждения реальной работоспособности сервера. Не развёртывать публично до проверок. См. INVESTMENTS_SUPPORT_V010.md и SECURITY.md.

# Проверки v0.9.0

- PASS: Chromium fixture tests (два запуска), включая все предыдущие сценарии и новый кабинет: отчёт, приглашение/отзыв, создание/изменение/архив черновика. На пяти ширинах 320, 360, 390, 768, 1366 проверено отсутствие горизонтального переполнения. Скриншот — реальный браузерный рендер с явно тестовыми ответами API.
- PASS: Node `--check` для всех веб-скриптов, Python AST для 11 файлов, TOML, YAML; побайтная неизменность миграций 0001–0011.
- `tests/management_smoke.py` добавлен: межбанковская изоляция, принятие и отказ, отзыв, права, конфликты версий, идемпотентность, отчёт, жизненный цикл черновика. Не исполнялся: нужны Rust, Docker и PostgreSQL. SQL миграция 0012, реальный HTTP, финансовые инварианты и компиляция Rust не проверены. Cargo.lock отсутствует. Не развёртывать публично до проверок.
- ZIP проверен на целостность при упаковке. Полное исходное ТЗ сохранено; биржа активов, платное учреждение новых валютных зон и публикация банковских продуктов не реализованы в данной итерации.

# Проверки v0.8.0

- PASS: Chromium fixture tests, включая новый экран ЦБ, отправку предложения, одобрение, выбор валюты и скрытие управления без роли. Адаптивность 320–1366 px, старые сценарии.
- PASS: JS, Python AST, TOML, YAML; неизменность миграций 0001–0010; ZIP.
- Не запускались: компиляция Rust, Cargo.lock, PostgreSQL, миграция 0011, живые API/финансовые операции, SQL-сверки, Docker. Эти инструменты отсутствуют. Не развёртывать публично до проверок.

# Проверки v0.7.0

- PASS: `python tests/ui_static.py`, Chromium с тестовыми ответами API. Все прежние сценарии, оформление/досрочное закрытие вклада, выдача/погашение кредита, NPC-покупка, публикация/отмена задания, проверка адаптивности и темы. Скриншоты — реальный браузерный рендер веб-кода, не генерация.
- PASS: синтаксис шести JS-файлов (`node --check`), Python AST, TOML, YAML. Миграции 0001–0009 побайтно совпадают с архивом v0.6.0.
- Добавлены непроверенные live `tests/economy_smoke.py`, Rust unit tests процентов, SQL-сверки вкладов, кредита, заданий и покупок. Не считать их пройденными.
- Rust, Cargo, PostgreSQL, Docker отсутствуют: Rust-компиляция, Cargo.lock, запуск миграций, реальные платежи, конкурентность БД, автоматическое созревание вкладов и сроки заданий не проверены. Не развёртывать публично до проверок. См. ECONOMY_V07.md.
