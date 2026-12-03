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

| Сервис | Страница |
| --- | --- |
| Банк и Telegram Mini App | `/bank`, `/mini` на домене банка |
| Оплата и песочница | `/pay/{id}`, `/pay/test` |
| Кабинет продавца | `/merchant` |
| Веб-касса | `/terminal` |
| Документация разработчиков | `/developers`, `/developers/api-specification.json` |

Переменные сервисов необязательны. Если переменная заполнена, старые ссылки на страницы переадресуются на нужный домен без переноса параметров запроса. API не переадресуется: серверным интеграциям указывайте домен сервиса явно. При подключении кассы используйте `checkout_url` из ответа, если он задан; иначе соберите URL из публичного origin и `checkout_path`.

Сессии браузера ограничены доменом. Кабинет продавца может запросить отдельный вход; Cookie общего родительского домена не нужен. URL Telegram Mini App и OIDC по-прежнему относятся к домену банка. Velora работает только с виртуальными средствами; реальные карты и ключи в тестовые формы не вводите.

Проверка конфигурации без вывода секретов:

```bash
python3 scripts/deploy-preflight.py --env .env
```
