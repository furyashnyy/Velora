# Reconciliation of PR #3 and PR #5

PR #3 was based on PR #2. The later PR #4 and PR #5 replace its onboarding art, card gallery and navigation. Keep the current layouts, card issuance design selector, OTP keyboard, separate password-reset step, Velora Pay and Russian environment template.

Ported from PR #3: exact BigInt same-currency aggregation across personal accounts, per-account list, keyboard/dot navigation and real resend with a 60-second UI cooldown for web and Telegram. The payment account selection and backend APIs are unchanged. Registration retry uses the existing API with a password held in memory only during the verification flow. Server rate limits remain authoritative.

The old Playwright and Node tests target obsolete IDs and DOM; do not copy them verbatim. The current Node currency regression is wired into CI. Existing PR #5 OTP browser fixture remains. Full browser, Rust and SMTP/Telegram integration checks are still required.
