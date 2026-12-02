# Velora Finance — SQLite candidate 9

**Виртуальные деньги. Только закрытая тестовая среда.** Основной сборочный контур теперь SQLite, но компиляция Rust и сквозной паритет не проверены. Не подключать публичные домены и реальные пользовательские данные до прохождения QA. Если существует PostgreSQL deployment, сохраните его БД и конфигурацию отдельно. Не удаляйте старый volume.

## Docker / Linux

В папке проекта:

```sh
python3 scripts/init-env.py
python3 scripts/deploy-preflight.py
docker compose build
docker compose -f compose.yaml -f compose.local.yaml up -d
docker compose logs -f app
```

Сайт: `http://localhost:8080/`, банк: `/bank`. Docker автоматически вызывает `--init` только при первом запуске на новом пустом томе. Повторный запуск сохраняет данные; если файл БД пропал из использованного тома, запуск прекращается. Для Coolify достаточно Deploy/Redeploy из `main` без ручной команды `--init`. Не задавайте Custom Start Command и не удаляйте volume. При запуске бинарника вне Docker `--init` по-прежнему выполняется явно один раз. `docker compose down` сохраняет volume, `down -v` уничтожает его — не использовать с нужными данными. Для локального теста порт привязан только к loopback. Нужен локальный файловый volume, один экземпляр backend, не NFS.

Домены оплаты, кабинета продавца, кассы и документации: [настройка отдельных доменов](docs/SERVICE-HOSTS.md).

## Rust без Docker / Hydrodactyl

```sh
cargo generate-lockfile
cargo test --workspace --locked -j 1
cargo build --locked -j 1 -p velora-server -p velora-terminal
python3 scripts/live-check.py --confirm-disposable --test smoke.py
```

Для panel: `python3 scripts/panel-check.py build`, затем `python3 scripts/panel-check.py live --confirm-disposable`. SQLite не требует отдельного PostgreSQL процесса. Нужны Cargo, Rust, linker, Python. Лимиты panel 1 CPU / 2 GiB RAM / 5 GiB диск остаются жёсткими настройками платформы; скрипт контролирует диск дополнительно. Готовых бинарников в архиве нет.

## Telegram и домены

`python3 scripts/init-env.py --domain arnos.dev --bank-host bank.arnos.dev --telegram` генерирует приватный файл и спрашивает новый токен. Укажите `--owner-ids` только с подтверждёнными числовыми ID. Это **не разрешение на публичный запуск**. Для живого теста отдельного бота: `python3 scripts/panel-check.py bot --confirm-disposable --seconds 120` с токеном в секретном окружении. Не запускайте две копии polling одного бота. Реальный тест ещё не выполнен.

## Проверки и данные

`python3 scripts/sqlite-check.py` — SQL/Python и Rust workspace. `--sql-only` явно не проверяет Rust. `python3 scripts/live-check.py --confirm-disposable --require-all` включает все 22 сценария без прежних пропусков PostgreSQL fixtures; требует предварительно собранный SQLite-бинарник. Реальный HTTP-прогон ещё не выполнен. `python3 scripts/sqlite-cutover-check.py` проверяет только статические индикаторы зависимости, не функциональный паритет. `python3 scripts/check-ledger.py /путь/к/velora.sqlite3` — read-only проверка целостности и проводок. `python3 scripts/sqlite-backup.py --help` — приватный backup. `scripts/sqlite-reconcile.py` сверяет идентификаторы/остатки/проводки с read-only снимком, но не является импортёром. Существующую PostgreSQL БД не подключать к этому кандидату.

Исторические команды PostgreSQL: [отдельная инструкция](docs/QUICKSTART_POSTGRES_LEGACY.md). Для rollback используйте отдельно сохранённый прежний релиз, а не новый SQLite volume. Полный список блокеров: [SQLITE_PORT.md](docs/SQLITE_PORT.md).
