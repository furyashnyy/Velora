# Velora в Coolify

Velora — симулятор. Для этого деплоя используется один Docker Compose сервис `app` и одна локальная SQLite. Реальные карты и деньги не используются.

## Нужно ли добавлять домены?

**Нет, для текущего лендинга, веб-банка и Telegram Mini App двух доменов достаточно.** На скриншоте оба уже направлены на `app:8080`. `DNS status: Not checked` означает, что Coolify не показал результат проверки, а не что DNS сломан.

| Домен | Назначение | Переменная |
| --- | --- | --- |
| `https://isntbank.arnos.dev` | Публичный лендинг `/` | `LANDING_HOST` |
| `https://itsisntbank.arnos.dev` | Банк `/bank`, Telegram Mini App `/mini` | `BANK_HOST` |

Если не нужна отдельная маршрутизация, открывайте оплату `/pay/test`, кабинет `/merchant`, кассу `/terminal` и документацию `/developers` на домене банка. Они работают без дополнительных доменов.

**Добавляйте только те поддомены, которые хотите выделить:**

| Пример нового домена | Что разместится | Переменная |
| --- | --- | --- |
| `pay.arnos.dev` | Оплата счёта `/pay/{id}`, песочница `/pay/test` | `PAY_HOST` |
| `merchant.arnos.dev` | Кабинет продавца `/merchant` | `MERCHANT_HOST` |
| `terminal.arnos.dev` | Веб-касса `/terminal`, API кассы | `TERMINAL_HOST` |
| `developers.arnos.dev` | Документация `/developers`, OpenAPI | `DEVELOPERS_HOST` |

Можно начать только с **`pay.arnos.dev`**. Если важно, чтобы продавцы входили в отдельный кабинет с отдельным адресом, добавьте ещё `merchant.arnos.dev`. Названия условные: отдельные домены задаются настройкой, а не кодом. Каждый должен иметь уникальное имя и входить в `ALLOWED_HOSTS`. Новый контейнер, том, порт и домен для бота не нужны.

## Настройка в Coolify

1. **Оставьте текущее приложение.** Для установки с нуля: Git-репозиторий `furyashnyy/Velora`, ветка `main`, тип сборки **Docker Compose**, файл `/compose.yaml` из корня репозитория. `compose.local.yaml` нужен только для локального запуска. Не заменяйте стандартную команду запуска и не добавляйте `--init`: образ сам подготовит новый пустой том и не станет пересоздавать пропавшую базу в используемом томе.
2. **DNS.** Для подключаемых имён добавьте `A` на публичный IPv4 сервера с ресурсом Coolify либо `CNAME` на уже настроенное имя того же сервера. `AAAA` нужен только при рабочем IPv6. До прокси должны доходить TCP 80/443.
3. **Domains → Add Domain.** Для каждого имени выберите сервис `app`, протокол HTTPS, внутренний порт `8080`, без ограничения по пути. Оставьте перенаправление HTTP → HTTPS и не включайте перенаправление между доменами. Порт 8080 нужен прокси внутри Docker: не публикуйте его наружу и не добавляйте `:8080` в публичные URL. Сертификат для входящего HTTPS выдаёт прокси Coolify.
4. **Environment Variables.** Измените только нужные ключи. Для двух доменов конфигурация такая; путь к базе ниже — значение по умолчанию, не заменяйте уже рабочий путь:

   ```dotenv
   APP_ENV=development
   SQLITE_PATH=/var/lib/velora/velora.sqlite3
   ALLOWED_HOSTS=isntbank.arnos.dev,itsisntbank.arnos.dev
   LANDING_HOST=isntbank.arnos.dev
   BANK_HOST=itsisntbank.arnos.dev
   ```

   Для всех четырёх дополнительных доменов **замените** значение `ALLOWED_HOSTS` и **добавьте** переменные ниже. При частичном подключении перечислите только реальные имена, а неиспользуемые переменные оставьте пустыми.

   ```dotenv
   ALLOWED_HOSTS=isntbank.arnos.dev,itsisntbank.arnos.dev,pay.arnos.dev,merchant.arnos.dev,terminal.arnos.dev,developers.arnos.dev
   PAY_HOST=pay.arnos.dev
   MERCHANT_HOST=merchant.arnos.dev
   TERMINAL_HOST=terminal.arnos.dev
   DEVELOPERS_HOST=developers.arnos.dev
   ```

   В `*_HOST` и `ALLOWED_HOSTS` указывайте только имена, без `https://`, путей и публичного порта. `APP_ENV=production` текущий сервер не поддерживает. Не добавляйте настройки PostgreSQL из старой инструкции. Остальные параметры: [`.env.example`](../.env.example). Секреты и рабочий `.env` не коммитьте.
5. **Telegram.** Если бот настроен, оставьте `TELEGRAM_MINI_ORIGIN=https://itsisntbank.arnos.dev` **без** `/mini`. Для кнопки меню в BotFather URL, наоборот, полный: `https://itsisntbank.arnos.dev/mini`. Для Fast Pay нужны токен бота и `VELORA_MINI_FULL_BANK=true`. Если уже настроен OIDC, callback остаётся `https://itsisntbank.arnos.dev/auth/telegram/callback`. Не запускайте две копии с одним токеном; бот использует polling, отдельный webhook не нужен.
6. **Хранилище и обновление.** Сохраните тот же том `sqlite_data` с точкой монтирования `/var/lib/velora` и тот же `SQLITE_PATH`. Не удаляйте ресурс или том ради добавления доменов. Перед обновлением сделайте копию рабочей базы. После проверки конфигурации выполните **Redeploy** и откройте логи приложения.

## Резервная копия перед обновлением

Для уже запущенного экземпляра на VPS используйте скрипт из этого репозитория. Выберите **текущий контейнер Velora** по списку `docker ps`; ничего не удаляйте и не изменяйте права существующего тома. Пример для стандартного имени файла (если ваш `SQLITE_PATH` другой, подставьте его имя вместо `velora.sqlite3`):

```sh
container='ID_ТЕКУЩЕГО_КОНТЕЙНЕРА_VELORA'
volume_source="$(sudo docker inspect -f '{{range .Mounts}}{{if eq .Destination "/var/lib/velora"}}{{.Source}}{{end}}{{end}}' "$container")"
if [ -n "$volume_source" ] && sudo test -f "$volume_source/velora.sqlite3"; then
  sudo install -d -m 700 /var/backups/velora
  sudo python3 scripts/sqlite-backup.py \
    "$volume_source/velora.sqlite3" \
    "/var/backups/velora/velora-$(date -u +%Y%m%dT%H%M%SZ).sqlite3"
else
  printf '%s\n' 'Не найден файл существующей БД; сначала проверьте том и SQLITE_PATH.' >&2
fi
```

Скрипт делает согласованный снимок, проверяет целостность и не перезаписывает существующий файл. Не копируйте только активный основной SQLite-файл обычным `cp`: недавние записи могут быть в WAL. Если обновляетесь с версии до миграции 0034, она назначит существующим картам новые виртуальные номера. Защищённо сохраните копию БД, текущий образ/коммит и прежний MFA-ключ. Откат приложения **не откатывает схему БД**; не направляйте старый образ на уже мигрированный файл наугад.

## Проверка после Redeploy

При наличии приватной локальной копии настроек можно выполнить `python3 scripts/deploy-preflight.py --env .env`: команда проверяет формат и связность переменных, не печатает значения, но не проверяет DNS, TLS или работу Telegram.

```sh
curl -fsS -o /dev/null -w 'Лендинг: %{http_code}\n' https://isntbank.arnos.dev/
curl -fsS -o /dev/null -w 'CSS лендинга: %{http_code} %{content_type}\n' https://isntbank.arnos.dev/assets/landing.css
curl -fsS -o /dev/null -w 'Банк: %{http_code}\n' https://itsisntbank.arnos.dev/bank
curl -fsS -o /dev/null -w 'База: %{http_code}\n' https://itsisntbank.arnos.dev/healthz
```

- В браузере откройте лендинг, нажмите вход и проверьте адрес банка. Для нового поддомена проверьте его сертификат, `/healthz` и целевую страницу. Старые GET-ссылки на сервисную страницу переадресуются на новый домен **без query-параметров**, а API автоматически не переадресуется. Для интеграции задайте новую точку входа явно и используйте возвращённый `checkout_url`, если он предоставлен.
- Если появился **421**, проверьте публичный `Host`, `ALLOWED_HOSTS` и настройку домена в Coolify. Если **502/503**, проверьте порт, состояние контейнера, его логи и доступность SQLite. Если ошибка сертификата, сначала сверяйте DNS и доступность 80/443.
- Для сквозной проверки Fast Pay создайте **тестовый** счёт: откройте QR на другом экране, в личном чате с ботом отправьте `/pay`, отсканируйте с телефона и подтвердите резерв. В кабинете продавца проверьте списание резерва. У отдельного кабинета продавца может потребоваться свой вход: браузерные сессии между доменами не передаются.

[Домены Coolify](https://coolify.io/docs/core/networking/domains) · [Compose в Coolify](https://coolify.io/docs/applications/builds/docker-compose) · [Постоянное хранилище Coolify](https://coolify.io/docs/applications/configuration/persistent-storage) · [Домены Velora](SERVICE-HOSTS.md) · [Velora Pay](PAY-CHECKOUT.md)
