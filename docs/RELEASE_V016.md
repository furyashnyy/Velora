# v0.16.0 — инженерная стабилизация, личная аналитика, фоновые операции

Статус: **исходники и браузерные fixtures**, не проверенный серверный релиз. Только симуляция, без реальных средств. Baseline: оригинальный ZIP v0.15.0 SHA-256 `dfdf22d9226b2fa57c66abd54fd0c3c41fe2f634f3b81902ff0a49f0c2bfb1e2`. Все 20 прежних миграций и оригинальное ТЗ сохранены, контрольный список `tests/baseline_015.sha256`. Новые миграции: 0021 и 0022. Ни один раздел ТЗ не закрыт целиком.

## Реестр конкретных изменений

| № | Изменение | Проверка |
|---|---|---|
| 1 | Регистрация: создание пользователя, счёта, гранта, outbox и сессии в одной транзакции | Исходники; live NOT RUN |
| 2 | Перевод: проводки, idempotency record и outbox в типизированной процедуре, без произвольного actor из запроса | Исходники; live NOT RUN |
| 3 | Контроль активной депозитной лицензии при регистрации и старом переводе | Исходники; live NOT RUN |
| 4 | Перевод повторно проверяет действующую сессию под access lock, совместимую с отзывом/сменой пароля | Исходники; live NOT RUN |
| 5 | Закрыты прямые runtime INSERT пользователей, счетов, сессий, грантов, переводов, outbox и EXECUTE post_pair | Исходники; live NOT RUN |
| 6 | Выход из сессии через scoped token hash и единый access lock, без прямого DELETE | Исходники; live NOT RUN |
| 7 | Максимум 10 действующих сессий при подтверждённом входе; завершение старых и аудит | Исходники; live NOT RUN |
| 8 | Очистка истёкших сессий и auth buckets через ограниченную процедуру, отзыв прямого DELETE | Исходники; live NOT RUN |
| 9 | Изоляция DDL credentials в одноразовом сервисе migrate, долгоживущий app получает только runtime URL | YAML static PASS; Docker NOT RUN |
| 10 | Startup gate по версии, успешности и контрольным суммам всех миграций | Исходники; live NOT RUN |
| 11 | Обработка SIGTERM, graceful HTTP drain и stop grace period | Исходники; live NOT RUN |
| 12 | Серверный request ID и корреляция 5xx без логирования URL/данных запросов | Исходники; live NOT RUN |
| 13 | Устойчивое расписание пяти существующих DB jobs с атомарным claim/completion и восстановлением после rollback | Исходники; live NOT RUN |
| 14 | Повтор jobs с exponential backoff, dead-letter запись и 15-минутный cooldown, без потери периодической задачи | Исходники; live NOT RUN |
| 15 | История job runs, SQLSTATE без секретов, retention 14 дней | Исходники; live NOT RUN |
| 16 | Telegram Owner Console: read-only диагностика схемы и jobs/outbox; прежний numeric allowlist/private chat | Исходники; Telegram NOT RUN |
| 17 | Личная история с курсором `(journal_id,account_id)`, строгим ownership, устойчивым порядком и пределом страницы | UI fixture PASS; live NOT RUN |
| 18 | Фильтры периода, счёта, валюты, направления и типа события для истории/отчётов | UI fixture PASS; live NOT RUN |
| 19 | Сводка зачислений, списаний, net и количества проводок отдельно для каждой валюты, exact numeric strings | UI fixture PASS; live NOT RUN |
| 20 | Группировка движения по типам проводок | UI fixture PASS; live NOT RUN |
| 21 | Календарная группировка по дням UTC на основании проводок | UI fixture PASS; live NOT RUN |
| 22 | CSV по тем же фильтрам с отказом при превышении 1000 записей, безопасное экранирование и маркировка | UI fixture PASS; live NOT RUN |
| 23 | Экран аналитики в веб-банке: загрузка, ошибки, сброс при logout, защита от stale responses, две темы и адаптивность | Browser fixture PASS |
| 24 | Автоматический изолированный runner: случайный Compose project, новая БД для каждого smoke, отдельные secrets, restart, отсутствие silent skips, ledger reconciliation | Исходники; Docker NOT RUN |
| 25 | Дополнительные SQL-сверки грантов, переводов и связанных проводок/outbox; негативные тесты grants, отчётов и scheduler | Исходники; live NOT RUN |

## Денежная модель

0021 не меняет тарифы и не создаёт новую эмиссию. `core_register` использует прежний фонд, тариф, `post_pair` и единственный грант. `core_transfer` использует прежние две проводки VLR, старый idempotency key, без комиссии, существующий контракт HTTP. Повторы с иным payload отвергаются; повтор после отзыва сессии требует нового входа. Миграция 0022 исполняет только ранее существующие процедуры истечения платежей, вкладов, рабочих контрактов, защиты покупок и очистки. Внутренние таблицы scheduler не являются денежными счетами. Все операции требуют живого тестирования.

## Scheduler

`maintenance_run_due()` выбирает одну due строку через `FOR UPDATE SKIP LOCKED`. Эффект существующей процедуры и запись об исполнении находятся в одном DB transaction. Сбой соединения/процесса откатывает эффект и освобождает lock, задача остаётся due. Ошибка бизнес-функции в subtransaction откатывает её изменения; SQLSTATE сохраняется без сообщения/секретов. Deferred constraints принудительно проверяются перед записью результата. 5-я последовательная ошибка создаёт dead-letter запись и паузу 15 минут; после паузы периодическая задача снова доступна, а не теряется. Последующие успехи сбрасывают счётчик. История хранится 14 дней. Таймауты/отмена запроса или ошибки на внешнем commit могут откатить весь результат (задача останется due, но audit записи не будет). Тесты `tests/maintenance_smoke.py` проверяют нормальный claim, повтор, инъекцию ошибки, backoff и grants только на disposable БД. Настоящие crash/concurrency тесты и длительная нагрузка остаются открытыми.

Это не универсальная очередь внешней доставки: outbox всё ещё только накопление событий. Не реализованы lease/ack внешнего worker, dedupe внешнего получателя, webhooks, e-mail/push/Telegram delivery. Нет команд произвольного управления или изменения остатков. Owner Console только read-only: `/owner`, `/owner_status`, `/owner_schema`, `/owner_jobs`.

## Отчёты

Три маршрута `/api/v1/reports/history`, `/summary`, `/export` (полный путь `/api/v1/reports/summary` и т. д.), bearer session. Параметры `days=1..366` (30 по умолчанию), `account=UUID` (свой), `currency=SIM:XXX`, `direction=in|out`, `event=<event_type>`. History: `limit=1..100` (25), `cursor=<next_cursor>`. Summary и export не принимают cursor. Отчётный период rolling; день группируется UTC; summary и history — отдельные снимки, не атомарная многоответная выписка. Пагинация не фиксирует верхнюю границу периода на весь сеанс, но сортировка `(created_at,journal_id,account_id)` исключает повтор ранее возвращённых строк при обычных новых записях. Не отображает бизнес-счета, не делает переоценку, не является расчётом дохода/прибыли или налоговой декларацией; резервы, гранты, внутренние перемещения включены. Суммы в minor strings, арифметика BigInt/PG numeric. При более 1000 строк export возвращает `409 report_too_large` вместо усечения. Старые маршруты `/history` и `/history/export` сохранены.

## Запуск проверки

```sh
python3 scripts/static-check.py
python3 tests/ui_static.py
python3 tests/devices_ui.py
python3 scripts/live-check.py --confirm-disposable
# или только новая проверка
python3 scripts/live-check.py --confirm-disposable --test reports_smoke.py --test maintenance_smoke.py
```

Runner создаёт временную копию без `.env`, отдельный случайный проект и disposable volume на каждый тест; использует случайный loopback порт и build image. Сценарий products запускается с reduced tariff только в его отдельной БД. Удаляется только созданный проект. Нужен локальный Docker Compose v2; реальный запуск не проверен. Не передавать владельцу/публиковать реальные secrets. Проверка production запрещена до закрытия P0. Для существующего volume остановить старый app, сделать backup и проверить restore, затем запустить migrate и новый app на изолированной копии. Старый app после 0021 не совместим с новыми grants. Нельзя откатывать только бинарник; rollback требует протестированной БД/совместимого forward fix.

## Следующее

Первым делом: реальный Rust toolchain, root/mobile Cargo.lock, `cargo fmt/clippy/test`, исправление ошибок прежних и новых исходников, чистая PostgreSQL 17 и upgrade v0.15→0.16, тесты роли/runtime, Docker/Coolify, crash/restart/concurrency. Далее полноценный durable outbox, доверенный proxy/IP rate limit, step-up/TOTP, Telegram Mini App, новые валютные зоны и ЦБ, QR/payment links, бюджеты и пользовательские категории, расширение mobile и финансовых продуктов. Полный backlog и все 42 раздела сохранены в `TODO.md`/`docs/SPECIFICATION.md`.
