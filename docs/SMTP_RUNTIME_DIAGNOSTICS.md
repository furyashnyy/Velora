# SMTP and runtime diagnostics

## Coolify configuration

The existing SMTP settings are preserved. For a submission server requiring the authenticated sender address, temporarily set SMTP_FROM to the same mailbox as SMTP_USER, or configure the desired sender as an authorized alias. Do not disable TLS. Port 587 uses STARTTLS; 465 uses implicit TLS.

Runtime logs default to VELORA_LOG_LEVEL=info, VELORA_LOG_HTTP=true, VELORA_LOG_NAVIGATION=true. Set flags to false to reduce traffic/navigation logging. Successful health checks and static assets are excluded.

## Events

- startup_config: whether SMTP, Mini App, OIDC, MFA and logs are configured.
- request_start/request_end: request ID, matched route template, method, authenticated internal user ID and channel (web_bank, telegram_bank, telegram_mini), HTTP status, elapsed milliseconds, application error code.
- page_view: authenticated page navigation with allowlisted page names.
- telegram_command: Telegram user ID and allowlisted command, never arguments.
- smtp_send_start: host, port, TLS mode, recipient domain, auth present, sender/login mismatch.
- smtp_failed: safe category, SMTP status (e.g. 535 authentication rejected, 550/553 sender/recipient policy, 4xx temporary failure), OS error category, elapsed time; raw provider message omitted.
- smtp_accepted: SMTP acceptance, not proof of final inbox delivery. Check mail queue, rejection/bounce and spam if accepted but absent.
- database_error: SQLite numeric error code and category, not raw queries or values.
- mini_email_challenge_created / mini_email_delivery_recorded / mini_email_delivery_failed / mini_email_verified: attachment workflow.

No raw request URL, query, bodies, authorization credentials, email local part, password, OTP, SMTP response body, Telegram message content or card details in these new logs. Navigation logs include internal identifiers and should be restricted to administrators. HTTP errors expose a request ID in the response header and relevant UI messages.

## OTP fix

Migration 0028 adds delivered_at and invalidates only pending attachment challenges whose historical delivery status is unknown. Existing verified email, user, session, ledger and MFA data are preserved. An OTP is not usable or restorable until SMTP accepted it and the exact challenge is marked in SQLite. Failed sends delete only the matching unsent challenge. A late SMTP completion cannot modify a newer challenge. SMTP submission has a 20-second overall deadline; email frontend requests allow 35 seconds.

## Validation

Isolated SQLite fixture with the exact migration and update predicates passed: legacy pending invalidation, preservation of user, no unsent verification/restoration, failure removal, stale completion protection, successful acceptance, and reset on resend. JavaScript syntax and allowlisted bank view coverage passed. Full workspace Rust build and real SMTP delivery have not been run (no Rust toolchain or GitHub checkout available locally). New protocol regression assertions are included for CI.

Back up the persistent SQLite volume before applying the forward migration. Do not remove migration history or switch to an older binary after migration 0028 has run. After deploying, try email confirmation once and inspect the correlated smtp and request events.
