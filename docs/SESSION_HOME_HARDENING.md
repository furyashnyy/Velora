# Session, Home and Telegram hardening — development candidate

Base: main at 264cd094. No production deployment or merge.

## Changes
- Web Home renders account/history independently of catalog and company APIs; saved sessions use localStorage and reuse the authenticated account response.
- Mini App enters Home only after the email gate; first launch uses signed Telegram initData; explicit logout suppresses automatic login. Session cache is scoped by Telegram identity.
- SQLite migration 0020 extends the absolute lifetime cap to 30 days, defaults to seven days, preserves financial data and active normal sessions, adds telegram_only and separates attachment codes. Existing owner credentials are deliberately revoked.
- New Telegram accounts are transactionally linked, marked passwordless and cannot use email/password login or reset. Legacy accounts are not automatically classified because the previous schema did not distinguish their origin.
- Old web admin route and code issuance removed. Mini App administration uses linked Telegram IDs in TELEGRAM_OWNER_IDS or TELEGRAM_ADMIN_IDS, verified email and server-side authorization. Bot inline administration retained.
- SMTP configuration is passed through Compose; missing configuration and send failures are reported, not simulated. 60-second resend limit; code purposes separated.
- Home wrapper removed; original hero preserved, profile/search/product sections rearranged; custom paste buttons and VISA text removed. Optional Telegram bot message protection defaults off.
- Existing explicit Mini App consent for previously linked accounts is retained. Telegram-only registration enables consent. Native Telegram screenshot behavior is outside HTML control.

## Configuration
See .env.example and compose.yaml. VELORA_WEB_SESSION_TTL_SECONDS and VELORA_MINI_SESSION_TTL_SECONDS accept 900–2592000; default 604800. SMTP_TLS=true uses implicit TLS on 465 and STARTTLS on other ports. TELEGRAM_PROTECT_CONTENT controls bot message protection, not OS screenshot blocking.

## Validation performed
- JavaScript syntax parsing: bank.js and mini.js passed.
- Mini App JS executed against a minimal simulated DOM/API: first Home render, session restore, unverified email, email API error, explicit logout/no auto-login passed.
- Static route and admin guard inspection performed.
- Added SQLite migration regression and updated Playwright Mini App tests; not executed in this session.

## Remaining release blockers
GitHub connector allowed file changes; local clone failed DNS resolution. Rust compilation, full SQLite regression suite, real SMTP, browser screenshots and native Android/iOS Telegram checks are not performed. No claim of release readiness. APP_ENV development safeguard remains. Before rollout, back up SQLite and verify migration on a copy. Existing accounts created through the former Telegram registration path need a reviewed classification migration. Legacy tests assuming old 900/3600-second expiry or old admin routes need review. Long-lived browser bearer storage should be hardened with an HttpOnly cookie/refresh design; logout during network failure cannot guarantee server-side revocation. Email verification transactions and identity races require full integration/security testing.

Still outstanding: full web Telegram OIDC implementation, complete functional Mini App parity (currently the existing read-only banking views), all requested redesigns for payments/products/history/chats, detailed Aurora/preloader polish, complete RU/EN and accessibility review, full real-device and before/after visual QA. Preserve existing finance features; do not restore PostgreSQL.
