#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
python3 scripts/static-check.py
[ -f Cargo.lock ] || cargo generate-lockfile
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
( cd apps/mobile/src-tauri; [ -f Cargo.lock ] || cargo generate-lockfile; cargo check --locked )
node --check apps/web/bank.js
node --check apps/web/products.js
node --check apps/web/network.js
node --check apps/web/regulation.js
node --check apps/web/fx.js
node --check apps/web/economy.js
node --check apps/web/monetary.js
node --check apps/web/management.js
docker compose -f compose.yaml -f compose.local.yaml config --quiet
node --check apps/web/investments.js
node --check apps/web/support.js

node --check apps/web/engagement.js
python3 -m json.tool apps/web/api-specification.json >/dev/null

node --check apps/web/terminal.js
node --check apps/mobile/ui/mobile.js
python3 -m json.tool apps/mobile/src-tauri/tauri.conf.json >/dev/null

node --check apps/web/access.js

node --check apps/web/atm.js
node --check apps/web/extensions.js

node --check apps/web/reports.js

node --check apps/web/planning.js

node --check apps/web/workspace.js
