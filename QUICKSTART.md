# Velora Finance — быстрый запуск (0.22.0)

**Только вымышленные деньги. Пока не production.** Сборка и PostgreSQL ещё не проверены живым запуском в среде разработки; сначала выполните проверку на отдельной машине/контейнере. Не используйте рабочую БД для тестов.

## 1. Обычный запуск (Linux / Coolify)

Понадобятся Docker Engine + Compose v2 и Python 3. Откройте распакованную папку `velora-finance`:

```sh
python3 scripts/init-env.py
python3 scripts/deploy-preflight.py
docker compose -f compose.yaml -f compose.local.yaml up --build -d
docker compose logs migrate
docker compose logs -f app
```

Лендинг: `http://127.0.0.1:8080/`, веб-банк: `http://127.0.0.1:8080/bank`. Если приложение не стартует, смотрите логи `migrate` и `app`. Остановка без удаления данных: `docker compose down`.

В Coolify укажите исходный `compose.yaml`, назначьте домен сервису `app` (внутренний порт 8080), заполните переменные из `.env.example` собственными секретами, добавьте домен в `ALLOWED_HOSTS`. Для одного домена оставьте `BANK_HOST` и `LANDING_HOST` пустыми. Traefik Coolify завершает HTTPS; дополнительных прокси нет. Не открывайте порт PostgreSQL. Для Telegram задайте новый `TELEGRAM_BOT_TOKEN` в секретном окружении app. Не коммитьте `.env`. Сохраните `VELORA_MFA_KEY` при обновлении.

## 2. Сборка и проверка в Hydrodactyl (не Docker-in-Docker)

Выделите **отдельный тестовый сервер**, 100% CPU (1 ядро), 2048 МБ RAM и 5000 МБ диска. Образ/egg должен уже содержать Rust/Cargo (edition 2024), C linker, Python 3.11+, CA certificates; для живых тестов — PostgreSQL 17 (`initdb`, `pg_ctl`, `postgres`, `psql` в PATH). Запуск от непривилегированного пользователя. Сценарий ничего не устанавливает и не меняет настройки панели. Не используйте существующий игровой сервер, Docker socket или чужую БД. Архив распакуйте в его файловой системе, например `/home/container/velora-finance`.

Команда запуска egg для первой стадии (замените путь, если распаковали иначе):

```sh
cd /home/container/velora-finance && python3 scripts/panel-check.py build
```

Сборщик генерирует настоящий `Cargo.lock` при отсутствии, затем выполняет `cargo test --workspace --locked -j 1` и `cargo build --workspace --locked -j 1`. Профиль dev без debug info, без incremental, один job, отдельно хранимые registry/target. Проверяются команды `velora-server --version` и `velora-terminal help`. Выходные файлы после успешной сборки находятся в `artifacts/`:

| Файл | Назначение |
|---|---|
| `velora-server` | Linux-сервер: REST API, лендинг, веб-банк, POS, Mini App, бот, миграции и фоновые задачи |
| `velora-terminal` | CLI для тестового POS/device API |
| `Cargo.lock` | Версии зависимостей Rust workspace |
| `build-manifest.json` | Версии инструментов, архитектура, SHA-256 и результат workspace tests |

Это не release-оптимизированные бинарники, не APK/IPA, не Docker-образ. SDK/money crate компилируются и тестируются вместе с сервером. Веб-ресурсы уже встроены в сервер, отдельно собирать JS не требуется. Скачайте `artifacts/` через файловый менеджер панели только после PASS. Не выдавайте старые файлы без нового манифеста за успешную сборку.

Следующий запуск в той же папке (выберите другую команду запуска в панели):

```sh
python3 scripts/panel-check.py live --confirm-disposable
```

Проверяет свежую БД, миграции 0001–0026, повторное применение, запуск с runtime-ролью, перезапуск, основные HTTP-сценарии, конкурентные переводы и сверку Ledger. Для всех имеющихся smoke-тестов (последовательно, новая временная БД на каждый сценарий):

```sh
python3 scripts/panel-check.py live --confirm-disposable --all
```

Можно выбрать только один тест: `--test mfa_smoke.py`, `--test engagement_smoke.py` и др. Успех теста не доказывает upgrade старой рабочей БД. Мягкая остановка при 4 ГиБ занятых в выделенной папке панели (либо проекте вне панели), или свободном месте менее 512 МиБ. **Это не жёсткая квота:** проверка периодическая, место может увеличиваться между замерами; ограничения 1 CPU/2 ГБ/5 ГБ выставляются в самой панели. При нехватке ресурсов остановиться, а не повышать лимиты. Не гарантируется, что Rust/registry поместятся в 5 ГБ. Можно удалить только свою `.panel-work` после остановки всех тестовых процессов и сохранения нужных артефактов; следующий build скачает зависимости заново. Не очищать общий диск или другие серверы. SIGKILL/авария могут оставить временный кластер — сначала убедитесь, что его процессы остановлены.

## 3. Проверка Telegram

Используйте **новый токен отдельного тестового бота**, не токен рабочего бота. Передайте его в секретной переменной окружения `TELEGRAM_BOT_TOKEN` (не в аргументах, startup-строке, Git и логах). Если есть интерактивный терминал, предварительную проверку можно запустить с скрытым вводом:

```sh
python3 scripts/telegram-check.py --prompt
```

Проверяются `getMe` и `getWebhookInfo`; webhook не меняется, очередь обновлений не читается. Для реального long polling после успешного build, с остановленными другими копиями этого тестового бота:

```sh
python3 scripts/panel-check.py bot --confirm-disposable --seconds 120
```

В течение указанного окна отправьте в личный чат `/start`, `/help`, `/balance`, `/notifications`. Временная БД не содержит привязанных реальных аккаунтов: команды баланса должны предложить привязку. Тест проверит доступность HTTP, запуск polling, подтверждение Telegram хотя бы одного ответа и отсутствие известных ошибок worker. Содержимое ответов проверьте вручную. Mini App в этом режиме не включается (нужен настроенный HTTPS origin). По завершении останавливает backend и временную БД; бот не остаётся работать. Если webhook активен или токен неверен, тест прекращается; не удаляет webhook автоматически.

## 4. Другие сборки

Dockerfile создаёт release Linux-образ backend. `apps/mobile/src-tauri` — отдельный workspace: для APK нужен Android SDK/NDK и Tauri Android CLI, для iOS — macOS/Xcode. На выделенном сервере 5 ГБ их не устанавливать. Не включайте `.env`, `.panel-work`, `target`, `artifacts` и ключи в Git. Подробности: `docs/RELEASE_V021.md`, `docs/VALIDATION.md`, `docs/PROJECT_STATUS_RU.md`.

## 5. GitHub и проверка CI (v0.22)

Репозиторий владельца: https://github.com/furyashnyy/Velora. На момент этой итерации он пуст. Если вы получили отдельный `Velora_Finance_0.22.0.git.bundle`, импортируйте его с компьютера, где GitHub доступен (не из папки с другим Git-репозиторием):

```sh
git clone Velora_Finance_0.22.0.git.bundle Velora
cd Velora
git remote set-url origin https://github.com/furyashnyy/Velora.git
git ls-remote --heads origin
# Продолжайте только если последняя команда успешна и не вывела веток.
git push -u origin main
git switch -c feat/v0.22.0-ci --track origin/feat/v0.22.0-ci
git push -u origin feat/v0.22.0-ci
```

В bundle `main` — полный неизменённый архив v0.21.0; новая версия лежит в `feat/v0.22.0-ci`. После первого push и второго push откройте PR из feature в main. Не используйте `--force`. Если репозиторий уже не пуст, не выполняйте импорт вслепую. Проверка целостности архива: из чистой распакованной папки `python3 scripts/source-guard.py verify` (до создания .env и Cargo.lock). Manifest не является подписью и проверяет только байты, не безопасность всего содержимого.

**Workflow ручной.** После попадания `.github/workflows/qa.yml` в default branch откройте Actions → Velora manual QA → Run workflow; можно включить `live` для отдельных Docker/PostgreSQL тестов и `strict` для обязательного rustfmt/Clippy. Не запускается на push или PR. Учитывайте квоту GitHub Actions. Для проверки локальной ветки без GitHub: `python3 scripts/ci-check.py`. Отчёт в `artifacts/ci/report.json`; после успеха там будут два Linux-бинарника, настоящий `Cargo.lock` и `build-manifest.json`. В GitHub скачивайте artifact `velora-linux-…`, а диагностику — `qa-report-…`. GitHub ZIP может снять исполняемые биты: перед запуском на Linux выполните `chmod +x velora-server velora-terminal`.

Проверка артефакта на том же исходном коде: скопируйте его Cargo.lock в корень проекта (если lockfile ещё нет), `python3 scripts/verify-build.py artifacts/ci`. Проверяется точная идентичность исходников, lockfile и обоих файлов; результаты workspace tests не заменяют PostgreSQL/Telegram проверки. `live` в Actions собирает отдельный Docker-образ с тем же lockfile, а не тестирует непосредственно скачанные ELF-файлы. Сборка образа с `rust:bookworm` пока не проверена; можно задать `VELORA_RUST_IMAGE` с проверенным тегом или digest.
