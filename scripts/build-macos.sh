#!/bin/bash
# Build build/Found.app: the Rust engine, then the Mac app around it.
# Usage: scripts/build-macos.sh [--run]
set -euo pipefail
cd "$(dirname "$0")/.."

export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --release -p found-core

# SwiftPM does not notice when a library it links by path has changed.
rm -f macos/.build/release/Found
swift build --package-path macos -c release

app=build/Found.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp macos/.build/release/Found "$app/Contents/MacOS/"
# SwiftPM records the oldest macOS we support as the SDK it was built with, and
# macOS then draws the app the way it looked back then. Record the real one.
xcrun vtool -set-build-version macos "$MACOSX_DEPLOYMENT_TARGET" "$(xcrun --show-sdk-version)" -replace \
    -output "$app/Contents/MacOS/Found" "$app/Contents/MacOS/Found"
cp macos/Resources/Info.plist "$app/Contents/"
cp -R macos/Resources/*.lproj macos/Resources/AppIcon.icns "$app/Contents/Resources/"

# Set FOUND_SIGN_IDENTITY to a certificate so macOS remembers the permissions
# you grant between builds; the default signature changes every time.
codesign --force --sign "${FOUND_SIGN_IDENTITY:--}" "$app"
echo "Built $app"

if [[ "${1:-}" == "--run" ]]; then open "$app"; fi
