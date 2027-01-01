#!/bin/bash
# Makes the projects of the made-up home for scripts/snap.sh real repositories,
# each in another state. A folder called github.com stands in for GitHub.
set -euo pipefail
run="$1"
export HOME="$run/home" GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_DATE="2026-08-03T10:00:00" GIT_COMMITTER_DATE="2026-08-03T10:00:00"
git config --global user.name Someone
git config --global user.email someone@example.invalid
git config --global init.defaultBranch main
git config --global advice.detachedHead false
hub="$run/github.com/someone"
mkdir -p "$hub"
save() { git add -A && git commit -q -m "$1"; }
begin() {
    cd "$HOME/Projects/$1"
    rm -rf .git
    printf '.env\nnode_modules/\ntarget/\n' >.gitignore
    git init -q && save "Begin"
    git clone -q --bare . "$hub/$1.git"
    git remote add origin "$hub/$1.git"
    git fetch -q && git branch -q -u origin/main
}
# Someone else pushes to a branch, which leaves one commit to pull.
elsewhere() {
    git clone -q -b "$2" "$hub/$1.git" "$run/elsewhere"
    git -C "$run/elsewhere" commit -q --allow-empty -m "From elsewhere"
    git -C "$run/elsewhere" push -q
    rm -rf "$run/elsewhere"
    git fetch -q
}
mkdir -p "$HOME/Projects/lantern/assets"
cat >"$HOME/Projects/lantern/assets/icon.svg" <<'END'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<rect width="64" height="64" rx="14" fill="#2f6f5e"/><circle cx="32" cy="32" r="14" fill="#f3e9c6"/>
</svg>
END
begin lantern
# A history to look at: versions, a branch that is gone, some only on GitHub,
# one that was never pushed and a worktree.
day=1
grow() {
    for n in $(seq "$2"); do
        day=$((day + 1))
        export GIT_AUTHOR_DATE="2026-08-04T10:00:00 +$(printf %02d $((day % 12)))00"
        export GIT_COMMITTER_DATE="@$((1785900000 + day * 40000)) +0000"
        printf '%s, step %s\n' "$1" "$n" >>"$3"
        save "$1, step $n"
    done
}
grow "Glass" 4 CHANGES.md && git tag v0.1.0
git switch -q -c old/wick && grow "Wick" 3 wick.md
git switch -q main && grow "Handle" 2 CHANGES.md
git merge -q --no-ff -m "Merge the wick" old/wick && git branch -q -d old/wick
git switch -q -c feature/dimmer && grow "Dimmer" 5 dimmer.md
git switch -q main && grow "Oil" 6 CHANGES.md && git tag -a v0.2.0 -m "Oil"
git switch -q -c feature/solar && grow "Solar" 3 solar.md
git switch -q feature/dimmer && git merge -q -m "Merge main" main && grow "Dimmer again" 2 dimmer.md
git switch -q main && grow "Flame" 2 CHANGES.md
git push -q origin main feature/dimmer feature/solar && git branch -q -D feature/solar
git worktree add -q -b fix/flicker "$HOME/Worktrees/lantern/fix-flicker" v0.2.0
(cd "$HOME/Worktrees/lantern/fix-flicker" && grow "Flicker" 2 flicker.md && printf 'Less\n' >>flicker.md)
day=60 && grow "Paint" 3 CHANGES.md
export GIT_AUTHOR_DATE="2026-08-03T10:00:00" GIT_COMMITTER_DATE="2026-08-03T10:00:00"
mkdir -p node_modules/vite && truncate -s 48000000 node_modules/vite/bundle.js
printf 'KEY=1\n' >.env
begin tide-api
truncate -s 9000000 fixtures.bin && save "Fixtures" && git push -q
begin field-notes
printf 'Tides\n' >tides.md && save "Tides"
printf 'Wind\n' >wind.md && printf 'More\n' >>2026-12.md && save "Wind"
# One branch that fits main, and one that is in conflict with it.
git switch -q -c feature/moon && printf 'Moon\n' >moon.md && save "Moon"
printf 'New\nFull\n' >moon.md && printf 'Stars\n' >stars.md && save "Stars"
git switch -q -c feature/rewrite main~2
printf 'High water\n' >tides.md && printf 'From the west\n' >wind.md && git rm -q 2026-12.md
save "Say it in another way"
git switch -q main
elsewhere field-notes main
cd "$HOME/Projects/dotfiles" && git init -q && save "Begin"
git worktree add -q -b try/fish "$HOME/Worktrees/dotfiles/try-fish"
for name in lantern tide-api field-notes dotfiles; do
    find "$HOME/Projects/$name" -exec touch -h -t 202609020900 {} +
done
begin orbit
git switch -q -c feature/trails
cat >docs/orbits.md <<'END'
# Orbits

A trail is the last few places of a body.
END
save "Notes about trails"
git push -q -u origin feature/trails
elsewhere orbit feature/trails
sed -i '' -e 's|    pub time: f64,|    pub time: f64,\
    /// How many places a trail keeps.\
    pub trail: usize,|' -e 's|time: 0.0 }|time: 0.0, trail: 120 }|' src/lib.rs
printf '{\n  "gravity": 6.674e-11,\n  "bodies": 12\n}\n' >config.json
git add config.json
mkdir -p src/trails && printf 'pub fn fade() {}\n' >src/trails/fade.rs
printf 'pub struct Trail;\n' >src/trails/mod.rs
git rm -q --cached notes.txt && rm notes.txt
printf 'KEY=1\n' >.env
# Worktrees elsewhere: one with work in it, one that was never pushed.
git worktree add -q -b fix/gravity "$HOME/Worktrees/orbit/fix-gravity" main
git worktree add -q -b docs "$HOME/Worktrees/orbit/docs" main
cd "$HOME/Worktrees/orbit/fix-gravity"
printf 'Falling is only slow.\n' >>README.md
cd ../docs
printf 'How to look at it.\n' >docs/look.md && save "How to look"
# Nobody used these for a while either. Only docs and try/fish
# have nothing to lose.
find "$HOME/Worktrees" -exec touch -h -t 202609020900 {} +
for tree in "$HOME/Worktrees"/*/*; do
    # Or a diff writes the new dates down, and that is a use.
    git -C "$tree" update-index -q --refresh || true
done
find "$HOME/Projects"/{dotfiles,lantern,orbit}/.git/worktrees -exec touch -h -t 202609020900 {} +
