#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$ROOT/.." && pwd)"
export BRIDGE_PORT="${BRIDGE_PORT:-4177}"

echo "Starting generals-three-bridge on 127.0.0.1:${BRIDGE_PORT}..."
cargo run --manifest-path "$REPO/GeneralsRust/Cargo.toml" -p generals-three-bridge -- --port "$BRIDGE_PORT" "$@" &
BRIDGE_PID=$!

cleanup() {
  echo "Stopping generals-three-bridge (pid $BRIDGE_PID)..."
  kill "$BRIDGE_PID" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

# Opening Vite while Cargo is still compiling would select an old local
# recording or the demo for the whole browser session.
if command -v curl >/dev/null; then
  until curl --fail --silent --max-time 2 "http://127.0.0.1:${BRIDGE_PORT}/api/status" >/dev/null; do
    if ! kill -0 "$BRIDGE_PID" 2>/dev/null; then
      echo "Bridge exited. Starting Vite in offline mode."
      break
    fi
    sleep 1
  done
fi

echo "Starting Vite dev server in $ROOT..."
cd "$ROOT"
npm run dev
