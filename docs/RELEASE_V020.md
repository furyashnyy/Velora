# v0.20.0 — MFA и сборочные gates

База — полный архив v0.19.0. Миграции 0001–0025 и первичное ТЗ не редактировались. Денежная модель неизменна. Весь существующий backlog и функции сохранены. **Не production.**

## Реестр содержательных изменений

| # | Изменение | Уровень |
|---|---|---|
| 1 | Шифрование TOTP seed AES-256-GCM с контекстом user/factor UUID | Source, unit NOT RUN |
| 2 | Генерация случайного Base32 seed и otpauth URI | Source |
| 3 | Enrollment только после проверки текущего пароля | Source/UI fixture |
| 4 | Pending привязан к конкретной сессии и имеет TTL 10 мин | Source |
| 5 | Отмена/замена незавершённой настройки и очистка при отзыве сессии | Source/UI fixture |
| 6 | Подтверждение TOTP, RFC 6238, шаг 30 сек, окно ±1 | Source, vectors NOT RUN |
| 7 | Атомарный monotonic anti-replay и CAS поколения | SQL source |
| 8 | Генерация 8 одноразовых recovery codes с digest-only хранением | Source/UI fixture |
| 9 | Атомарное потребление recovery code при входе/step-up | SQL source |
| 10 | Замена recovery-кодов с отзывом старых | Source/UI fixture |
| 11 | Отключение MFA с паролем и вторым фактором | Source/UI fixture |
| 12 | Принудительный отзыв всех банковских сессий при изменении MFA | SQL source/UI fixture |
| 13 | Отзыв developer keys и Mini consent при изменении MFA | SQL source |
| 14 | MFA login gate без поломки password-only аккаунтов | Source/UI fixture |
| 15 | Step-up при смене пароля; MFA сохраняется | Source |
| 16 | Step-up при выпуске developer key | Source/UI fixture |
| 17 | Step-up при включении Mini App | Source |
| 18 | Приватный статус, число резервных кодов и аудит MFA с 30-дневным хранением | Source/UI fixture |
| 19 | Отзыв legacy SQL grants и запрет прямых MFA table operations | SQL source |
| 20 | Actor rate limits для enrollment/confirm/change/status/cancel | Source |
| 21 | Мобильный Tauri login с кодом и очисткой полей | Source/UI fixture |
| 22 | Независимые build gates с честным FAIL/NOT RUN, lockfile generation opt-in | Script executed, server NOT RUN |
| 23 | Live HTTP/ACL/concurrency regression test с отдельным disposable key, Ledger checks | Test source NOT RUN |

## Ограничения / решения

- Не вводились новые финансовые проводки, QR-платежи, новые валюты, совместные счета и другие P1 money functions. Приоритет — P0 auth и сборка.
- `VELORA_MFA_KEY` обязателен для MFA, хранится отдельно от БД. Нельзя менять без миграции ключей; automatic key rotation и secure recovery policy отсутствуют. При потере ключа fail closed, даже с recovery code. Ручной ввод секрета, QR provisioning ещё не сделан. Native только вход, не настройки.
- TOTP не защищает уже скомпрометированный runtime; SQL принимает verified proof от доверенного Rust. Step-up не применяется ко всем платежам, POS или Telegram bot. Старые защищённые клиенты без поля code должны обновиться.
- Все seven browser suites PASS (fixtures), статические проверки PASS; Rust/Cargo/PostgreSQL/Docker/Tauri native отсутствуют, actual server/unit/SQL NOT RUN. Cargo.lock не изготовлен вручную. См. `VALIDATION.md`, `MFA_V020.md`, `PROJECT_STATUS_RU.md`.
