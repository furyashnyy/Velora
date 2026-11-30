> SQLite candidate 8: Current candidate default is SQLite; use QUICKSTART.md and DEPLOYMENT_ARNOS.md in a private environment. PostgreSQL instructions below are historical, not default Compose.

# Coolify (только закрытая тестовая среда)

1. Создать Docker Compose ресурс из одного приватного репозитория. Compose file: `compose.yaml`.
2. Сгенерировать два независимых hex-пароля длиной минимум 32 символа. Задать POSTGRES_DB, POSTGRES_USER, POSTGRES_PASSWORD, RUNTIME_DB_PASSWORD, APP_ENV=production. Использовать secrets Coolify, не коммитить .env.
3. ALLOWED_HOSTS: `example.test,bank.example.test` (заменить своими доменами). LANDING_HOST и BANK_HOST — соответствующие два хоста. Если оба пустые, сайт и банк доступны на `/` и `/bank` одного хоста. Приложение использует HTTPS ссылки между двумя настроенными хостами.
4. Назначить оба домена сервису `app`, порт 8080 через интерфейс Coolify. DNS указывает на сервер. Traefik маршрутизирует и выдаёт TLS; второй reverse proxy отсутствует. Не публиковать 5432 или 8080. Проверить, что Coolify подключил app к сети прокси, а postgres остался только в `database`.
5. Проверить `/healthz`, вход, переводы, отказ неизвестному Host; выполнить тесты на изолированной копии. Пока не запускать публично: не пройдены Rust build, DB smoke, security audit, восстановление backup.

Init script для роли velora_runtime выполняется только при создании пустого volume. Существующую БД нельзя бездумно удалять; если роли нет, создать её под DBA по аналогии с infrastructure/postgres/01-runtime.sh и проверить права. Ротация паролей PostgreSQL требует ALTER ROLE, изменение env само по себе её не выполняет. Внешний доступ к приложению должен использовать TLS на Traefik. Приложение не читает forwarded-заголовки, не использует cookies; API same-origin. Обратный прокси должен передавать исходный Host. Точные настройки Coolify не проверялись на сервере.


## Изменение v0.16.0 (0021–0022)

Compose содержит `migrate` — одноразовый setup job из того же образа, только во внутренней сети database. Он выполняет `velora-server --migrate-only` и завершается; долгоживущий `app` зависит от `service_completed_successfully`, не получает `MIGRATION_DATABASE_URL`, проверяет SQLx schema checksums. Единственный HTTP/Telegram/job-сервис — app. В Coolify назначать домены только app. Проверить, поддерживает ли конкретная версия Coolify dependency on completed service; если нет, на закрытой тестовой копии явно остановить app, выполнить `docker compose run --rm migrate`, затем запустить app после проверки. Для обновления старой БД сначала backup/restore test, остановить v0.15 app (после revoke grants старый бинарник несовместим), применить миграции и проверить логи. Не менять старые SQLx checksums, не выполнять down -v над рабочей БД. Docker/Coolify не запускались в текущей среде.

## v0.19 — опциональный Mini App

После P0 и 0025: `TELEGRAM_MINI_ORIGIN` — HTTPS origin своего банковского домена из ALLOWED_HOSTS, совпадает с BANK_HOST при двух хостах. Оставить пустым для отключения. Bot token только в app, `/app` запускает `/mini`. Traefik обеспечивает HTTPS; новых портов/прокси нет. Не разрешать внешний SDK на других страницах. Telegram embed и реальный Docker не проверены.


## v0.20: ключ MFA (preview)

`VELORA_MFA_KEY` — закрытая переменная app, 64 hex символа. Для существующего тестового deployment сгенерировать один раз, хранить отдельно от БД, сохранять неизменной при redeploy; не передавать миграционному контейнеру. Пустое значение выключает новое enrollment, но не обход защиты существующих аккаунтов. Потеря ключа блокирует защищённые входы; восстановление исходного ключа обязательно. Не активировать публично до live tests. См. [MFA_V020.md](MFA_V020.md).
