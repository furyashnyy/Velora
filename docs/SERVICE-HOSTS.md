# Домены Velora, Velora Pay и касс

Сервисы могут работать на одном домене. Для разделения укажите разные HTTPS-имена в настройках того же приложения Coolify, настройте DNS и добавьте имена в `ALLOWED_HOSTS`. TLS завершается на прокси, а заголовок `Host` должен содержать публичное имя. Не открывайте порт приложения напрямую. Все сервисы используют общую SQLite на одном постоянном томе.

Пример (замените имена на свои):

```dotenv
ALLOWED_HOSTS=velora.example.org,bank.example.org,pay.example.org,merchant.example.org,terminal.example.org,developers.example.org
LANDING_HOST=velora.example.org
BANK_HOST=bank.example.org
PAY_HOST=pay.example.org
MERCHANT_HOST=merchant.example.org
TERMINAL_HOST=terminal.example.org
DEVELOPERS_HOST=developers.example.org
```

| Сервис | На отдельном домене | На общем домене |
| --- | --- | --- |
| Банк и Telegram Mini App | `/`, `/bank`, `/mini` | `/bank`, `/mini` |
| Velora Pay | `/`, `/{id}`, `/test`, `/test/{id}` | `/pay`, `/pay/{id}`, `/pay/test`, `/pay/test/{id}` |
| Кабинет продавца | `/` | `/merchant` |
| Веб-касса | `/` | `/terminal` |
| Документация разработчиков | `/`, `/api-specification.json` | `/developers`, `/developers/api-specification.json` |

Каждая переменная сервиса необязательна. Сервис без выделенного домена доступен по прежнему пути на домене банка или общем домене. При переходе по прежней ссылке браузер открывает канонический адрес. При смене домена параметры запроса отбрасываются, в пределах одного домена они сохраняются. На выделенном домене Developers прежние пути к обоим JSON-файлам спецификации также возвращают JSON напрямую.

API использует прежние пути `/api/v1/…`. При создании счёта используйте `checkout_url`, когда сервер вернул его, либо откройте `checkout_path` на доверенном публичном origin. Сервер сохраняет прежний формат `checkout_path` для совместимости с установленными интеграциями. Идентификатор счёта и формат QR Fast Pay сохраняются.

Сессии браузера ограничены доменом. Кабинет продавца может запросить отдельный вход; Cookie общего родительского домена не нужен. URL Telegram Mini App и OIDC по-прежнему относятся к домену банка. Velora работает только с виртуальными средствами; реальные карты и ключи в тестовые формы не вводите.

Проверка конфигурации без вывода секретов:

```bash
python3 scripts/deploy-preflight.py --env .env
```
