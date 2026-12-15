#!/usr/bin/env bash
# Opt in for this process only. Keep the compact cache separate from full-size strips.
set -euo pipefail
cd "$(dirname "$0")/.."
export GENERALS_SPRITE_STACK=1
export GENERALS_SPRITE_STACK_RES=40
export GENERALS_SPRITE_STACK_SLICES=32
export GENERALS_SPRITE_STACK_CACHE_DIR="${GENERALS_SPRITE_STACK_CACHE_DIR:-$PWD/target/sprite-lite}"
args=(-runtime_host=windowed -nologo -nointro)
if [[ $(uname -s) == Darwin ]]; then
    exec bash scripts/run_gpui_macos.sh "${args[@]}" "$@"
fi
exec "${CARGO_TARGET_DIR:-target}/debug/generals" --ui gpui "${args[@]}" "$@"
