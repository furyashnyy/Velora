> SQLite candidate 8: Default candidate runtime is SQLite with local WAL and one writer, no database service; legacy PostgreSQL source is archived outside the default workspace. Full import and live parity remain open. See docs/SQLITE_PORT.md.

# Архитектура и ADR (0.1.0)

## ADR-001: модульный монолит
Rust Axum + SQLx + PostgreSQL; одно приложение, встроенные HTML/CSS/JS-ресурсы. JS — временный транспорт/UI, финансовых решений на клиенте нет. Это осознанное отклонение от Leptos/WASM; план переноса после стабилизации API. Tauri ещё не создан. Отдельные crates появляются при наличии реального кода. Выбраны Rust 1.98, ветки Axum 0.8, SQLx 0.8, PostgreSQL 17 как известные стабильные линии, а не утверждение о последних версиях; совместимость не подтверждена компиляцией. Ссылки: https://doc.rust-lang.org/book/ , https://docs.rs/axum/0.8/axum/ , https://docs.rs/sqlx/0.8/sqlx/ .

## ADR-002: деньги
Суммы int64 в минимальных единицах, в JSON строки. Проводки credit-positive, debit-negative. Остатки вычисляются из записей; это корректный, но не масштабируемый read model. Глобальный advisory lock на денежную транзакцию сериализует расходы — сознательный выбор для ранней версии, далее детерминированные блокировки счетов и проекции. Только две проводки на журнал, только VLR. Данные не удаляются, компенсации будут отдельным событием. Дальнейшие механизмы — holds, многокнижные settlement, PvP/DvP, межбанк и восстановление проекций.

## ADR-003: границы
Один мир; есть активация коммерческих банков и VLR RTGS, а также спот NVA/ELN внутри Velora Bank (см. docs/FX.md). Сессии — bearer на час, в браузере только в памяти; хеш токена в БД. Никакого глобального owner API пока нет. Будущая owner-консоль только Telegram, согласно ТЗ. CORS не разрешён. TLS только через существующий Traefik. С v0.16.0 миграции вынесены в одноразовый сервис `migrate`, runtime `app` получает только DATABASE_URL и проверяет контрольные суммы схемы (живое тестирование открыто).

## ADR-004: FX (проектное решение, не реализация)
Price-time priority, integer lots/ticks, durable последовательность команд, резервирование обеих сторон до сопоставления, атомарный PvP через ledger. Сначала спот, затем производные; нет реальных рынков и рыночных данных. Не строить торговый UI на фиктивных ценах.

## ERD текущей схемы
```mermaid
erDiagram
    CURRENCIES ||--o{ INSTITUTIONS : denominates
    INSTITUTIONS ||--o{ ACCOUNTS : book
    CURRENCIES ||--o{ ACCOUNTS : currency
    USERS ||--o{ ACCOUNTS : owns
    USERS ||--o{ SESSIONS : authenticates
    USERS ||--o| GRANTS : receives
    JOURNAL ||--|{ POSTINGS : records
    ACCOUNTS ||--o{ POSTINGS : posted_to
    USERS ||--o{ TRANSFERS : initiates
    JOURNAL ||--o| TRANSFERS : settles
    JOURNAL ||--o| GRANTS : grants
```

## Визуальное направление
Velora — рабочее название. Светлые тёплые поверхности, глубокий зелёный, геометрический логотип, табличные цифры, компактные строки истории, контрастная тёмная тема. Главная → вход/регистрация → обзор → перевод → подтверждение → серверный результат; реестр и история отдельными разделами. Без фиктивных графиков и недоступных кнопок. Принципы Unslop: https://github.com/heydamir/unslop — последовательная работа с иерархией, отступами, цветом, типографикой, формами и состояниями. Не заявляем полный визуальный аудит всех экранов.


## Инкремент 0.3.0

`products.rs` объединяет первые API карт, движений компании, лицензий и банковских заявок. Это временный модуль модульного монолита, отдельные domain crates будут выделяться при росте. Миграции 0005/0006 являются additive, старые checksum не меняются. Тарифы versioned, операции защищены общей блокировкой ledger; независимые книги/межбанк пока отложены. Веб-слой `products.js` подключён тем же сервером; новый контейнер не нужен.

## 0.5.0 — Регулируемые банки

`regulation.rs`, `regulation.js`, миграция 0008. Один Rust-процесс и та же БД. RTGS через три журнала с общей корреляцией и атомарным commit, без отдельного процессинга. Глобальный lock 61001, отложенная сверка резервных активов и обязательств. Игровая роль хранится отдельно от системного администрирования.

## v0.7.0

Модуль `economy.rs`, миграция 0010 и `economy.js`. Транзакционные процедуры SQL, единый процесс Axum, фоновые проходы срока. См. docs/ECONOMY_V07.md.

## v0.9: управление банками

Модуль `management.rs` + миграция 0012 реализуют организационный контур. Чтение и запись через узкие SECURITY DEFINER функции; роль учредителя определяется активированной заявкой, остальные роли ограничены банком. Денежные проводки не создаются. Данные баланса читаются из ledger; реестр первоначального капитала — из заявки.

## ADR-010: доли и поддержка

Миграции 0013–0014: отдельные целочисленные holdings/offers/trades и support tickets/messages/agents. Денежная часть долей проходит через `regulated_pair` и lock 61001; DvP в одной PostgreSQL-транзакции, deferred supply checks. Модель первичного размещения — продажа долей учредителя в пользу компании, не полноценный капитал/IPO. Поддержка использует собственную блокировку 61002, узкие функции и отдельную роль; не является owner-консолью. Rust HTTP модули подключены к прежнему монолиту. См. `docs/INVESTMENTS_SUPPORT_V010.md`.

## ADR-011: engagement and optional Telegram

The inbox is a private read model over committed Ledger postings and customer support replies, not a financial side-effect trigger. Read markers are scoped by recipient. Cashback is a separate `regulated_pair` transaction under lock 61001, receipt PK deduplicates replay. Source is the existing NPC shop revenue account. Telegram polling runs in the same process, disabled by default, with a separate link protocol and lock 61016; no session issuance, money actions or owner access. The developer portal is served by Axum as static assets. See `docs/ENGAGEMENT_V011.md`.

## v0.14: кассовые единицы и безопасность

ATM использует отдельный фонд в существующей книге Velora. Вместимость и лимиты проверяются в транзакции под 61001; это виртуальные кассовые единицы, не эмиссия ЦБ. Смена пароля и выдача проверенной сессии сериализуются с отзывом API-ключей под 61002. Подробнее в [ATM_SECURITY_V014.md](docs/ATM_SECURITY_V014.md).

## v0.15 extension domains

`apps/backend/src/extensions.rs` dispatches scoped commands into migration 0020. Protection uses a separate pre-funded pool and a per-policy hold; distributions snapshot holdings and write immutable payout lines; money requests are consent-based state transitions. All three settle via the existing financial lock and paired journal, and use a shared actor/key/payload replay table. The shop catalogue view suppresses availability of recalled versions; the existing inbox read model includes private request events. These domains are partial implementations within Velora's existing single VLR book, not independent insurance or securities clearing institutions. See `docs/EXTENSIONS_V015.md`.

## v0.16 — core, scheduler и отчётность

0021 закрывает прямые core INSERT/DELETE и post_pair для runtime, вводит typed SECURITY DEFINER procedures. Регистрация завершает выдачу стартового гранта и сессии атомарно. Старый перевод получает actor из session hash и берет locks 61002 → 61001. 0022 заменяет in-memory таймеры на persisted DB schedules с атомарным claim/completion; существующие функции финансового домена неизменны, job audit и retry в БД. Внешняя доставка outbox не реализована. Новый read-only reports слой группирует только личные проводки по валютам, типам, UTC-дням. См. docs/RELEASE_V016.md.

## v0.17 — личные метаданные

Миграция 0023 добавляет отдельные таблицы personal_budgets, personal_contacts, personal_posting_notes; они не являются счетами, не имеют денежных проводок и не изменяют Ledger. Все write-процедуры получают actor из hash активной сессии под lock 61002, read-процедуры session-scoped. Бюджеты и категории вычисляются из существующих postings и journal, exact numeric, UTC месяц, раздельные валюты. Контакты используют UUID существующего личного счёта Velora/VLR; preview не возвращает идентификацию владельца, сумму или историю, не является авторизацией. Tauri bridge принимает фиксированный enum маршрутов, не произвольный URL. Подробнее docs/RELEASE_V017.md.


## ADR v0.18 — workspace metadata / mobile transfer

`payment_templates` и `market_watchlist` — личные метаданные (не счета/hold/проводки). Новые функции определяют владельца по hash активной сессии, а не caller user_id; записи ограничены и сериализованы существующим access lock 61002. Receipt читает конкретную существующую проводку только через её принадлежащий пользователю account, request detail проверяет requester/payer. Новые GET не инициируют операции. Fragment deep link хранит UUID запроса, не секрет; все действия остаются за прежней машиной состояний. Tauri `TransferDraft` хранит в Rust точный payload/UUID/attempted; подтверждение использует прежний `core_transfer`, не вводит параллельный Ledger. Draft volatile; восстановление между запусками не реализовано, при неопределённом исходе нужен просмотр истории. Не добавлены новые сервисы или reverse proxy. Rust/SQL ещё не исполнены.

## v0.19 — Mini App read boundary

`mini.rs` проверяет Telegram proof, `0025` хранит consent/proof/scoped sessions/access events; `mini_read` выдаёт собственные read models. Никаких новых money mutations. Session namespace изолирован от обычного actor. Telegram bot `/app` ведёт на `/mini`, отдельный page-scoped CSP; все HTTP/bot/jobs по-прежнему в app. Tauri использует новые типизированные metadata commands и валидированный history cursor, а существующий API остаётся источником данных.


## ADR v0.20 — opt-in MFA и атомарное consumption

Seed encrypt/decrypt и RFC 6238 verifier находятся в Rust `mfa.rs`; PostgreSQL 0026 хранит только sealed seed, one-time recovery digests, pending session FK и events. Advisory lock 61002 сериализует proof consumption вместе с созданием банковской сессии или чувствительной операцией; CAS factor UUID закрывает race enrollment/disable. Отзыв Mini consent сохраняет порядок 61002→61016. `VELORA_MFA_KEY` передаётся только app. Никаких изменений Ledger. Реальная криптография/SQL и deployment ещё не подтверждены; решение временно полагается на trusted runtime, не защищает от его компрометации. Документ [MFA_V020.md](docs/MFA_V020.md).


## v0.21.0 — ресурсно-ограниченный QA

Отдельный локальный `scripts/panel-check.py` использует тот же workspace и бинарники, без вложенного Docker. Build/test, native disposable PostgreSQL 17 и короткий bot trial — независимые режимы. PostgreSQL и HTTP слушают loopback на временных портах; миграционный процесс отделён от runtime. Существующая Compose архитектура и Ledger не изменены. Pool и Argon2 concurrency настраиваются окружением. Доставка Telegram по-прежнему не durable outbox.

## v0.22.0 — импорт и проверяемые сборки

Исходники монорепозитория могут передаваться как полный Git bundle с отдельной веткой. CI manual-only, read-only contents, без production credentials; Rust workspace tests/build отдельно от SQL integration. Артефакты включают lockfile, версию, SHA-256 исходного workspace и файлов. Docker live runner использует новый временный Compose project и тот же lockfile, но отдельную сборку образа; результаты не взаимозаменяемы.
