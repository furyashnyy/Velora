> SQLite candidate 8: SQLite candidate remains development-only, not production approved. File access is administrative authority; enforce private local volume and single backend replica. No PostgreSQL role separation in SQLite. Full import, Rust and HTTP QA remain blockers.

# Безопасность: ранний инкремент, не production

| Угроза | Реализованное ограничение | Открытый риск / необходимая проверка |
|---|---|---|
| Кража пароля | Argon2id по умолчанию, соль, ограничение параллельных хешей | Тест параметров, 2FA, reset, email verification, защита от enumeration |
| Кража сессии | Случайные токены из двух UUID v4, SHA-256 в БД, TTL 1 час, отзыв при logout, без persistent browser storage | XSS/память браузера, отзыв всех сессий, refresh, mobile secure storage |
| BOLA | Отправитель выводится из токена и ownership | Полноценная матрица ролей, negative tests |
| Double spend | Advisory lock, проверка доступности, атомарный журнал | Concurrency test не запускался, нагрузка/разные экземпляры |
| Replay | Scoped idempotency key + сравнение нормализованных параметров | Долгосрочное восстановление клиентского ключа после перезагрузки |
| Tampering | Runtime не имеет DML на journal/postings, security definer с фиксированным search_path, immutable triggers | Runtime может вызывать разрешённую функцию и создавать пользователей; скомпрометированный app всё ещё опасен. Разделить миграционный секрет и усилить DB business constraints |
| XSS/CSRF | textContent, CSP, no inline JS, no cookies, no cross-origin authorization, host allowlist | Реальный аудит, заголовки HSTS на Traefik, egress ограничение |
| Abuse | Глобальные и username/user лимиты в БД, max body 16 KiB | Возможен DoS через общий лимит, farming аккаунтов, сессии без device limits. Добавить доверенный proxy/IP limiter и систему регистрации |
| Real money | Только собственный namespace, нет реальных платёжных API или карт | Негативные проверки обязательны при добавлении карточной сети |

Не размещать публично до проверок. Ограничить доступ тестовой средой через существующий proxy/firewall. Не использовать реальные персональные данные. Внешние интеграции отсутствуют. Нет глобальной админки. До v0.15 миграционный секрет был передан процессу приложения; в v0.16 выделен одноразовый migrate (Docker/upgrade ещё не проверены). Логи не выводят тела запросов и токены. Отсутствуют backup automation, security audit, журнал входов, audit actor context для всех действий, полноценный rate limiting, email, MFA, privacy export/deletion и антифрод. Отдельные world/tenant scopes ещё не реализованы.


## 0.3.0: границы новых модулей

Runtime не имеет INSERT/UPDATE/DELETE на таблицы карт, лицензий, движений компании и заявок; операции идут через ограниченные SECURITY DEFINER функции, которые проверяют owner и допустимое состояние. Это не защищает от полного компрометации runtime credentials или владельца БД: серверная граница доверия сохраняется. В браузере не используются настоящие PAN, PIN/CVV или внешняя обработка платежей. Управление картами пока защищено только bearer и версиями, без step-up auth; добавить до публикации. Нет проверки реального бренда заявителя, полного надзора, автоматического истечения заявки или ролей компании. Выплаты компании доступны учредителю без дополнительных подписей. Требуется живой тест миграций/прав/конкурентных операций.

## 0.5.0

Роль регулятора выдаётся только оператором БД, не при регистрации; самоодобрение запрещено. SQL функции проверяют роль и состояние заявки, отмена финального решения невозможна. Отдельная выдача ролей через Telegram и многостороннее согласование ещё не реализованы. Грант ограничен по аккаунту, не предотвращает создание множества аккаунтов; до публичного запуска необходима антифарм-политика. Не считать runtime DB role безопасным при компрометации: старые возможности вставки accounts и вызова post_pair требуют отдельного аудита.

## v0.7.0

Только scoped договоры, покупки и задания; SECURITY DEFINER с фиксированным search_path; частные функции расчётов закрыты от PUBLIC. Ограничения: простая модель доверенных игровых заданий без арбитража, кредит без полного скоринга. Не публиковать до живых тестов и аудита.

## v0.9: организационные роли

Приглашение требует согласия сотрудника, отзыв прекращает доступ. Сервер проверяет роль по конкретному банку и действию; управление не даёт системных полномочий. Мутации используют идемпотентность, версию и блокировку. Аудит неизменяем для runtime. Новые таблицы не получают прямых runtime-grants. SQL и Rust требуют живой проверки; не использовать в production до неё.

## v0.10.0: доли и обращения

Таблицы долей/обращений без прямых runtime-grants. Доступ через SECURITY DEFINER с фиксированным search_path; проверки ownership, идемпотентности и резервов. Общая блокировка финансовых операций, целочисленная цена, отсутствие шортов и реальных активов. Поддержка проверяет актуальность роли и назначение; очередь не раскрывает темы. Текст рендерится через textContent. Открытые риски: клиентское восстановление idempotency после перезагрузки, ручное назначение/отзыв роли, доступ DBA, отсутствие политики удаления и антиспама на длительном интервале, отсутствие полноценной модели корпоративных прав и брокерских лицензий. Live SQL/Rust проверки не проведены; production запрещён до них.

## v0.11: inbox, rewards and Telegram

New tables have no direct runtime grants; scoped SECURITY DEFINER functions have fixed search_path and PUBLIC execution revoked. Inbox filters by authenticated recipient; reading foreign event IDs returns 404. Cashback uses authoritative receipt, policy, cap and balance under the existing ledger lock; replay returns the prior reward. The optional bot only accepts private messages from matching positive user/chat IDs, short-lived one-time link token hashed in PostgreSQL, explicit browser confirmation and unique numeric Telegram ID. Commands are read-only; unlink removes access, no Telegram session exists. The raw one-time linking command traverses Telegram, so use only the operator's private bot; it is not logged by app. The bot token is secret and must not be logged, stored in git, or exposed in proxy config. No real card data or secrets are sent as bot replies. Remaining: real compile/SQL tests, private-chat integration tests, delivery retries/deduplication, user consent/retention, step-up, threat modeling, rate limits and authorization review. Long polling is single replica; no webhook or owner admin in this release. Do not deploy publicly before live checks.

## v0.12.0: терминалы и локальный клиент

- Ключи POS имеют отдельный префикс, хранятся хешированными, имеют TTL 30 дней; ротация/отзыв сериализованы с финансовыми командами. Права ограничены одним устройством. SQL-функции SECURITY DEFINER с фиксированным search_path, таблицы закрыты для прямого доступа runtime.
- Не хранить ключ в localStorage, логах или параметрах URL; исходники CLI принимают его через окружение. Для production требуется защищённое provision/хранилище, индивидуальные лимиты и живой аудит.
- Tauri: фиксированный HTTPS origin, локальный интерфейс, Rust-мост с ограниченными командами, токен только в памяти; процесс не хранит долгоживущие credentials. Secure storage/биометрия и hardening native runtime ещё не проверены.

## v0.13 access boundary

New developer tokens use a disjoint `vdev_` prefix; only SHA-256 digests are stored, and read operations are restricted by key owner and one scope. Session revocation operates on own active sessions and never exports token hashes. Access-management functions recheck the session in SQL before mutation. Already-authorized in-flight requests may complete. API keys survive session logout by design and require separate revocation. Step-up, per-key rate limits, full audit and independent sandbox are not yet implemented. Owner read-only commands require numeric Telegram ID allowlist and private chat; no public admin routes are added. Do not expose publicly until Rust, PostgreSQL and Telegram checks pass.

## v0.14

Смена пароля требует действующей сессии и текущего пароля, заменяет Argon2-хеш и отзывает все сессии и персональные API-ключи в одной транзакции. Связь Telegram и ключи POS отдельно управляются владельцем. Уже начатые запросы могут завершиться. CSV доступен только владельцу банковских счетов по bearer обычной сессии, без пользовательского свободного текста. ATM не принимает реальные карты, PIN, купюры или реальные платежи. Живые проверки обязательны до публичного запуска.

## v0.15 — protection, distributions and money requests

Ordinary session authentication only. Scope checked in database domain functions; no direct runtime writes to new tables; PUBLIC execute revoked, fixed search_path. Monetary operations reuse global ledger lock and payload-bound idempotency. Insurance claims require two distinct regulators and a matching pre-existing protected purchase; collusion, operational risk, privacy retention and abuse controls need further review. Distribution preserves recorded starting capital but is not proof of profit or solvency. Money requests have no spending authority and are scoped to requester/payer; expiry and spam limits are enforced. No real claims, real cards or external payments. Existing authorization races and earlier broad runtime grants remain audit items. No live verification of migration 0020 or server build.

## v0.16 — изменения границы доверия

Новые исходники 0021–0022: runtime больше не получает прямой INSERT в core таблицы или EXECUTE post_pair, прямой DELETE сессий/auth buckets отозван, session cap 10, core transfer повторно проверяет токен в SQL. Миграционный credential отделён; текущий DB owner остаётся широкопривилегированным, runtime по-прежнему trusted backend, имеет read access к users/sessions и множество domain SECURITY DEFINER функций с actor аргументами. Это **не** полноценная защита при компрометации runtime. Не закрыты SQLx migration integrity в живой БД, BOLA остальных модулей, step-up, MFA, глобальные rate-limit DoS и replay остальных операций. Reports фильтруются по user_id, cursor ownership, bounded export; не являются неизменяемым документом. Scheduler хранит SQLSTATE, а не сообщения; Telegram диагностика только read-only allowlist. До публичного запуска необходим полный аудит и live тесты.

## v0.17 — приватность метаданных

0023 запрещает прямые права runtime к новым таблицам, использует SECURITY DEFINER с фиксированным search_path, session hash, scope пользователя, ограничения длины и количества записей. Не вводить реальные персональные данные в заметки/названия. Метаданные не шифруются отдельным ключом, их резервные копии требуют той же защиты, что и БД. JSON-экспорт требует bearer, не кэшируется, содержит приватные данные; пользователь отвечает за локальный файл. Preview проверяет точный UUID, не подтверждает личность; наличие счёта доступно аутентифицированному клиенту с известным UUID и rate limit. Новый мобильный allowlist не принимает произвольный URL и не выводит токен в webview; persistent secure storage ещё нет. Браузерные проверки XSS только fixtures, SQL/Rust/модель угроз не проверены живым тестом. Сохраняются все прежние P0 риски.


## v0.18.0 — шаблоны, квитанции, ссылки и mobile actions

Миграция 0024 не изменяет финансовые процедуры. Запрещены raw table grants на новые таблицы; четыре функции с fixed search_path, session hash, ownership/participant checks, лимиты и throttling. Квитанция не раскрывает чужой account и не является подписанным доказательством реального платежа. Ссылка содержит UUID существующего адресного запроса, не token; требует входа и участия, открытие не списывает, нет публичного checkout. Clipboard требует разрешения браузера, при отказе показывается копируемая строка. UI выводит пользовательский текст через textContent. В Tauri используются строго перечисленные routes, UUID/amount validation и versioned card mutation; pending transfer хранится в Rust и повторяет прежний key/payload. После перезапуска draft утрачен, secure storage и step-up отсутствуют. Все прежние риски bearer, revocation race в старых функциях, глобального throttling, BOLA и runtime DB остаются в P0. Браузерные fixtures не доказывают защиту от реальных гонок и SQL grants; проверка PostgreSQL и Rust NOT RUN.

## v0.19 — изолированный read-only Telegram Mini App

Новый токен `vmini_` не принимается banking/POS/dev API. Только проверенный HMAC Telegram initData + fresh auth_date + явное согласие ранее привязанного пользователя (password step-up). MAC replay storage, TTL 15 мин, cap 3, DB actor scope и rate limits. Revocation/disable, unlink/password change, private access audit; no raw grants on new tables. Не логировать initData/proof/token/password. CSP допускает Telegram SDK и web embed только на `/mini`. Runtime DB role является доверенной для verifier output; живой privilege audit и HMAC/SQL/Telegram тесты не пройдены. Mini App read-only, TOTP/recovery, secure storage, external outbox остаются открыты.


## v0.20 — TOTP и остаточные риски

Добавлены encrypted seed (AES-256-GCM с AAD user/factor), одноразовые digest-only recovery codes и pending/session-bound enrollment, атомарное потребление proof под 61002; старые SQL login/password/developer_issue/mini_consent entry points отозваны у runtime. Login, password change, developer key issue и Mini consent enable требуют proof для enrolled account. При изменении фактора отзываются банковские сессии, developer keys и Mini consent. Потеря ключа не отключает MFA. Все процедуры и Rust-код **NOT RUN**; SQL доверяет криптографической проверке в Rust, компрометация runtime credentials остаётся угрозой. POS/Telegram bot и денежный step-up остаются отдельным scope. Нет key rotation/vault/реального recovery runbook test, email reset/passkeys, secure mobile storage, distributed antifraud, полного BOLA review. См. [MFA_V020.md](docs/MFA_V020.md).


## v0.21.0 — изолированный QA и Telegram

`panel-check.py` не читает рабочую `.env`, не получает удалённый доступ, не изменяет настройки панели, создаёт временную локальную БД с отдельными credentials. Мягкий контроль диска не заменяет квоту/cgroup. Telegram preflight не изменяет webhook; Rust long polling проверяет identity, не логирует payload/URL/token, не повторяет неоднозначную отправку. Telegram trial требует отдельный тестовый токен, подтверждённый ответ и отсутствие известных ошибок. Никаких действующих секретов в архиве. Прямые проверки Rust/DB/Telegram NOT RUN; исходники не считаются production.

## v0.22.0 — границы публикации и артефактов

`source-guard.py` отклоняет частные env, symlink, ключевые форматы и распространённые шаблоны токенов, но это не полноценный secret scanner и не proof отсутствия любых секретов. GitHub workflow не получает production keys и не запускается по pull_request, panel subprocess uses environment allowlist. SHA-256 manifest обнаруживает несоответствие файлов, но не является цифровой подписью или attestations. `deploy-preflight.py` проверяет literal env без раскрытия значений; не подтверждает соединение или настройки инфраструктуры. Не используйте открыто переданные ключи; перевыпустите их.
