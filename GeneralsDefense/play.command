#!/bin/bash
# Double-click on macOS, or run from a terminal. Ctrl-C stops the local host.
set -euo pipefail
cd "$(dirname "$0")"
here="$PWD"
engine="$here/../GeneralsRust"
bin="$here/.local/generals-defense"
export DEFENSE_PORT="${DEFENSE_PORT:-4191}"
case "${1:-}" in
  --build|--verify|'') ;;
  *) echo "Usage: ./play.command [--build | --verify]" >&2; exit 2 ;;
esac
if ! [[ "$DEFENSE_PORT" =~ ^[0-9]{1,5}$ ]] || ((10#$DEFENSE_PORT < 1 || 10#$DEFENSE_PORT > 65535)); then
  echo "DEFENSE_PORT must be a port number between 1 and 65535." >&2; exit 2
fi
url="http://127.0.0.1:$DEFENSE_PORT/"
if [ -z "${1:-}" ] && curl -fs --max-time 2 "$url" | grep -q '<title>Generals Defense'; then
  echo "Generals Defense is already running at $url"
  if [ "$(uname)" = Darwin ] && [ -z "${DEFENSE_NO_OPEN:-}" ]; then open "$url"; fi
  exit 0
fi
# A prebuilt checkout launches immediately. --build also picks up edits to
# the sibling engine, renderer, and shared campaign.
if [ ! -x "$bin" ] || [ "${1:-}" = --build ] || [ -n "$(find src Cargo.toml Cargo.lock ../Switchback/src -newer "$bin" -print -quit)" ]; then
  (cd "$engine" && cargo build --locked --manifest-path "$here/Cargo.toml" --target-dir target)
  mkdir -p .local
  cp "$engine/target/debug/generals-defense" "$bin.new"
  mv -f "$bin.new" "$bin"
fi
if [ "${1:-}" = --verify ]; then cd "$engine"; exec "$bin" --verify; fi
if [ ! -f dist/index.html ] || [ "${1:-}" = --build ] || [ -n "$(find web index.html vite.config.ts package-lock.json ../Switchback/web -newer dist/index.html -print -quit)" ]; then
  if [ ! -x node_modules/.bin/vite ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then npm ci; fi
  npm run build
fi
cd "$engine"
if [ "$(uname)" = Darwin ] && [ -z "${DEFENSE_NO_OPEN:-}" ]; then
  (
    for ((i=0; i<120; i++)); do
      if curl -fs --max-time 2 "$url" | grep -q '<title>Generals Defense'; then
        open "$url"
        exit
      fi
      sleep 1
    done
  ) &
fi
exec "$bin"
