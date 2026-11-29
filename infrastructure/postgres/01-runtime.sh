#!/bin/sh
set -eu
: "${RUNTIME_DB_PASSWORD:?missing runtime password}"
for secret in "$POSTGRES_PASSWORD" "$RUNTIME_DB_PASSWORD"; do
  case "$secret" in *[!0-9a-fA-F]*) echo "Use random hex database passwords" >&2; exit 1;; esac
  [ "${#secret}" -ge 32 ] || { echo "Database password too short" >&2; exit 1; }
done
[ "$POSTGRES_PASSWORD" != "$RUNTIME_DB_PASSWORD" ] || exit 1
psql --set=ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" --set=runtime_password="$RUNTIME_DB_PASSWORD" <<'SQL'
SELECT format('CREATE ROLE velora_runtime LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION PASSWORD %L', :'runtime_password') \gexec
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
SQL
