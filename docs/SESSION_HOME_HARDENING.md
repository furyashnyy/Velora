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

## Follow-up after accidental merge
PR #1 was merged accidentally at 0e3cf372. main was restored with a SHA lease to 264cd094; the merged tree is preserved in backup/accidental-merge-pr-1. No database or live deployment rollback was attempted.

### Follow-up implementation
- Migrations 0021–0023: user-scoped pending email challenges (atomic confirmation, no premature reservation), linked bank session revocation and automatic Mini App consent for linked users without an explicit opt-out.
- Restored Mini App tokens require signed Telegram identity matching the server-side token owner. Web-bank tokens are separate from Mini App tokens; bank session creation requires verified email, valid Telegram identity and any configured MFA. A bank token cannot outlive or be associated with an unrelated Mini App session. Normal logout/unlink/consent revocation cascades.
- Shared /mini/bank page reuses existing financial routes and UI instead of copying the ledger/API. Email/password welcome is inert and hidden in Telegram; administrative view remains /mini?view=admin. Explicit local logout markers remain account-scoped. Passwordless accounts cannot unlink their sole authentication method.
- VELORA_MINI_FULL_BANK=true enables the new full-bank path; false retains read-only compatibility.
- Home, payments, products, history and chats are primary navigation; all old data-go destinations still exist. Saved recipients are real /planning data, history grouped by date and currency totals separated. Added search controls, accessible target sizes, RU default and additional EN strings, Aurora adjustments and request deadlines. Desktop still uses a sidebar; mobile uses bottom navigation.
- Web email verification and reset code consumption are atomic with the account updates. Pending email challenges can be resumed without resending.

### Follow-up checks (not a release)
- JS syntax checks passed for bank.js, mini.js and i18n.js. Static HTML/JS ID and data-go checks found no missing referenced static IDs or invalid destinations.
- Seven Mini App DOM/API fixture scenarios passed: login/logout, unverified, email service error, restore, rejected cache followed by fresh exchange, explicit logout marker, and verified full-bank handoff.
- Six isolated SQLite checks passed using a minimal relational fixture with the new migration DDL: automatic consent respecting disable, pending email/cleanup, cross-account rejection, child TTL cap, logout cascade, unlink cascade/FK integrity. Added full-schema regression tests and updated Playwright tests; not run.
- Git clone still fails DNS and Rust toolchain is unavailable in this container. Real server build, full migration chain, real Telegram/SMTP, real browser visual comparison and full language/accessibility/device QA remain unverified. Full bank activation is not yet a production claim. Do not deploy until these checks pass. If the accidentally merged PR triggered deployment, inspect the database migration history before running the reverted build: Git rollback does not revert SQLx migrations.
- Remaining: real Telegram OIDC for ordinary web, migration/classification of historical Telegram-only users, robust HttpOnly/refresh token design, passwordless account security settings/deletion flow, all product/payment/chat visual polish and full automated HTTP tests. No PostgreSQL additions.
