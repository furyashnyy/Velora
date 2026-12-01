# Reference UI update

Base: merged PR #2 (current main at 32708b9). No SQLite schema, Rust domain API, ledger, or deployed data changes.

- Welcome uses original Velora artwork and a larger metallic deck/blue-purple VelCard composition, no external Revolut assets or real card credentials.
- All web auth steps are top-aligned full-screen blue-to-black forms, including registration, password, email OTP, login, reset and MFA. OTP input remains native for mobile autofill, validates six digits, supports real resend with a 60-second UI cooldown and editing email. Telegram retains its passwordless identity and the mandatory email gate. The registration password is held only in memory during the pending confirmation flow to use the existing retry endpoint; it is cleared when leaving the flow.
- Home currency slider uses actual /me accounts, groups by currency using BigInt, displays reserves separately, includes real zero-balance accounts, never sums unlike currencies, does not change the payment source. Buttons, swipe/scroll and keyboard work; details list all real accounts and IDs. No placeholder amounts or hard-coded currency slides.
- Cards: original VelCard gold/graphite/lime illustration, horizontally selectable real issue designs, CTA sets the real design field, existing issued cards and controls remain functional. Card management is not replaced with mock functions.
- The five existing primary navigation groups remain; on mobile the card hero has its own navigation and redundant secondary tabs are hidden.

Validation: 14 isolated actual-JS logic tests passed in a simulated DOM and 6 Mini App mocked API scenarios passed. JavaScript syntax checked; static IDs verified. Added a real-asset Playwright test for browser screenshots and layout at 320, 360, 390, 768 and 1366 px, with API fixtures. It has NOT been executed because the runner could not download/clone the repository. Real Telegram/SMTP and physical-device appearance remain unverified. Run:
```
node tests/reference_ui_test.js
python3 tests/reference_browser_ui.py
```
Manual QA still required. No merge performed.
