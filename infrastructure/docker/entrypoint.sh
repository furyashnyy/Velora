#!/bin/sh
# Bootstrap only a fresh local volume; never recreate a missing deployed ledger.
set -eu
umask 077
server="$(dirname "$0")/velora-server"
if [ "$#" -gt 0 ]; then
    exec "$server" "$@"
fi
fail() { printf '%s\n' "Velora startup: $*" >&2; exit 1; }
db=${SQLITE_PATH:?SQLITE_PATH is required}
case "$db" in /*) ;; *) fail 'SQLITE_PATH must be absolute';; esac
[ -n "${db##*/}" ] || fail 'SQLITE_PATH must name a file'
dir=$(dirname "$db")
[ -d "$dir" ] && [ ! -L "$dir" ] || fail 'SQLite directory must be a real directory'
marker="$dir/.velora-initialized"
[ ! -L "$marker" ] || fail 'invalid initialization marker'
[ ! -L "$db" ] || fail 'SQLite file cannot be a symlink'
if [ -e "$db" ]; then
    [ -f "$db" ] && [ -s "$db" ] || fail 'existing SQLite file is invalid or empty; restore it, do not overwrite it'
else
    # The Docker image seeds .volume to preserve the directory owner on fresh volumes.
    for item in "$dir"/* "$dir"/.[!.]* "$dir"/..?*; do
        [ -e "$item" ] || [ -L "$item" ] || continue
        [ "$item" = "$dir/.volume" ] && [ -f "$item" ] && [ ! -L "$item" ] && continue
        fail 'SQLite file missing in a non-empty volume; restore the database or correct SQLITE_PATH'
    done
    printf '%s\n' 'Velora startup: initializing fresh SQLite database'
    "$server" --init
    [ -f "$db" ] && [ -s "$db" ] || fail 'initialization did not create a database'
fi
if [ ! -e "$marker" ]; then
    (set -C; : > "$marker")
fi
[ -f "$marker" ] || fail 'invalid initialization marker'
exec "$server"
