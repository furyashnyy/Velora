# v0.13 — Security, developer access, Telegram owner preview

> Исторический документ. Глобальная панель и команды владельца удалены; см. [ADMIN-REMOVAL.md](ADMIN-REMOVAL.md).

All money is fictional. Existing financial paths and prior migrations are unchanged; new migration 0018 is additive. No external bank integrations.

## Sessions

`GET /api/v1/security/sessions` returns active session IDs, creation and expiration, current marker and last 100 successful login/manual-end events in the last 30 days. Prior active sessions get estimated creation time from their existing one-hour lifetime; historical events are not invented. `POST /api/v1/security/sessions/{id}/revoke` revokes another session owned by the authenticated user; `POST /api/v1/security/sessions/revoke-others` revokes all other active sessions. Ordinary logout terminates the current session. A request already authenticated before revocation may complete; this does not terminate in-flight transactions. Failed login history, device fingerprinting, password change, TOTP and step-up remain open. No IP/UA collection added. Events are cleaned after 30 days.

## Developer keys

Issue in Profile → API-ключи. Maximum 5 active keys; 30-day expiry. The secret is returned once and never stored in plaintext or exposed by the listing. Lost response: check the list, revoke unknown key, issue a replacement. Keys are independent of session logout, do not grant any write action and cannot authenticate against session or POS endpoints. Each key has exactly one scope. Use `Authorization: Bearer vdev_...` over HTTPS. Do not send it via URL or log it. Endpoints return up to 100 records; no pagination yet. Current read rate limit is global (300/minute), not per key. A valid session is sufficient to issue/revoke; step-up and robust per-key audit are future work.

## Telegram Owner Console preview

Set `TELEGRAM_BOT_TOKEN` and `TELEGRAM_OWNER_IDS=12345678,87654321` using your own numeric IDs. Never use example IDs as real configuration. Empty or malformed allowlist denies everyone. Existing private-chat sender validation and message timestamp checks apply. `/owner` displays commands, `/owner_status` reads aggregate user/session/institution/journal counts, logs authorized status reads. No personal data in response, no owner HTTP route, no shell/SQL execution, no financial mutations. Log output is not a tamper-resistant owner audit. Inline controls, step-up, Mini App and webhook remain pending. A single long-polling bot instance is required. Telegram itself has not been tested here.

## Validation

`python tests/ui_static.py` exercises browser fixture flows; `ALLOW_DISPOSABLE_ACCESS_TEST=1 python3 tests/access_smoke.py` requires actual running backend + disposable PostgreSQL. Do not use production for smoke tests. Rust compilation, actual migration and live permissions must pass before deployment.
