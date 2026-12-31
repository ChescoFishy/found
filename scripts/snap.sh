#!/bin/bash
# Pictures of Found without opening a window. The real app is drawn offscreen,
# in a made-up home folder and with settings of its own, so nothing of yours is
# shown or changed:
#
#   scripts/snap.sh --out build/snaps/list.png --theme Found --both
#   scripts/snap.sh --out build/snaps/all.png --theme all --both --sheet 4 --scale 1
#   scripts/snap.sh --out build/snaps/find.png --folder Projects/orbit \
#       --do key:cmd-f --do type:main
#   scripts/snap.sh --out build/snaps/themes.png --page Themes --dark
#
# A folder is one in the made-up home. FOUND_SNAP_LANG=es draws in Spanish.
# Whether anything else changed: draw the same before and after, and compare.
#   scripts/snap.sh --compare build/snaps/before build/snaps/after
# With --git the projects are real repositories, made by scripts/snap-git.sh.
# With --hub STATE they are also on a made-up GitHub (scripts/snap-hub.sh), where
# STATE is on, signed-out, missing, offline, limited, hidden or slow.
# Without options it says what else there is.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
export FOUND_SNAP_LANG="${FOUND_SNAP_LANG:-en}"
where="$(pwd)"
# snap-all.sh builds once for all of its pictures.
if [[ -z "${FOUND_SNAP_BUILT:-}" ]]; then
    said="$(cd "$root/app" && cargo build --quiet --locked --features snapshots --profile snap 2>&1)" || {
        echo "$said" >&2
        exit 1
    }
fi
if [[ "${1:-}" == --compare ]]; then exec "$root/app/target/snap/Found" "$@"; fi
stage="$root/build/snap-stage"
mkdir -p "$stage"
# Made once, then cloned for every run, dates included.
model="$stage/model-$(cksum <"$root/scripts/snap-home.sh" | cut -d' ' -f1)"
if [[ ! -d "$model/home" ]]; then
    fresh="$(mktemp -d "$stage/new.XXXXXX")"
    "$root/scripts/snap-home.sh" "$fresh/home"
    # Another run may have been faster.
    mv -n "$fresh" "$model" 2>/dev/null || true
fi
run="$(mktemp -d "$stage/run.XXXXXX")"
# Some of what --check makes there can't be written to.
trap 'chmod -R u+rwx "$run" 2>/dev/null; rm -rf "$run"' EXIT
cp -cpR "$model/home" "$run/home"
export HOME="$run/home" FOUND_DATA="$run/data"
# What it takes out of archives goes away with the rest.
export TMPDIR="$run/data/tmp"
mkdir -p "$TMPDIR"
hub=""
for ((n = 1; n < $#; n++)); do
    if [[ "${!n}" == --hub ]]; then next=$((n + 1)); hub="${!next}"; fi
done
if [[ " $* " == *" --git "* || -n "$hub" ]]; then "$root/scripts/snap-git.sh" "$run"; fi
if [[ -n "$hub" ]]; then
    "$root/scripts/snap-hub.sh" "$run"
    # Nothing gets out of here, whatever goes wrong.
    export FOUND_HUB="$run" FOUND_HUB_STATE="$hub" GIT_ALLOW_PROTOCOL=file
    if [[ "$hub" != missing ]]; then export FOUND_GH="$run/bin/gh"; fi
fi
args=()
while (($#)); do
    case "$1" in
        --folder) args+=("$1" "$([[ "$2" == /* ]] && echo "$2" || echo "$HOME/$2")"); shift 2 ;;
        --hub) args+=(--git); shift 2 ;;
        --out) args+=("$1" "$([[ "$2" == /* || "$2" == - ]] && echo "$2" || echo "$where/$2")"); shift 2 ;;
        *) args+=("$1"); shift ;;
    esac
done
"$root/app/target/snap/Found" ${args[@]+"${args[@]}"}
