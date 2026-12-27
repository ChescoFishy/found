#!/bin/bash
# Build Found and put it in build/Found-<version>.dmg, ready to drag to
# Applications. Needs uv (https://docs.astral.sh/uv), which fetches dmgbuild;
# that one writes the image by itself, without a Finder window opening.
set -euo pipefail
cd "$(dirname "$0")/.."
stage=build/dmg
rm -rf "$stage"
FOUND_BUNDLE="$stage/Found.app" scripts/build-gpui.sh
version=$(plutil -extract CFBundleShortVersionString raw "$stage/Found.app/Contents/Info.plist")
dmg="build/Found-$version.dmg"
rm -f "$dmg"
uvx --from dmgbuild==2.0.0 dmgbuild -s assets/dmg/settings.py -D app="$stage/Found.app" Found "$dmg"
if [[ -n "${FOUND_SIGN_IDENTITY:-}" ]]; then
    codesign --force --sign "$FOUND_SIGN_IDENTITY" \
        ${FOUND_SIGN_KEYCHAIN:+--keychain "$FOUND_SIGN_KEYCHAIN"} "$dmg"
fi
# The app has to come out of the image as it went in.
mount=$(mktemp -d)
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "$dmg"
trap 'hdiutil detach -quiet "$mount"' EXIT
codesign --verify --strict "$mount/Found.app"
signed=$(codesign -dv "$mount/Found.app" 2>&1)
if [[ ! "$signed" =~ flags=[^\ ]*runtime ]]; then
    echo "The app is not signed with the hardened runtime" >&2
    exit 1
fi
if [[ -n "${FOUND_KEEP_APP:-}" ]]; then
    # scripts/release.sh goes on with the app, and looks through the image.
    rm -rf build/dmg.contents
    mkdir build/dmg.contents
    cp "$mount/.DS_Store" "$mount/.background.tiff" build/dmg.contents/
else
    rm -rf "$stage"
fi
echo "Made $dmg ($(du -h "$dmg" | cut -f1 | tr -d ' '))"
