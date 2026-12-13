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
# Replace the copy atomically so a running instance can finish on its old build.
tmp=$(mktemp -d "$contents/.stage.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
# Keep the layered icon in the asset catalog. Recompile only after an edit or
# Xcode update. Older toolchains can launch with the flat ICNS fallback.
icons="$PWD/Code/Main/assets/icons"
catalog="$contents/Resources/Assets.car"
fallback="$contents/Resources/Generals.icns"
compiler=$(xcrun --find actool 2>/dev/null || true)
if [[ -n "$compiler" && -d "$(dirname "$(xcode-select -p)")/Applications/Icon Composer.app" ]]; then
    if [[ ! -s "$catalog" || ! -s "$fallback" || "$compiler" -nt "$catalog" ]] ||
        [[ -n "$(find "$icons/Generals.icon" -newer "$catalog" -print -quit)" ]]; then
        xcrun actool --platform macosx --target-device mac --minimum-deployment-target 12.0 \
            --compile "$tmp" --app-icon Generals --output-partial-info-plist "$tmp/icon.plist" \
            --output-format human-readable-text "$icons/Generals.icon"
        mv -f "$tmp/Generals.icns" "$fallback"
        mv -f "$tmp/Assets.car" "$catalog"
        rm -f "$tmp/icon.plist"
    fi
elif [[ ! -s "$catalog" ]]; then
    cp "$icons/generals.icns" "$fallback"
fi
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
if [[ -s "$catalog" ]]; then
    plutil -insert CFBundleIconName -string Generals "$tmp/Info.plist"
fi
mv -f "$tmp/Info.plist" "$contents/Info.plist"
mv -f "$tmp/generals" "$contents/MacOS/generals"
rmdir "$tmp"
trap - EXIT
touch "$debug/GeneralsPlaytest.app"
exec "$contents/MacOS/generals" --ui gpui "$@"
