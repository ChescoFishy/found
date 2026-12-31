#!/bin/bash
# Publish the version in app/Cargo.toml as a release on GitHub, which every
# installed Found then offers. With --dry-run it only makes the files.
#
# Before: raise the version in app/Cargo.toml and app/resources/Info.plist,
# write notes/<version>.en.md and .es.md, commit and push.
set -euo pipefail
cd "$(dirname "$0")/.."
repo=ChescoFishy/found
signing="${FOUND_SIGNING:-$HOME/Library/Application Support/Found Signing}"
keychain="$signing/found-signing.keychain-db"
fail() { echo "$1" >&2; exit 1; }
[[ -f "$signing/fingerprint" ]] || fail "The signing key is not in $signing"
signer=$(< "$signing/fingerprint")
grep -q "\"$signer\"" app/src/update/feed.rs || fail "SIGNER in feed.rs is another key"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
macos=$(plutil -extract LSMinimumSystemVersion raw app/resources/Info.plist)
tag="v$version"
for language in en es; do
    [[ -s "notes/$version.$language.md" ]] || fail "notes/$version.$language.md is missing"
done
if [[ "${1:-}" != --dry-run ]]; then
    [[ -z "$(git status --porcelain)" ]] || fail "Commit your changes first"
    git fetch -q origin
    [[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || fail "Push main first"
    [[ -z "$(git ls-remote --tags origin "refs/tags/$tag")" ]] || fail "$tag already exists"
fi

# The key is open only while Apple's codesign uses it, not while the compiler,
# the crates it builds or dmgbuild run.
trap 'security lock-keychain "$keychain"' EXIT
sign() {
    security unlock-keychain -p "$(< "$signing/password")" "$keychain"
    codesign --sign "$signer" --keychain "$keychain" "$@"
    security lock-keychain "$keychain"
}
is_ours() { # name file [options]
    codesign --verify --strict "${@:3}" \
        -R="identifier \"$1\" and certificate leaf = H\"$signer\"" "$2" ||
        fail "An installed Found would not take $2"
}

out="build/release/$version"
rm -rf "$out"
mkdir -p "$out"
app="$out/Found.app"
FOUND_BUNDLE="$app" scripts/build.sh
[[ "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" == "$version" ]] ||
    fail "Info.plist has another version"
sign --force --options runtime --entitlements app/resources/Found.entitlements "$app"
is_ours app.found "$app" --deep

zip="$out/Found-$version.zip"
ditto -c -k --keepParent --norsrc --noextattr "$app" "$zip"
sign -i app.found.update --detached "$out/signature" "$zip"
is_ours app.found.update "$zip" --detached "$out/signature"
python3 - "$version" "$macos" "$zip" "https://github.com/$repo/releases/download/$tag" \
    "$out/signature" > "$out/update.json" <<'END'
import hashlib, json, os, sys
version, macos, path, url, signature = sys.argv[1:]
data = open(path, "rb").read()
notes = {l: open(f"notes/{version}.{l}.md", encoding="utf-8").read() for l in ("en", "es")}
json.dump({"version": version, "macos": macos, "notes": notes,
           "url": f"{url}/{os.path.basename(path)}", "size": len(data),
           "sha256": hashlib.sha256(data).hexdigest(),
           "signature": open(signature, "rb").read().hex()},
          sys.stdout, indent=2, ensure_ascii=False)
END
scripts/make-dmg.sh --app "$app"
dmg="$out/Found-$version.dmg"
mv "build/Found-$version.dmg" "$dmg"
sign "$dmg"

# Nothing of whoever builds it may be in what everybody downloads.
mount=$(mktemp -d)
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "$dmg"
found=0
python3 - "$HOME" "$(git config --global user.email || true)" "$app" "$out/update.json" "$mount" <<'END' || found=1
import os, sys
home, mail, *places = sys.argv[1:]
words = [w for w in (home, os.path.basename(home), mail) if w]
marks = [w.encode(e) for w in words for e in ("utf-8", "utf-16-le", "utf-16-be")]
for place in places:
    files = [place] if os.path.isfile(place) else [os.path.join(d, f) for d, _, fs in os.walk(place) for f in fs]
    if not files:
        sys.exit(f"{place} is empty")
    for path in files:
        if not os.path.islink(path) and any(m in open(path, "rb").read() for m in marks):
            sys.exit(f"{path} has the name or address of whoever built it")
END
hdiutil detach -quiet "$mount"
[[ $found == 0 ]] || exit 1
rm -rf "$app" "$out/signature"
ls -lh "$out"
if [[ "${1:-}" == --dry-run ]]; then exit; fi
# A draft until every file is there: an app that asks in between would find half.
gh release create "$tag" --repo "$repo" --target "$(git rev-parse HEAD)" --draft \
    --title "Found $version" --notes-file "notes/$version.en.md" "$out"/*
gh release edit "$tag" --repo "$repo" --draft=false --latest
echo "Published https://github.com/$repo/releases/tag/$tag"
