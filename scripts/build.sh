#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

profile=release
dev=0
install=0
run=0
for arg in "$@"; do
    case "$arg" in
        --debug)   profile=dev ;;
        --dev)     dev=1 ;;
        --install) install=1 ;;
        --run)     run=1 ;;
        -h|--help)
            echo "Usage: scripts/build.sh [--dev] [--debug] [--install] [--run]"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            echo "Usage: scripts/build.sh [--dev] [--debug] [--install] [--run]" >&2
            exit 1
            ;;
    esac
done

if (( dev )); then
    app_name="Found (Developer)"
    executable="FoundDeveloper"
    bundle_id="app.found.dev"
else
    app_name="Found"
    executable="Found"
    bundle_id="app.found"
fi

if [[ $profile == release ]]; then
    # The compiler writes the paths of the sources into the app, and those have
    # the name of whoever builds it.
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=found --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$HOME=home -C link-arg=-Wl,-dead_strip_dylibs"
fi
(cd app && cargo build --locked --profile "$profile")

stage_root=$(mktemp -d)
keychain_to_lock=""
cleanup() {
    [[ -n "$keychain_to_lock" ]] && security lock-keychain "$keychain_to_lock" 2>/dev/null || true
    rm -rf "$stage_root"
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP

stage="$stage_root/$app_name.app"
dest="$stage/Contents"
mkdir -p "$dest/MacOS" "$dest/Resources"
cp "app/target/${profile/dev/debug}/Found" "$dest/MacOS/$executable"
cp app/resources/AppIcon.icns "$dest/Resources/"
cp app/resources/Info.plist "$dest/"
cp -R app/resources/es.lproj "$dest/Resources/"
cp LICENSE app/LICENSE-GPUI app/LICENSE-LUCIDE "$dest/Resources/"

if (( dev )); then
    # A distinct identity so Found (Developer) installs and runs alongside Found
    # with its own settings folder, permissions, and disabled auto-updater.
    plist="$dest/Info.plist"
    plutil -replace CFBundleIdentifier -string "$bundle_id" "$plist"
    plutil -replace CFBundleName -string "$app_name" "$plist"
    plutil -replace CFBundleDisplayName -string "$app_name" "$plist"
    plutil -replace CFBundleExecutable -string "$executable" "$plist"
    # Its services have its name too: macOS looks for the app by the port, and
    # two equal lines in the menu could not be told apart.
    for i in 0 1; do
        title=$(plutil -extract "NSServices.$i.NSMenuItem.default" raw "$plist")
        plutil -replace "NSServices.$i.NSMenuItem.default" -string "$title (Developer)" "$plist"
        plutil -replace "NSServices.$i.NSPortName" -string "$app_name" "$plist"
    done
    sed -i '' 's/Found"/Found (Developer)"/g' "$dest/Resources/es.lproj/ServicesMenu.strings"
    sha=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)
    [[ -n "$(git status --porcelain 2>/dev/null)" ]] && sha="$sha-dirty"
    stamp="$sha · $(date '+%Y-%m-%d %H:%M')"
    plutil -replace FoundBuildCommit -string "$stamp" "$plist"
fi

sign_bundle() {
    local target="$1"
    # The hardened runtime keeps other programs from loading their code into Found,
    # which would then have the access to files that Found was given. It also keeps
    # Found from asking Finder anything, unless the entitlements say that it may.
    local how=(--force --options runtime --entitlements app/resources/Found.entitlements)
    if [[ -n "${FOUND_SIGN_IDENTITY:-}" ]]; then
        codesign "${how[@]}" --sign "$FOUND_SIGN_IDENTITY" "$target"
        return
    fi
    if (( dev || install )); then
        local signing="${FOUND_SIGNING:-$HOME/Library/Application Support/Found Signing}"
        local keychain="$signing/found-signing.keychain-db"
        if [[ -f "$keychain" && -f "$signing/fingerprint" && -f "$signing/password" ]]; then
            local signer
            signer=$(< "$signing/fingerprint")
            keychain_to_lock="$keychain"
            if security unlock-keychain -p "$(< "$signing/password")" "$keychain" 2>/dev/null &&
                codesign "${how[@]}" --sign "$signer" --keychain "$keychain" "$target" 2>/dev/null; then
                security lock-keychain "$keychain" 2>/dev/null || true
                keychain_to_lock=""
                return
            fi
            security lock-keychain "$keychain" 2>/dev/null || true
            keychain_to_lock=""
            echo "Note: could not sign with $signing; falling back to ad-hoc signature" >&2
        fi
    fi
    codesign "${how[@]}" --sign - "$target"
}

stop_process() {
    local proc="$1"
    pkill -x "$proc" 2>/dev/null || true
    for _ in {1..50}; do
        if ! pgrep -x "$proc" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.1
    done
    echo "$proc is still running — quit it and retry" >&2
    return 1
}

xattr -c -r "$stage" 2>/dev/null || true
sign_bundle "$stage"

if (( install )); then
    # Remove any local build copy of the Developer bundle so Spotlight and
    # LaunchServices only see /Applications/Found (Developer).app.
    if (( dev )) && [[ -d "build/$app_name.app" ]]; then
        /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister \
            -u "$PWD/build/$app_name.app" >/dev/null 2>&1 || true
        rm -rf "build/$app_name.app"
    fi
    stop_process "$executable"
    bundle="/Applications/$app_name.app"
    rm -rf "$bundle"
    ditto --noextattr --noqtn "$stage" "$bundle"
    xattr -c -r "$bundle" 2>/dev/null || true
    sign_bundle "$bundle"
    codesign --verify --strict "$bundle"
    echo "Installed $bundle"
else
    # Elsewhere for the disk image, so an app that is open keeps its files.
    bundle="${FOUND_BUNDLE:-build/$app_name.app}"
    mkdir -p "$(dirname "$bundle")"
    rm -rf "$bundle"
    ditto --noextattr --noqtn "$stage" "$bundle"
    xattr -c -r "$bundle" 2>/dev/null || true
    sign_bundle "$bundle"
    codesign --verify --strict "$bundle"
    echo "Built $bundle"
fi

if (( run )); then open "$bundle"; fi
