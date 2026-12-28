#!/bin/bash
# Someone who does a bit of everything in the made-up home, over and over, and
# a look after each step at what must always be true (app/src/snap/random.rs).
# No window is opened. The same seed does the same things.
#
#   scripts/snap-random.sh 1 40            seeds 1 to 40, 300 steps each
#   scripts/snap-random.sh 1 40 1000       the same with 1000 steps
#   scripts/snap-random.sh 1 40 300 room   more of Info, columns and window sizes
#   scripts/snap-random.sh 1 40 300 git    the projects are real repositories
#   scripts/snap-random.sh --again FILE    the steps of a log once more
#   scripts/snap-random.sh --cut FILE      leaves out what a failure can do without
#
# Every seed has a theme, a size, a view and a language of its own. What broke is
# in build/random/SEED.log, with every step that led there.
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
logs="$root/build/random"
mkdir -p "$logs"
export FOUND_SNAP_BUILT=1
(cd "$root/app" && cargo build --quiet --locked --features snapshots --profile snap) || exit 1

themes=(Found Inkwell Departures Bit Finder-like Folio Prompt Poster Air Greenbar Lumen Broadside Celadon
    Contact Cyanotype Drift Flint Herbarium Overprint Platform Reed Relay Solder Twilight)
number() {
    [[ "$1" =~ ^[0-9]{1,9}$ ]] || { echo "not a number: $1" >&2; exit 1; }
    echo "$((10#$1))"
}
sizes=(1080x660 640x380 1600x1000 820x560)
views=(list icons columns)
# What a seed looks like, as options in "$look" and a language.
dress() {
    local n
    n="$(number "$1")" || exit 1
    look=(--theme "${themes[n % ${#themes[@]}]}" --size "${sizes[n / 2 % ${#sizes[@]}]}" --view "${views[n % 3]}")
    ((n % 2)) && look+=(--dark)
    ((n % 5)) || look+=(--contrast)
    [[ "$git" ]] && look+=(--git)
    language=en
    ((n % 3)) || language=es
}
# steps LOG FILE: the steps in a file, dressed as the seed of the log was.
again() {
    git="$(grep -m1 '^with git' "$1")"
    dress "$(sed -n 's/^seed //p' "$1" | head -1)"
    FOUND_SNAP_LANG=$language timeout 300 "$root/scripts/snap.sh" --out - --check "${look[@]}" --steps "$2" 2>&1
}
# The same thing went wrong: its words without names and numbers.
kind() { grep -m1 -E '^BROKEN|panicked at' | sed -E 's/"[^"]*"//g; s/[0-9]+//g' | cut -c1-90; }

case "${1:-}" in
    --again) again "$2" "$2"; exit ;;
    --cut)
        log="$2"
        wanted="$(kind <"$log")"
        [[ -n "$wanted" ]] || { echo "nothing broke in $log"; exit 1; }
        all=()
        while IFS= read -r step; do all+=("$step"); done < <(grep '^do ' "$log")
        try() {
            printf '%s\n' "$@" >"$log.try"
            [[ "$(again "$log" "$log.try" | kind)" == "$wanted" ]]
        }
        # What came last matters most, so halves go from the front first.
        part=$(((${#all[@]} + 1) / 2))
        while ((part)); do
            at=0
            while ((at < ${#all[@]} && ${#all[@]} > 1)); do
                rest=("${all[@]:0:at}" "${all[@]:at + part}")
                if ((${#rest[@]})) && try "${rest[@]}"; then all=("${rest[@]}"); else at=$((at + part)); fi
            done
            part=$((part / 2))
        done
        rm -f "$log.try"
        { grep -E '^(seed |with git)' "$log"; printf '%s\n' "${all[@]}"; } >"$log.cut"
        again "$log" "$log.cut" | tee -a "$log.cut"
        exit ;;
esac
first="$(number "${1:-1}")" && last="$(number "${2:-20}")" && count="$(number "${3:-300}")" || exit 1
git="" room="${4:+,room}"
[[ "${4:-}" == git ]] && git=yes room=""
((first <= last)) || { echo "no seeds from $first to $last" >&2; exit 1; }
one() {
    dress "$1"
    local log="$logs/$1.log"
    echo "seed $1" >"$log"
    [[ "$git" ]] && echo "with git" >>"$log"
    if FOUND_SNAP_LANG=$language timeout 900 "$root/scripts/snap.sh" --out - --check "${look[@]}" --do "random:$1,$count$room" >>"$log" 2>&1; then
        rm "$log"
    else
        touch "$logs/broken"
        echo "seed $1 (${look[*]} $language, step $(grep -c '^do ' "$log")): $(grep -m1 -E '^BROKEN|panicked at' -A1 "$log" | cut -c1-300 | tr '\n' ' ')"
    fi
}
rm -f "$logs/broken"
for ((seed = first; seed <= last; seed++)); do
    while (($(jobs -rp | wc -l) >= 4)); do sleep 0.1; done
    one "$seed" &
done
wait
echo "$((last - first + 1)) seeds, $count steps each"
[[ ! -e "$logs/broken" ]]
