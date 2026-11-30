# Настройка arnos.dev (текущий PostgreSQL backend)

Для чистой установки после прохождения серверных QA:

```sh
python3 scripts/init-env.py --domain arnos.dev
python3 scripts/deploy-preflight.py
```

Для чистой установки с новым Telegram-токеном:

```sh
python3 scripts/init-env.py --domain arnos.dev --telegram
```

Второй вариант сам запросит новый токен без отображения и заполнит `TELEGRAM_MINI_ORIGIN`. Опционально `--owner-ids 123456789` с вашим настоящим числовым Telegram user ID. Это примеры, не настоящий ID. Скрипт никогда не перезаписывает существующий `.env`; при наличии рабочей БД не генерируйте новые пароли и MFA-ключ. Ротация требует отдельной процедуры.

Coolify: подключить Compose из репозитория, для `app` указать `https://arnos.dev`, внутренний порт 8080, передать переменные из приватного `.env` как secrets/env. Traefik обеспечивает HTTPS. `BANK_HOST` и `LANDING_HOST` оставить пустыми (один домен): лендинг `/`, банк `/bank`, Mini App `/mini`, терминал `/terminal`, health `/healthz`. `ALLOWED_HOSTS=arnos.dev`. Если нужны два отдельных домена — оба BANK_HOST и LANDING_HOST должны быть заполнены, различаться и входить в ALLOWED_HOSTS.

- `APP_ENV=production` — режим запуска, не подтверждение готовности к публичной эксплуатации.
- `POSTGRES_DB=velora`, `POSTGRES_USER=velora` — название базы и миграционная роль. `POSTGRES_PASSWORD`, `RUNTIME_DB_PASSWORD` — разные 64-символьные hex секреты, второй нужен ограниченной runtime-роли.
- `VELORA_MFA_KEY` — 32 байта (64 hex), AES-GCM ключ TOTP. Хранить отдельно и резервировать; не менять на каждом деплое.
- `TELEGRAM_BOT_TOKEN` — новый секретный токен; `TELEGRAM_OWNER_IDS` — числовые ID людей, не ID бота. При отсутствии токена оба оставить пустыми. `TELEGRAM_MINI_ORIGIN=https://arnos.dev` только с настроенным токеном; иначе preflight отклоняет конфиг.
- `VELORA_RUST_IMAGE=rust:bookworm` — базовый build-образ, пока не проверенный фактической компиляцией. `VELORA_DB_CONNECTIONS=4`, `VELORA_PASSWORD_SLOTS=1` — небольшой сервер.

Секреты в публичный GitHub не коммитить. Порт 5432 наружу не пробрасывать. До переноса всех SQL-процедур [на SQLite](SQLITE_PORT.md) POSTGRES_* остаются обязательными. Проверки формата .env не подтверждают DNS, HTTPS, Telegram или сборку.

## Вариант с отдельным доменом банка

Для новой установки можно сгенерировать конфиг с заполненными доменами:

```sh
python3 scripts/init-env.py --domain arnos.dev --bank-host bank.arnos.dev --telegram
```

В этом варианте `ALLOWED_HOSTS=arnos.dev,bank.arnos.dev`, `LANDING_HOST=arnos.dev`, `BANK_HOST=bank.arnos.dev`, `TELEGRAM_MINI_ORIGIN=https://bank.arnos.dev`. Оба домена должны быть настроены в DNS и привязаны к app:8080 в Coolify. Токен вставляет владелец, owner ID — настоящий числовой ID пользователя Telegram, не ID бота. Существующий `.env` не перезаписывать. PostgreSQL пока остаётся обязательным для основного сервера; SQLite core не разворачивается отдельно как банк.
