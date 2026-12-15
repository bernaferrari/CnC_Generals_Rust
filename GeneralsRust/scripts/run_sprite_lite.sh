#!/usr/bin/env bash
# Opt in for this process only. Keep the compact cache separate from full-size strips.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -n "${GENERALS_LITE_DATA:-}" ]]; then
    data=$(cd "$GENERALS_LITE_DATA" && pwd)
    if [[ ! -s "$data/sprites.zhs" || ! -d "$data/zh/Data" || ! -d "$data/base/Data" ]]; then
        echo "Expected a staged Sprite Lite data directory at $data" >&2
        exit 1
    fi
    export GENERALS_ASSETS_DIR="$data/zh" GENERALS_BASE_DIR="$data/base"
    export GENERALS_INSTALL_PATH="$data/zh/Data" GENERALS_BASE_INSTALL_PATH="$data/base/Data"
    export GENERALS_RETAIL_CONTENT_ROOT="$data/zh/Data" GENERALS_SPRITE_STACK_PACK="$data/sprites.zhs"
    export GENERALS_SPRITE_STACK_CACHE_DIR="${GENERALS_SPRITE_STACK_CACHE_DIR:-$PWD/target/sprite-lite-fallback}"
    unset GENERALS_PARTICLE_INI
fi
export GENERALS_SPRITE_STACK=1
detail=${GENERALS_LITE_DETAIL:-}
if [[ -z "$detail" ]]; then
    if [[ -n "${GENERALS_SPRITE_STACK_PACK:-}" ]]; then
        detail=compact
    else
        detail=fine
    fi
fi
case "$detail" in
    compact)
        export GENERALS_SPRITE_STACK_RES=40 GENERALS_SPRITE_STACK_SLICES=32
        ;;
    fine)
        export GENERALS_SPRITE_STACK_RES=80 GENERALS_SPRITE_STACK_SLICES=48
        export GENERALS_SPRITE_STACK_CACHE_DIR="${GENERALS_SPRITE_STACK_CACHE_DIR:-$PWD/target/sprite-lite-fine}"
        ;;
    *)
        echo "GENERALS_LITE_DETAIL must be compact or fine" >&2
        exit 1
        ;;
esac
export GENERALS_SPRITE_STACK_CACHE_DIR="${GENERALS_SPRITE_STACK_CACHE_DIR:-$PWD/target/sprite-lite}"
export GENERALS_LITE_TONES=1
args=(-runtime_host=windowed -nologo -nointro)
if [[ $(uname -s) == Darwin ]]; then
    exec bash scripts/run_gpui_macos.sh "${args[@]}" "$@"
fi
exec "${CARGO_TARGET_DIR:-target}/debug/generals" --ui gpui "${args[@]}" "$@"
