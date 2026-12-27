#!/bin/bash
# Build Found and put it in build/Found-<version>.dmg, ready to drag to
# Applications. Needs uv (https://docs.astral.sh/uv), which fetches dmgbuild;
# that one writes the image by itself, without a Finder window opening.
#
# With --app it takes an app that is already built and signed.
set -euo pipefail
cd "$(dirname "$0")/.."
app=build/dmg/Found.app
if [[ "${1:-}" == --app ]]; then
    app=$2
else
    rm -rf build/dmg
    FOUND_BUNDLE="$app" scripts/build-gpui.sh
fi
version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
dmg="build/Found-$version.dmg"
rm -f "$dmg"
# Only what these checksums say, so that no other code gets near a release.
tools=build/dmg-tools
uv venv --quiet --clear "$tools"
uv pip install --quiet --python "$tools" --require-hashes -r assets/dmg/requirements.txt
"$tools/bin/dmgbuild" -s assets/dmg/settings.py -D app="$app" Found "$dmg"
# The app has to come out of the image as it went in.
mount=$(mktemp -d)
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "$dmg"
trap 'hdiutil detach -quiet "$mount"' EXIT
codesign --verify --strict "$mount/Found.app"
diff -r "$app" "$mount/Found.app"
signed=$(codesign -dv "$mount/Found.app" 2>&1)
if [[ ! "$signed" =~ flags=[^\ ]*runtime ]]; then
    echo "The app is not signed with the hardened runtime" >&2
    exit 1
fi
[[ "${1:-}" == --app ]] || rm -rf build/dmg
echo "Made $dmg ($(du -h "$dmg" | cut -f1 | tr -d ' '))"
