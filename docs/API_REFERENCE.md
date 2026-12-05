# API v1 — доступные маршруты

JSON, same-origin, Authorization: Bearer TOKEN. Суммы в minor units строками, `SIM:VLR` имеет 2 знака. Ошибки JSON `{"error":"..."}` для доменных ошибок; malformed JSON может вернуть стандартный ответ Axum (стабилизация контракта в TODO).

| Метод | Путь | Авторизация | Назначение |
|---|---|---|---|
| GET | /healthz | нет | готовность DB |
| GET | /api/v1/catalog | нет | валюты/учреждения |
| POST | /api/v1/auth/register | нет | username/password + optional code (required for MFA), сессия и грант |
| POST | /api/v1/auth/login | нет | username/password, сессия |
| POST | /api/v1/auth/logout | bearer | отозвать токен |
| GET | /api/v1/me | bearer | username и собственные счета |
| GET | /api/v1/history | bearer | последние 100 проводок клиента |
| POST | /api/v1/transfers/quote | bearer | `from_id`, `card_number` (только синтетическая 17-значная Velora), `amount_minor`; предлагает варианты банка с временными `quote_id` |
| POST | /api/v1/transfers | bearer | `quote_id`, обязательный `Idempotency-Key` UUID; повтор с тем же ключом и котировкой возвращает тот же результат |
| POST | /api/v1/settlements | bearer | `from_id`, `to_id`, `amount_minor`, обязательный `Idempotency-Key` UUID; только между собственными VLR-счетами |

Пример перевода (подставить идентификаторы двух своих тестовых аккаунтов, значения не реальные):
```json
{"from_id":"00000000-0000-4000-8000-000000000101","to_id":"00000000-0000-4000-8000-000000000102","amount_minor":"1000"}
```
Отправитель авторизуется по токену. Повтор с тем же ключом и идентичной нормализованной суммой возвращает исходный ID, с другой суммой — 409. Успех возвращается после commit. Сессия не сохраняется в браузерном хранилище; новый вход после перезагрузки. В первой версии нет отдельного preflight запроса получателя, публичного поиска счетов, пагинации, OpenAPI генерации и SSE/WS. Не используйте этот API для реальных денег.

## v0.2.0 — учреждение компании

Все три endpoint требуют Bearer token. `GET /api/v1/companies/quote` возвращает `currency`, `version`, `fee_minor`, `capital_minor`, `total_minor`. Все суммы — строки целых минимальных единиц. Версия тарифа должна повышаться при изменении его цены. Полноценный quote TTL ещё не реализован.

`POST /api/v1/companies` принимает `{"name":"Luma Studio","tariff_version":1}` с UUID в `Idempotency-Key`. Ответ: `{"id":"<uuid>","status":"active","replayed":false}`. Повтор с тем же payload возвращает прежний ID. Ошибки: 400 invalid_company_name/idempotency_key_required, 409 insufficient_funds/tariff_changed/company_name_taken/idempotency_conflict. Списание и учреждение атомарны в одной SQL-функции.

`GET /api/v1/companies` возвращает `items` с ID, названием, сбором, капиталом, текущим балансом капитала, валютой, датой и статусом только компаний текущего пользователя. С версии 0.3.0 капитал доступен для контролируемых операций владельца; расширенные роли ещё не реализованы.

## v0.3.0 — карты, бизнес и банковские заявки

Все маршруты, кроме публичного GET /licenses, требуют bearer. Пути ниже относительно `/api/v1`.

| Метод | Путь | Назначение |
|---|---|---|
| GET | /cards | Только собственные карты, включая закрытые |
| POST | /cards | `{ "design": "azure" }`, UUID Idempotency-Key. Дизайны azure, midnight, lilac. |
| POST | /cards/{id}/status | `{ "status": "frozen", "version": 1 }`. optimistic version, только собственная карта; closed необратим. |
| GET | /companies/{id}/movements | Последние 100 взносов/выплат собственной компании |
| POST | /companies/{id}/movements | direction, counterparty (UUID личного счёта), amount_minor (строка); UUID Idempotency-Key |
| GET | /licenses | Реестр начальных лицензий |
| GET | /bank-applications/quote | version, currency, fee_minor, capital_minor, collateral_minor, total_minor |
| GET | /bank-applications | Только собственные заявки |
| POST | /bank-applications | name, tariff_version; UUID Idempotency-Key |
| POST | /bank-applications/{id}/cancel | Идемпотентная отмена поданной заявки; без body |

Направление `contribution` требует личный счёт самого владельца. `payment` списывает средства компании и зачисляет на существующий VLR deposit. Не поддерживается межбанк, расходование со счетов других компаний, подробная бухгалтерия организации.

Статусы карты active/frozen/closed, ограничение 5 незакрытых карт. Срок действия хранится отдельно, запрещена повторная активация просроченной карты. Идентификатор `SIMCARD-VELORA-<uuid>` не является настоящим PAN. Платежи картой Velora описаны ниже.

Заявка under_review, cancelled, rejected или active; решения регулятора описаны в разделе 0.5.0. Суммы резервов не доступны для переводов и возвращаются при отмене; сбор удерживается. Повтор заявки после отмены возвращает её исходный ID и актуальный статус. Нет TTL котировок и автоматического истечения заявки.

## Velora Pay (0.4.0)

См. [спецификацию новых маршрутов](PAYMENT_NETWORK.md). `/me` теперь возвращает `reserved_minor` для активных платёжных резервов.

## 0.5.0 — Регулятор, прогресс и RTGS

Все методы относительно `/api/v1`. Bearer обязателен, кроме GET `/banks`.

| Метод | Путь | Payload |
|---|---|---|
| GET | `/permissions` | `{regulator: bool}` в ответе |
| GET | `/regulator/applications` | Только игровой регулятор, до 100 заявок |
| POST | `/regulator/applications/{id}/decision` | `{"decision":"approve","reason":"..."}` или `reject` |
| GET | `/banks` | Банк, валюта, резервы, капитал (null для genesis Velora), депозитная лицензия |
| GET | `/progression` | UTC дата, сумма, фонд, claimed |
| POST | `/progression` | Нет тела; один грант в UTC сутки |
| POST | `/accounts` | `{"bank":"bank-<uuid>"}` |
| POST | `/settlements` | `{"from_id":"<uuid>","to_id":"<uuid>","amount_minor":"1000"}`; UUID Idempotency-Key обязателен |

Решения повторяемы только с тем же регулятором, причиной и действием. Открытие счёта идемпотентно по пользователь/банк/валюта. Старый `/transfers` остаётся Velora-only. Все суммы — строки минимальных единиц. См. REGULATION.md.

## 0.6.0 — FX

Полные маршруты, параметры и ограничения: [FX.md](FX.md).

## v0.7.0

См. [новые маршруты и контракты](ECONOMY_V07.md#http).

## v0.8 — денежная политика

См. [MONETARY_V08.md](MONETARY_V08.md) для новых маршрутов и контрактов.

## v0.9: управление банками

`GET /managed-banks`, `GET /managed-banks/{bank}`, `POST /managed-banks/{bank}/{invite|accept|decline|revoke|draft|archive}` (prefix `/api/v1`). Полные тела, права, ошибки: `BANK_MANAGEMENT_V09.md`.

## v0.10.0 — инвестиции, поддержка

Контракты, форматы и ограничения: [INVESTMENTS_SUPPORT_V010.md](INVESTMENTS_SUPPORT_V010.md). Маршруты: `GET /api/v1/investments`, `POST /api/v1/investments/{action}`, `GET /api/v1/support`, `GET /api/v1/support/tickets/{id}`, `POST /api/v1/support/actions/{action}`. Все требуют bearer; мутации требуют UUID `Idempotency-Key`.

## v0.11.0 — уведомления, кешбэк, Telegram

Все перечисленные операции `/api/v1` требуют Bearer session.

| Метод | Путь | Контракт |
|---|---|---|
| GET | `/notifications` | `{unread,items}`; последние 30 дней, до 100 событий, amount_minor string/null |
| POST | `/notifications/read` | `{event_id: string|null}`; null — все текущие, повтор безопасен |
| GET | `/loyalty` | rate_bps, cap и суммы строками, items чеков |
| POST | `/loyalty/{id}/claim` | Без body, receipt UUID; `{amount_minor,replayed}` |
| GET | `/telegram` | enabled, linked_id/pending_id (строки или null), pending |
| POST | `/telegram/begin` | Без body, временная команда /link (5 минут), не хранить/логировать |
| POST | `/telegram/confirm` | `{telegram_id: "123..."}` после подтверждения в боте |
| POST | `/telegram/unlink` | Без body, удаление связи/запроса |

Публичные `/developers` и `/developers/api-specification.json` — HTML и частичная OpenAPI 3.1.0, не полный контракт. Нет API-ключей разработчиков.

## v0.14

`GET /atm`, `POST /atm/movements` (Idempotency-Key UUID), `POST /security/password`, `GET /history/export` (CSV). Все требуют обычной сессии. Схемы и ограничения: [ATM_SECURITY_V014.md](ATM_SECURITY_V014.md).

## v0.15 — extensions

`GET /api/v1/extensions` returns own eligible receipts, policies, company distribution options and incoming/outgoing money requests. Regulator-specific data is included only for members. `POST /api/v1/extensions/{action}` uses ordinary Bearer session, UUID Idempotency-Key, and exact JSON schema; see [EXTENSIONS_V015.md](EXTENSIONS_V015.md) and [OpenAPI](../apps/web/api-specification.json) for all ten operations. No developer/device keys accepted. Amounts are strings in minor units. No real funds.


## v0.16 — personal reports

GET `/api/v1/reports/history`, `/api/v1/reports/summary`, `/api/v1/reports/export`. Session bearer, days 1–366, account (owned UUID), currency `SIM:XXX`, direction `in|out`, event. History: limit 1–100, cursor from response `next_cursor`. Summary: totals/categories/daily, count, credit_minor, debit_minor (positive absolute), net_minor (signed); each grouped by currency, UTC day. Export: CSV marked NOT REAL MONEY, 409 report_too_large above 1000 rows. Unknown filters return 400, foreign account 404, foreign cursor 400. See OpenAPI and RELEASE_V016.md. Server runtime NOT RUN.

## v0.17 — personal planning

Bearer-only: `GET /planning`, `POST /planning/{action}`, `POST /planning/notes`, `GET /planning/categories`, `GET /planning/recipient/{id}`, `GET /planning/export`. Все пути относительны `/api/v1`. Поля, операции, ошибки и ограничения: [RELEASE_V017](RELEASE_V017.md) и `apps/web/api-specification.json`. Денежных mutation в этом модуле нет.


## v0.18 — personal workspace / receipts / request detail

Все четыре маршрута требуют обычной bearer-сессии (не `vdev_`/`vpos_`). Суммы — строки минимальных единиц, как ранее. `GET /api/v1/workspace`: `{simulation:true,templates:[{id,label,recipient,amount_minor,updated_at}],watchlist:[market_id]}`. `POST /api/v1/workspace/{action}`: `template_set` с `reference` (null/нет при создании, UUID при изменении), `label` 1–48 символов, `recipient` UUID известного чужого Velora/VLR-счёта, `amount_minor` в диапазоне 1..1e12; `template_delete` с reference; `watch_add`/`watch_remove` с `market`. Не создаёт Ledger-событий. Лимит 30 шаблонов и 30 пар, уникальное имя; 400 workspace_invalid/recipient_unavailable, 401 unauthorized, 404 workspace_not_found, 409 workspace_limit/template_exists, 429 rate_limited.

`GET /api/v1/receipts/{journal}/{account}`: private posting receipt, `simulation`, `document_type`, `journal_id`, `account_id`, `bank`, `currency`, signed `amount_minor`, `event_type`, `created_at`; 404 при чужом/несуществующем account/journal. Не криптографическая подпись. `GET /api/v1/requests/{id}`: private detail, `simulation`, `id`, `outgoing`, `counterpart`, `amount_minor`, `currency`, `note`, `status`, `expires_at`, `created_at`. Только участники; ссылка на `/bank#request=<id>` не даёт прав, статус expired вычисляется сервером. Оплата/отказ/отмена — только прежние `/extensions` commands. См. OpenAPI и RELEASE_V018.md. Rust/SQL runtime NOT RUN.

## v0.19 — Telegram Mini App

- `GET /api/v1/telegram/mini` — обычный bearer; `configured, linked, enabled, active_sessions, events`.
- `POST /api/v1/telegram/mini` — обычный bearer; `{"action":"enable","password":"..."}` требует текущий пароль, ранее привязанный Telegram и конфигурацию; `{"action":"disable"}` удаляет согласие и сессии, `{"action":"revoke"}` отзывает только сессии.
- `POST /api/v1/mini/exchange` — JSON `{"init_data":"..."}`; сервер проверяет HMAC, TTL и replay; ответ `token` (`vmini_...`), `expires_in:900`, `scope:"mini:read"`. Без обычного bearer.
- `GET /api/v1/mini/view/{view}` — только vmini bearer, `home/history/notifications/cards`; `simulation:true, as_of`, собственные данные.
- `POST /api/v1/mini/logout` — только vmini bearer, отзывает текущую сессию.

Ошибки: unauthorized, mini_disabled, mini_not_linked, mini_not_enabled, mini_replay, mini_invalid, password_incorrect, rate_limited. Никаких денежных действий в Mini App. Контракт не прошёл live verification.


## v0.20 MFA (server source, NOT RUN)

| Метод | Путь | Вход/ответ |
|---|---|---|
| GET | /api/v1/security/mfa | Bearer; enabled/configured/pending, recovery_remaining, enabled_at, events |
| POST | /api/v1/security/mfa/begin | Bearer + password; secret/uri/expires_in=600 |
| POST | /api/v1/security/mfa/confirm | Bearer + шестизначный code; recovery_codes (8), reauthenticate |
| POST | /api/v1/security/mfa/cancel | Bearer; ok |
| POST | /api/v1/security/mfa/change | Bearer + password, code, action=rotate/disable; recovery_codes, reauthenticate |

`POST /auth/login`, `/security/password`, `/developer/keys`, `/telegram/mini` (enable) принимают необязательное `code` (6 цифр или 32 hex) и требуют его при включённой MFA. 403 `mfa_required`/`mfa_invalid`, 409 `mfa_state_changed`, 503 `mfa_unavailable`. Код не является сессией и не может использоваться повторно. Ни seed, ни recovery codes не выдаются из status endpoint; список кодов — только при confirm/rotate. Подробнее [MFA_V020.md](MFA_V020.md).


### Переводы по номеру карты (SQLite)

1. Клиент проверяет номер у `POST /api/v1/transfers/quote`. В ответе номер маскируется до последних четырёх цифр, имя владельца и идентификаторы его счетов не выдаются. Доступны только банки с активной подходящей картой и счётом нужной валюты.
2. Пользователь выбирает банк и подтверждает его вариант. Любой подтверждённый вариант расходует всю группу котировки. Котировка действует пять минут; перевод повторно проверяет владельца, карточные ограничения, лицензии и баланс.
3. Обычная карта закреплена за одним счётом. Параметры выпуска `bank` (по умолчанию Velora) и `multicurrency: true` расширяют выбор: резервируемый коммерческий банк доступен для подходящей VLR-карты, а мультивалютный режим у VLR-карты Velora позволяет получать средства на уже открытые валютные счета Velora без обмена. Режим не меняет счёт списания при оплате картой.
4. Миграция 0034 назначает новые уникальные номера существующим виртуальным картам. Старые отображаемые номера рассчитывались в браузере и не годятся для перевода. Актуальный номер доступен владельцу в реквизитах карты.

### Первый пароль после регистрации в Telegram

`POST /security/step-up` с `{"purpose":"password_set"}` отправляет одноразовый код на привязанную подтверждённую почту. Код действует 10 минут, привязан к текущей сессии и разрешает только установку первого пароля. Затем `POST /security/password/initial/verify` принимает `email_code` и возвращает `{"ok":true,"proof":"…","expires_in":300}`. Этот одноразовый допуск привязан к исходной сессии; не сохраняйте его в постоянном хранилище. `POST /security/password/initial` принимает `proof`, `new_password` и `code` для уже включённой 2FA. Ответ `{"ok":true,"reauthenticate":true}` означает, что старые сессии и ключи отозваны и нужен повторный вход. Подтверждённая почта, привязка и ранее разрешённый вход через Telegram сохраняются. Повторная установка первого пароля недоступна: последующие изменения используют обычную смену или сброс пароля.
