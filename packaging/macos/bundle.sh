#!/usr/bin/env bash
# Build Planeweaver.app from a release binary.
#
#   packaging/macos/bundle.sh [binary] [app]
#
# UNVERIFIED: this has never run on macOS. The Info.plist carries the keys from
# Info.plist.fragment, and planeweaver.icns has not been opened by Finder or
# iconutil. The bundle is unsigned: v1 has no Apple Developer account, no
# Developer ID and no notarisation, and the release notes say so.
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
exe=${1:-$root/target/release/planeweaver}
app=${2:-$root/dist/Planeweaver.app}

[[ -x "$exe" ]] || {
    printf 'bundle.sh: no executable at %s; build with --release first\n' "$exe" >&2
    exit 1
}

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
macos_min=11.0

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$exe" "$app/Contents/MacOS/planeweaver"
cp "$root/assets/icons/planeweaver.icns" "$app/Contents/Resources/planeweaver.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Planeweaver</string>
  <key>CFBundleDisplayName</key><string>Planeweaver</string>
  <key>CFBundleIdentifier</key><string>com.planeweaver.Planeweaver</string>
  <key>CFBundleExecutable</key><string>planeweaver</string>
  <key>CFBundleIconFile</key><string>planeweaver.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version:-0.1.0}</string>
  <key>CFBundleVersion</key><string>${version:-0.1.0}</string>
  <key>LSMinimumSystemVersion</key><string>${macos_min}</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

printf 'bundle.sh: %s (unsigned, unverified on macOS)\n' "$app"
