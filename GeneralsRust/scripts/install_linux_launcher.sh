#!/usr/bin/env bash
# Install a per-user shortcut for a generals executable already on PATH.
set -euo pipefail
cd "$(dirname "$0")/.."
data="${XDG_DATA_HOME:-$HOME/.local/share}"
assets=Code/Main/assets/icons
case "${1:-}" in
    ""|--light) icon=generals ;;
    --dark) icon=generals-dark ;;
    *) echo "Usage: $0 [--light|--dark]" >&2; exit 2 ;;
esac
mkdir -p "$data/icons/hicolor/scalable/apps" "$data/icons/hicolor/256x256/apps" "$data/applications"
install -m644 "$assets/$icon.svg" "$data/icons/hicolor/scalable/apps/generals.svg"
install -m644 "$assets/$icon.png" "$data/icons/hicolor/256x256/apps/generals.png"
install -m644 "$assets/generals.desktop" "$data/applications/generals.desktop"
