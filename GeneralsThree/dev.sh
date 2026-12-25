#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$ROOT/.." && pwd)"
BRIDGE_PORT="${BRIDGE_PORT:-4177}"

echo "Starting generals-three-bridge on 127.0.0.1:${BRIDGE_PORT}..."
cargo run --manifest-path "$REPO/GeneralsRust/Cargo.toml" -p generals-three-bridge -- --port "$BRIDGE_PORT" "$@" &
BRIDGE_PID=$!

cleanup() {
  echo "Stopping generals-three-bridge (pid $BRIDGE_PID)..."
  kill "$BRIDGE_PID" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

echo "Starting Vite dev server in $ROOT..."
cd "$ROOT"
npm run dev
