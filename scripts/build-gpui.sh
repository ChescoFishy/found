#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=release
if [[ "${1:-}" == --debug ]]; then profile=dev; shift; fi
if [[ $profile == release ]]; then
    # The compiler writes the paths of the sources into the app, and those have
    # the name of whoever builds it.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=found --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$HOME=home"
fi
(cd app && cargo build --locked --profile "$profile")
# Elsewhere for the disk image, so an app that is open keeps its files.
bundle="${FOUND_BUNDLE:-build/FoundGpui.app}"
dest="$bundle/Contents"
mkdir -p "$dest/MacOS" "$dest/Resources"
cp "app/target/${profile/dev/debug}/FoundGpui" "$dest/MacOS/"
cp app/resources/AppIcon.icns "$dest/Resources/"
cp app/resources/Info.plist "$dest/"
cp app/LICENSE-GPUI "$dest/Resources/"
# The hardened runtime keeps other programs from loading their code into Found,
# which would then have the access to files that Found was given.
codesign --force --options runtime --sign "${FOUND_SIGN_IDENTITY:--}" \
    ${FOUND_SIGN_KEYCHAIN:+--keychain "$FOUND_SIGN_KEYCHAIN"} "$bundle"
echo "Built $bundle"
if [[ "${1:-}" == --run ]]; then open "$bundle"; fi
