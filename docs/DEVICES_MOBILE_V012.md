# v0.12.0 — POS, terminal SDK and initial mobile client

All money is fictional. VLR remains calibrated to approximate USD purchasing power only; no real exchange or payment integration exists.

## Terminal

1. In the web bank, create a company, connect a merchant and register a terminal (existing tariffs apply).
2. Open `/terminal` → «Подключение» and sign in as the company founder. Select the terminal and issue a key. The key is shown once; store it securely. It lasts 30 days. Rotation revokes the previous key. Revocation/rotation require the currently displayed credential ID; a stale screen cannot revoke a replacement key.
3. Switch to «Касса», enter the `vpos_…` key. The device does not receive a user session. Enter a simulated amount and description, create an invoice. Copy its UUID into the buyer's web-bank payment screen. The buyer confirms with an internal virtual card. The terminal checks the status and captures the authorized reserve or cancels an uncompleted payment. A captured payment can be printed as a clearly marked non-fiscal demonstration receipt. Refunds remain available only in the merchant's authenticated bank interface.
4. If the connection fails, retry using the same idempotency key and payload. The browser keeps them only in memory. After closing the tab, inspect history before issuing a new invoice. Offline completion is never allowed.

### Device REST API

`Authorization: Bearer vpos_<64 hex chars>` (separate namespace from user sessions).

| Method | Path (prefix `/api/v1`) | Scope |
|---|---|---|
| GET | `/network/terminals/{id}/credential` | Owner session, metadata only |
| POST | `/network/terminals/{id}/credential` | Owner session, `{ "expected_id": null }` or existing UUID, one-time key response |
| POST | `/network/terminals/{id}/credential/revoke` | Owner session, current `expected_id` |
| GET | `/device/info` | Device identity |
| GET | `/device/payments` | Last 100 payments of this terminal |
| POST | `/device/payments` | `{ "amount_minor": "450", "description": "Coffee (simulation)" }`; UUID `Idempotency-Key` required |
| GET | `/device/payments/{id}` | Same-terminal detail |
| POST | `/device/payments/{id}/capture` | Same-terminal authorized payment |
| POST | `/device/payments/{id}/cancel` | Same-terminal pending/authorized payment |

Only token hashes are persisted. Device authorization, revocation and financial transition share the existing transaction advisory lock, so scope/expiry and payment state are checked in the same transaction. The new tables are not granted direct runtime read/write permissions. Events associate the credential with payment actions. Read calls also use the existing global lock (a scalability limitation). The initial rate limiter is global, not a fully featured per-device/IP anti-abuse mechanism. No device activation-code exchange, hardware attestation, keychain provisioning or merchant shift accounting yet. A device key cannot access user endpoints or issue refunds.

### Rust SDK / CLI

`cargo build -p velora-terminal --release` from repository root. Set `VELORA_ORIGIN` to your HTTPS origin and `VELORA_DEVICE_KEY` using a secure environment injection mechanism; do not put it in command line arguments, shell history, source control or shared logs. HTTP is allowed only on loopback for local testing. No redirect following.

```
velora-terminal info
velora-terminal list
velora-terminal new-key
velora-terminal create REQUEST_UUID 450 'Coffee (simulation)'
velora-terminal detail PAYMENT_UUID
velora-terminal capture PAYMENT_UUID
velora-terminal cancel PAYMENT_UUID
```

Persist your request UUID before sending an invoice; reuse it after uncertain results. Commands use integer minor units, not decimal floats. Linux is the first intended target; compilation and hardware validation remain open. No access to real PAN/EMV, magnetic stripes, PIN, NFC reader or printer driver. Browser printing uses the OS print dialog, not a fiscal device driver.

## Local Tauri client

`apps/mobile/src-tauri` is a separate Cargo workspace inside the same Git repository, excluded from the server workspace so server deployment does not acquire GUI/mobile dependencies. `apps/mobile/ui` contains locally embedded HTML/CSS/JS. Rust handles HTTPS and stores the one-hour server session only in memory. The UI can request only the implemented login, snapshot and logout commands, not arbitrary URLs. The build-time origin is required and must be an HTTPS origin without a path, userinfo, query or fragment. No token in localStorage. A process restart requires reauthentication; logout attempts server revocation, with local clearing even if network fails. This is a read-only banking preview (not feature parity).

Official Tauri references: https://v2.tauri.app/start/project-structure/ ; https://v2.tauri.app/reference/config/ ; https://v2.tauri.app/start/prerequisites/ ; https://v2.tauri.app/distribute/google-play/ . The Tauri 2 configuration and mobile entry point follow the official project structure; compatible exact dependency versions and lockfiles still need to be resolved on a build machine.

On an appropriately configured Windows/Linux development machine, install Rust, the Tauri 2 prerequisites, JDK, Android SDK/NDK and targets following the official docs. Then:

```sh
cargo install tauri-cli --version '^2' --locked
cd apps/mobile
# Set your real deployment HTTPS origin; example.invalid is not a working endpoint.
export VELORA_MOBILE_ORIGIN=https://bank.example.invalid
cargo tauri android init
cargo tauri android dev
cargo tauri android build --apk
```

PowerShell: `$env:VELORA_MOBILE_ORIGIN = 'https://bank.example.invalid'` in place of `export`. Verify the generated Android manifest permits internet access and disallows cleartext; no production signing key in source control. For iOS use macOS/Xcode, `cargo tauri ios init`, `cargo tauri ios dev`, `cargo tauri ios build` with Apple signing configuration. Native projects are generated by the CLI and not in this increment. APK, IPA, device test, release signing, biometrics, persistent secure session, push, scanner, background handling and financial features remain unverified/unimplemented. Do not publish this preview.

## Verification

`python tests/devices_ui.py`: Chromium fixture for POS and mobile UI, no real backend or Tauri runtime. `python tests/devices_smoke.py`: live disposable PostgreSQL instance; not run in this environment. Previous migrations are retained unmodified.
