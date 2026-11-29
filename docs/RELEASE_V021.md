# v0.21.0 — низкоресурсная сборка и проверка Telegram

База: полный ZIP v0.20.0. Новых миграций/денежных проводок нет. Владелец предложил выделенный Hydrodactyl с 1 CPU / 2 ГБ RAM / 5 ГБ диска. DNS текущей среды не разрешает `panel.arnos.dev` и `api.telegram.org`; не было подключения к API, создания серверов, загрузки исходников или запуска на хостинге. Локально Cargo, Rust, PostgreSQL и Docker отсутствуют. Исходники и тесты подготовлены, но бинарники и Cargo.lock не сгенерированы. Никаких действующих API-ключей в архиве. Сборка не подтверждена.

## Реальные изменения

| № | Изменение | Уровень проверки |
|---:|---|---|
| 1 | Linux panel build runner, реальные cargo test/build, генерация lockfile только при отсутствии | Python runner source; Rust NOT RUN |
| 2 | Один Cargo job, один codegen unit, без incremental/debug info, собственные registry и target | Python unit PASS |
| 3 | Контроль выделенного диска 4 ГиБ и остатка 512 МиБ с учётом hardlinks | Python unit PASS |
| 4 | Блокировка параллельных запусков и проверка управляемых symlink путей | Исходники |
| 5 | Таймауты стадий, завершение process group и обработка SIGTERM | Python timeout/failure unit PASS, SIGTERM source |
| 6 | Выходной manifest бинарников, SHA-256, контроль устаревших/подменённых артефактов | Manifest unit PASS, реальные бинарники NOT RUN |
| 7 | Изолированное окружение, отсутствие реальных DB/Telegram credentials у обычных тестов | Python unit PASS |
| 8 | Native PostgreSQL 17 без Docker, отдельный cluster, loopback и случайные порты | Исходники; live NOT RUN |
| 9 | Отдельная runtime role и migration credentials, ограничение ресурсов БД | Исходники; live NOT RUN |
| 10 | Повторное применение миграций и перезапуск backend с health check | Исходники; live NOT RUN |
| 11 | Запуск всех прежних smoke по отдельности/все последовательно, native SQL fixture adapter | Исходники; live NOT RUN |
| 12 | Ledger reconciliation и очистка временного кластера, безопасное сохранение при ошибке stop | Исходники; live NOT RUN |
| 13 | Read-only Telegram preflight getMe/getWebhookInfo, без изменения webhook/очереди | Mock tests PASS |
| 14 | Bot trial с временной БД, bounded duration, health и подтверждением ответа Telegram | Исходники; live NOT RUN |
| 15 | Rust Bot API identity check, webhook conflict и остановка при неверном токене | Rust source/test NOT RUN |
| 16 | Классификация ошибок polling, 409 backoff, 429 retry_after | Rust source/test NOT RUN |
| 17 | Ограничение тела Bot API, таймаут подключения, отключение redirects/proxy | Rust source/test NOT RUN; Python preflight tests PASS |
| 18 | Обработка команд с @username и исключение команд, адресованных другому боту | Rust source/test NOT RUN |
| 19 | Безопасные логи ошибок команд и sendMessage, подтверждённая доставка, отсутствие неоднозначного resend | Rust source NOT RUN |
| 20 | Настраиваемый DB pool (1–32) и Argon2 slots (1–8), backward-compatible defaults | Rust source NOT RUN |
| 21 | Независимая команда `velora-server --version` и smoke CLI terminal | Rust source NOT RUN |

Не добавлены новые банковские продукты. Все P0 проверки старых подсистем остаются открыты. `QUICKSTART.md` — самостоятельная инструкция; `TODO.md` и `PROJECT_STATUS_RU.md` содержат полный backlog. Ограничения панели должны быть выставлены владельцем: мягкая проверка не гарантирует жёсткую квоту или отсутствие OOM. Не устанавливать Android SDK на 5 ГБ контейнер. Rust Bot API не имеет durable delivery/outbox; long polling потребляет обновления только при явном запуске тестового бота. Если ответ потерян, автоматическая повторная отправка не выполняется во избежание дублей. Проверяется факт подтверждённого ответа, не полный E2E всех Telegram команд, привязки и Mini App. Логи Python preflight никогда не выводят тело/URL.
