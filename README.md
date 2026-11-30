# Velora Finance — 0.22.0

**Симуляция. Не настоящие деньги.** Монорепозиторий финансовой игры на Rust. Инкрементальная версия разработки, не полноценный релиз и не готовый публичный сервис.

## SQLite candidate 9 (текущий)

Все 22 HTTP smoke-сценария теперь используют SQLite: 12 прежних PostgreSQL fixture-сценариев адаптированы, исходные тесты сохранены в `tests/legacy_postgres/`. Новый runner не пропускает их. `scripts/check-ledger.py` проверяет SQLite в read-only режиме. Миграция 0016 сохраняет аудит смены пароля и порядок событий поддержки/Mini App. Добавлены SQL-contract checks. **374 Python-проверки прошли; Rust, живой HTTP, Docker, Telegram и импорт старых данных остаются непроверенными или незавершёнными.** Запуск только в закрытой тестовой среде.

## SQLite candidate 8 (история)

Стандартные Cargo workspace, Dockerfile, Compose и `.env.example` переключены на SQLite. HTTP-адаптер `apps/sqlite-server` повторяет все 137 деклараций маршрутов старого сервера (107 API-путей) и связывает их с SQLite domain layer. Миграция 0015 — постоянный планировщик пяти фоновых операций. PostgreSQL-реализация и 26 исходных миграций сохранены только как отдельно запускаемый исторический/rollback контур. **Не считать это готовой production миграцией:** компиляция Rust, точный HTTP-паритет, полный импорт существующих данных и live QA не подтверждены. Запуск кандидата разрешён только с `APP_ENV=development`, база создаётся явно `--init`. Не направлять публичный домен до проверок. См. [актуальный быстрый запуск](QUICKSTART.md), [отчёт](docs/VALIDATION.md) и [остаточные блокеры](docs/SQLITE_PORT.md).

## SQLite preview 7 (история)

Добавлены SQLite 0012–0014: фондирование заявок на учреждение банка, регуляторное решение и активация/депозитная лицензия, кабинет банка (штат, роли, продуктовые черновики), ЦБ (ставки и изолированные операции выпуска/изъятия в трёх валютах), обеспеченный FX (GTC/IOC, price-time, PvP, стакан, свечи, watchlist), доли компаний (первичные/вторичные предложения, DvP) и распределение средств с сохранением капитала. Экономические параметры читаются из БД, стартовая ликвидность фондирована. Изолированная библиотека пока не является заменой HTTP backend. **Не удаляйте PostgreSQL из рабочего deployment до интеграции, импорта и успешных проверок.** [Состояние и ограничения](docs/SQLITE_PORT.md).

## SQLite preview 6 (история)

В одном инкременте перенесены восемь направлений: вклады, кредиты, ежедневные гранты, магазин, оплачиваемые задания, кешбэк, отзывы товаров и страхование покупок. Ставки, цены, лимиты и сроки хранятся в SQLite. Миграция 0011 добавляет конечные фонды, журнал ожидаемых проводок и событий, приватные read models и Rust-функции. Основной HTTP backend и Compose всё ещё используют PostgreSQL; интеграция, Rust-сборка и импорт не завершены. [Подробности](docs/SQLITE_PORT.md).

## SQLite preview 5 (история)

Перенесены исходники Velora Pay (торговые точки, терминалы, авторизация, резерв, захват, отмена, истечение, возврат), POS-ключи и виртуальная касса ATM. 10 SQLite-миграций, 187 SQLite-тестов / 247 Python-тестов всего. Рабочий HTTP backend и Compose пока используют PostgreSQL; Rust и интеграция не проверены. [Подробности и блокеры](docs/SQLITE_PORT.md).

## SQLite preview 4 (история)

Продолжен перенос компаний, виртуальных карт, адресных запросов денег и связанных уведомлений. 8 SQLite migrations, 38 новых SQL-тестов. Отдельная Rust-библиотека; основной HTTP backend и Compose по-прежнему PostgreSQL. [Подробности и блокеры](docs/SQLITE_PORT.md).

## SQLite preview 3 (история)

Новые исходники SQLite: Argon2id и MFA, смена пароля, API-ключи, поддержка, уведомления, привязка Telegram, Mini App auth, открытие регулируемых VLR-счетов и RTGS через атомарный многокнижный Ledger. 106 SQLite SQL-тестов / 166 Python-тестов всего прошли. Rust и HTTP-интеграция не проверены. **PostgreSQL пока остаётся обязательным для основного сервера; полного перехода нет.** `python3 scripts/sqlite-check.py` проверяет изолированную SQLite-библиотеку (нужен Rust); `--sql-only` проверяет только SQLite-запросы. [Статус переноса](docs/SQLITE_PORT.md).

## SQLite preview 2 (история)

Второй инкремент переноса БД: личные данные, шаблоны, собственные операции, сессии и backup. [Отчёт и ограничения SQLite](docs/SQLITE_PORT.md). Основное приложение всё ещё использует PostgreSQL; полноценный SQLite cutover не завершён.

## Быстрый старт

[Короткая инструкция: Coolify, Hydrodactyl, сборка Linux и Telegram](QUICKSTART.md).

## v0.22.0 — исторический инкремент

Инфраструктура импорта в Git и ручной CI, контроль исходников/секретов, идентичности бинарников и lockfile, preflight конфигурации, исправления panel/Docker QA. 54 Python-теста PASS, static PASS. GitHub-подключение подтвердило пустой репозиторий; прямой Git и Hydrodactyl из среды недоступны. Реальной Rust/PostgreSQL/Docker/Telegram сборки ещё нет. [RELEASE_V022](docs/RELEASE_V022.md), [проверки](docs/VALIDATION.md).

## v0.21.0 — предыдущий инкремент

Низкоресурсный Linux QA runner (build / disposable PostgreSQL / Telegram trial), предварительная проверка Telegram API, обработка ошибок polling и отправки, ограничения соединений БД и Argon2. 26 миграций не изменены. 22 Python-теста и статические проверки PASS; удалённый Hydrodactyl/Telegram недоступны из-за DNS, Cargo/PostgreSQL/Docker не установлены. Бинарники не созданы. Не публиковать до P0. [RELEASE_V021](docs/RELEASE_V021.md).

## v0.20.0 — предыдущий инкремент

Добавлены исходники опциональной TOTP-защиты: AES-256-GCM для секретов, одноразовые резервные коды, атомарное потребление proof, step-up для пароля, developer keys и Mini App, управление через веб и поддержка входа Tauri. Миграция 0026 не изменяет Ledger. Новый `scripts/build-check.py` проверяет независимые стадии; текущая среда Rust/PostgreSQL/Docker не содержит. **Не публиковать до P0.** [MFA](docs/MFA_V020.md), [RELEASE_V020](docs/RELEASE_V020.md), [статус 42 разделов](docs/PROJECT_STATUS_RU.md).

## v0.19.0 — предыдущий инкремент

Telegram Mini App: отдельные короткие read-only сессии, HMAC initData, согласие с повторным вводом пароля, отзыв, журнал, 4 личных экрана. Tauri: CRUD получателей, шаблонов и бюджетов, пагинация и защита неопределённого retry. Миграция 0025 без денежных проводок. **Не публиковать до P0**: Rust/PostgreSQL/Docker/Telegram/native не проверены. [RELEASE_V019](docs/RELEASE_V019.md), [полный статус 42 разделов](docs/PROJECT_STATUS_RU.md), [VALIDATION](docs/VALIDATION.md).

## v0.18.0 — предыдущий инкремент

Платёжные шаблоны, избранные FX-рынки, приватные квитанции и ссылки на адресные запросы. Мобильный клиент: переводы с отдельным подтверждением/повтором существующего API, получатели, шаблоны, история и квитанции, запросы, рынки и стакан, заявки, уведомления, статусы карт и управление сессиями. Миграция 0024 добавляет только метаданные и приватные read endpoints, без изменения Ledger. **Не публиковать до P0**: Rust/PostgreSQL/Docker не проверены. [RELEASE_V018](docs/RELEASE_V018.md), [VALIDATION](docs/VALIDATION.md).

## v0.17.0 — предыдущий инкремент

Личные бюджеты, сохранённые получатели, приватные заметки и категории проводок, проверка получателя до подтверждения перевода, JSON-экспорт метаданных, четыре дополнительных read-only раздела Tauri. Миграция 0023 не изменяет денежные процедуры. Веб-банк: История → Аналитика → Бюджеты или Переводы → Сохранённые получатели. **Не публиковать до P0**: Rust/PostgreSQL/Docker не проверены. [RELEASE_V017](docs/RELEASE_V017.md), [VALIDATION](docs/VALIDATION.md).

## v0.16.0 — предыдущий инкремент

Новые миграции 0021–0022: атомарные core-процедуры, сокращение прямых grants, лимит сессий, отдельный one-shot `migrate`, долговременное расписание существующих DB jobs, личная аналитика и фильтруемая выписка. **Не публиковать**: Rust/PostgreSQL/Docker не проверены. Отчёт и 25 пунктов: [RELEASE_V016](docs/RELEASE_V016.md), результаты [VALIDATION](docs/VALIDATION.md).

Веб-банк: История → Аналитика. Экран использует реальные API-проводки; браузерные скриншоты в `docs/screenshots/reports-*.png` созданы с явными тестовыми fixtures.

## Быстрый запуск для тестирования

Используйте [QUICKSTART.md](QUICKSTART.md). Не запускайте smoke на рабочей базе. SQLite Compose не включает сервисы `postgres` и `migrate`.

### Проверка заявки на банк

Стандартный тариф: 10 000 VLR за рассмотрение, 100 000 VLR капитал, 10 000 VLR залог. Новый аккаунт получает только 1 000 VLR. Доступен ежедневный грант 500 VLR из ограниченного фонда, но полноценная прогрессия пока отсутствует, поэтому сценарий успешной заявки в тестах по умолчанию пропускается, если средств недостаточно. **Только для одноразовой тестовой БД** можно временно применить `tests/reduced_tariff_DISPOSABLE_ONLY.sql` и затем запустить `REQUIRE_FUNDED_APPLICATION=1 python3 tests/products_smoke.py`. Не применяйте этот fixture к существующим пользовательским данным. Игровой регулятор может одобрить или отклонить заявку; подробности в [docs/REGULATION.md](docs/REGULATION.md).

### Разработка

Rust 1.98 (baseline), Cargo, Node.js для синтаксической проверки JS. Lockfile ещё не сгенерирован: на среде разработки Rust отсутствовал, сеть закрыта. На первой машине с Cargo выполните `cargo generate-lockfile`, `cargo fmt --all`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`. Сохраните `Cargo.lock` в репозитории и переключите Docker build на `--locked` после успешной проверки. Скрипт `scripts/check.sh` повторяет проверки, при наличии инструментов и `.env`. Для независимых build gates используйте `python3 scripts/build-check.py --generate-lockfiles --mobile`; после успешной сборки `python3 scripts/live-check.py --confirm-disposable` (только изолированные временные БД). Не публикуйте сервис до прохождения проверок и устранения пунктов SECURITY.md.

### Coolify

Один контейнер `app`, локальный SQLite volume, внутренний 8080. Тестовый режим; не публиковать через Traefik до live QA. [Настройка](docs/DEPLOYMENT_ARNOS.md).

### Состояние

- Исходники: регистрация/вход, ограниченная сессия, стартовый грант, переводы в одном банке, журнал проводок, реестр, личный кабинет и платное учреждение компании с раздельным капиталом.
- Три валюты, счета и обеспеченные рынки NVA/VLR и ELN/VLR внутри Velora Bank. VLR — ценовой ориентир примерно 1 USD за 1 VLR, без обмена на реальные деньги.
- Добавлены виртуальные карты (выпуск, три дизайна, заморозка, закрытие), взносы и выплаты компаний, реестр лицензий и платные заявки на банк с резервированием капитала/залога и отменой.
- Добавлены базовый карточный процессинг Velora Pay, игровой регулятор, активация банков с депозитной лицензией, открытие счетов, RTGS VLR и ежедневный грант.
- Отсутствуют мобильные сборки, полноценная биржа, полный функционал Telegram Mini App и Owner Console, мультивалютный карточный/межбанковский процессинг, полноценные институты и другие разделы ТЗ.
- Сборка Rust, миграции и E2E с живым API не запускались в исходном окружении. См. [отчёт проверок](docs/VALIDATION.md).

### Документы

[ТЗ](docs/SPECIFICATION.md) · [TODO](TODO.md) · [Архитектура](ARCHITECTURE.md) · [Безопасность](SECURITY.md) · [API](docs/API_REFERENCE.md) · [Ledger](docs/LEDGER.md) · [Изменения](CHANGELOG.md). Название и палитра предварительные; лицензия не назначена до выбора владельцем.

## English (historical PostgreSQL-era project description; current start instructions: QUICKSTART.md)

Velora Finance is a Rust monorepo for a fictional financial simulation. No real money, real cards, payment networks or external exchanges. This increment contains source code for accounts, registration, a funded starter grant, intra-bank transfers, an immutable journal and a responsive web UI. The source has not yet been compiled or run with PostgreSQL; see the validation report. Run the local Compose command above with generated secrets. All major remaining requirements are tracked in TODO.md and the original specification. Do not deploy publicly yet. License is pending owner approval.

### Скриншоты текущего интерфейса (offline render, без backend)

[Лендинг desktop](docs/screenshots/landing-desktop.png) · [Вход desktop](docs/screenshots/login-desktop.png) · [Главная mobile](docs/screenshots/dashboard-mobile.png) · [Главная desktop](docs/screenshots/dashboard-desktop.png) · [Бизнес mobile](docs/screenshots/business-mobile.png) · [Тёмная тема](docs/screenshots/dashboard-mobile-dark.png) · [Лендинг mobile](docs/screenshots/landing-mobile.png) · [Карты mobile](docs/screenshots/cards-mobile.png) · [Заявка на банк mobile](docs/screenshots/bank-application-mobile.png)

### Один Git-репозиторий

После распаковки перейдите в `velora-finance/`:
```sh
git init -b main
git add .
git commit -m "Initial virtual finance foundation"
# После создания приватного репозитория:
# git remote add origin <URL>
# git push -u origin main
```

## Velora Pay

Рабочий сценарий в исходниках: Бизнес → Приём платежей; Переводы → Оплатить счёт. [Протокол, ограничения и инструкция](docs/PAYMENT_NETWORK.md). Только один банк и VLR.

## Регулятор и межбанк

[Настройка роли, тарифы, гранты, RTGS, тестирование](docs/REGULATION.md).

### Валютная биржа

Раздел «Рынки → Валютная биржа». Откройте NVA или ELN, выберите пару, цену и целое число лотов. Подробности и ценовой ориентир — [docs/FX.md](docs/FX.md). На чистой одноразовой БД: `ALLOW_DISPOSABLE_FX_TEST=1 python3 tests/fx_smoke.py`.

### v0.7.0 — банковские продукты и экономика

[Условия, проводки, API, ограничения и тесты](docs/ECONOMY_V07.md). Новые разделы в «Рынки»: вклады/кредиты, Luma Market и работа. См. также [проверки](docs/VALIDATION.md).

### v0.8.0 — центральные банки

Раздел «Рынки → Центральные банки»: ставки, резервы, предложения и отдельный фонд эмиссии. См. [MONETARY_V08.md](docs/MONETARY_V08.md).

### v0.9.0 — управление коммерческим банком

Профиль → Управление банками: отдельный кабинет учредителя, приглашения аналитиков и менеджеров продуктов, агрегированный баланс VLR, лицензии, первоначальный капитал, черновики вкладов и кредитов, аудит. См. `docs/BANK_MANAGEMENT_V09.md`. Черновики не являются опубликованными продуктами.

### v0.10.0 — инвестиции и поддержка

Рынки → Инвестиции: регистрация выпуска долей компании, первичное размещение, вторичные предложения, частичная покупка, резервы, портфель и история. Профиль → Поддержка: обращения, переписка, закрытие и отдельная очередь для назначенных сотрудников. [Описание, API и ограничения](docs/INVESTMENTS_SUPPORT_V010.md). [Инвестиции](docs/screenshots/investments-mobile.png) · [Поддержка](docs/screenshots/support-mobile.png).

На **отдельной одноразовой БД** после сборки и миграций: `ALLOW_DISPOSABLE_INVESTMENT_TEST=1 python3 tests/investments_smoke.py` и `ALLOW_DISPOSABLE_SUPPORT_TEST=1 python3 tests/support_smoke.py`. Эти тесты ещё не запускались в среде разработки; требуется PostgreSQL, Rust и Docker.

### v0.11.0 — уведомления, кешбэк, Telegram, API preview

- Колокольчик: персональные уведомления за 30 дней, непрочитанные и отметка прочтения. Профиль → Кешбэк: 2% за новые чеки NPC Luma Market, до 10 VLR/сутки, вручную в течение 7 дней, выплата из выручки магазина.
- Профиль → Telegram: двухэтапная привязка. В `.env` / Coolify добавьте `TELEGRAM_BOT_TOKEN` (секрет, не коммитить); перезапустите единственный контейнер app. Бот работает через long polling в личном чате, без webhook и дополнительного прокси. Команды `/start`, `/help`, `/link`, `/balance`, `/notifications`. Денежных действий, push и Mini App пока нет.
- Публичный портал `/developers`, OpenAPI preview `/developers/openapi.json`. Охватывает 8 маршрутов, не является полным SDK/sandbox.
- [Подробности и ограничения](docs/ENGAGEMENT_V011.md). [Уведомления](docs/screenshots/notifications-mobile.png) · [Кешбэк](docs/screenshots/loyalty-mobile.png) · [Telegram](docs/screenshots/telegram-mobile.png) · [Разработчики](docs/screenshots/developers-mobile.png).
- После сборки на одноразовой БД: `ALLOW_DISPOSABLE_ENGAGEMENT_TEST=1 python3 tests/engagement_smoke.py`. Не запускать на рабочих данных. Сетевой Bot API проверяется отдельно с собственным токеном.

### v0.12.0 — терминалы и мобильный клиент

- `/terminal`: отдельная касса, ключи устройства, оплата и демонстрационный чек.
- `sdk/terminal`: Rust SDK и CLI для внутренней платёжной сети.
- `apps/mobile`: локальный клиент Tauri 2 (вход, счета, история), отдельный Cargo workspace в том же Git-репозитории. APK/IPA пока нет.
- Инструкции: [DEVICES_MOBILE_V012.md](docs/DEVICES_MOBILE_V012.md). Браузерные проверки: `python tests/devices_ui.py`. Live smoke: `python tests/devices_smoke.py` (только disposable).

### v0.13.0 — безопасность и API-доступ

В профиле появились «Безопасность» и «API-ключи». Сессии действуют один час, журнал входов хранится 30 дней. Ключи разработчиков — отдельные, на 30 дней, только чтение собственных остатков или истории. Отзыв сессии не отзывает ключ.

Для начальной Telegram Owner Console задайте `TELEGRAM_OWNER_IDS` (числовые Telegram ID через запятую) вместе с `TELEGRAM_BOT_TOKEN`. Команды `/owner`, `/owner_status` доступны только в личном чате с ботом и только указанным ID; никаких финансовых или системных изменений.

См. [docs/ACCESS_V013.md](docs/ACCESS_V013.md). Интеграционный тест (только одноразовая БД): `ALLOW_DISPOSABLE_ACCESS_TEST=1 python3 tests/access_smoke.py`.

### v0.14.0 — виртуальная касса и безопасность

- Веб-банк → Переводы → Банкоматы (или `/atm` после входа): собственный кошелёк, снятие/возврат VLR, лимит, запас, история и TXT-чек.
- Профиль → Безопасность: смена пароля и отзыв всех сессий/ключей разработчиков.
- История → CSV: до 1000 собственных проводок.
- [Спецификация и проверка](docs/ATM_SECURITY_V014.md); [тесты](docs/VALIDATION.md). Без новых переменных окружения.

### v0.15.0 — защита покупок, выплаты по долям, запросы денег

- Рынки → Страхование: защита виртуальных покупок Luma Market от подтверждённого отзыва версии. Оформление в первые 24 часа, премия 10%, покрытие 80% до 100 VLR, срок 30 дней. Два разных регулятора подтверждают событие; выплата из заранее выделенного резерва. Это не настоящая страховка.
- Инвестиции → Выплаты по долям: пропорциональное распределение средств сверх первоначального капитала, без автоматического вывода о прибыли.
- Переводы → Запрос денег: отправка, оплата после подтверждения плательщика, отклонение/отмена, срок 7 дней, уведомления.
- [Модель, API и ограничения](docs/EXTENSIONS_V015.md). Миграция 0020 применяется при старте. Новые переменные окружения не требуются. Перед обновлением сделайте резервную копию.
- Только на свежей одноразовой БД: `ALLOW_DISPOSABLE_EXTENSION_TEST=1 python3 tests/extensions_smoke.py`, затем `python3 scripts/check-ledger.py`. Проверка Rust и PostgreSQL не выполнена в среде разработки; не публиковать до живых тестов.


## SQLite migration (historical notes)

See [SQLite port status](docs/SQLITE_PORT.md) and [arnos.dev setup](docs/DEPLOYMENT_ARNOS.md). The full server currently still requires PostgreSQL.
