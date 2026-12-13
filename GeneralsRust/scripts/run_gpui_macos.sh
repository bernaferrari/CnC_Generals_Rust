#!/bin/bash
# Launch the existing debug build as a macOS application. The bundle lets
# window-sharing tools address the game by name without sharing the desktop.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $(uname -s) != Darwin ]]; then
    echo "This launcher requires macOS." >&2
    exit 1
fi
debug="${CARGO_TARGET_DIR:-target}/debug"
if [[ ! -x "$debug/generals" ]]; then
    echo "Build the GPUI debug binary first (see docs/gpui.md)." >&2
    exit 1
fi
contents="$debug/GeneralsPlaytest.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
cp Code/Main/assets/icons/generals.icns "$contents/Resources/Generals.icns"
# Replace the copy atomically so a running instance can finish on its old build.
tmp=$(mktemp -d "$contents/.stage.XXXXXXXX")
trap 'rm -f "$tmp/generals" "$tmp/Info.plist"; rmdir "$tmp"' EXIT
cp -c "$debug/generals" "$tmp/generals" || cp "$debug/generals" "$tmp/generals"
cat >"$tmp/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
    <key>CFBundleExecutable</key><string>generals</string>
    <key>CFBundleIdentifier</key><string>local.generals.playtest</string>
    <key>CFBundleIconFile</key><string>Generals.icns</string>
    <key>CFBundleName</key><string>GeneralsPlaytest</string>
    <key>CFBundleDisplayName</key><string>GeneralsPlaytest</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
mv -f "$tmp/Info.plist" "$contents/Info.plist"
mv -f "$tmp/generals" "$contents/MacOS/generals"
rmdir "$tmp"
trap - EXIT
exec "$contents/MacOS/generals" --ui gpui "$@"
