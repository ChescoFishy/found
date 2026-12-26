#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=release
if [[ "${1:-}" == --debug ]]; then profile=dev; shift; fi
(cd app && cargo build --locked --profile "$profile")
bundle=build/FoundGpui.app
dest="$bundle/Contents"
mkdir -p "$dest/MacOS" "$dest/Resources"
cp "app/target/${profile/dev/debug}/FoundGpui" "$dest/MacOS/"
cp macos/Resources/AppIcon.icns "$dest/Resources/"
sed 's/app.found.Found</app.found.Found.gpui</;s/>Found</>FoundGpui</g' macos/Resources/Info.plist >"$dest/Info.plist"
codesign --force --sign "${FOUND_SIGN_IDENTITY:--}" "$bundle"
echo "Built $bundle"
if [[ "${1:-}" == --run ]]; then open "$bundle"; fi
