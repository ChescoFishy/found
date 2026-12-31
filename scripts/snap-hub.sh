#!/bin/bash
# Puts some of the projects of scripts/snap-git.sh on a made-up GitHub: the
# folder is still where Git sends things, and snap-hub.py answers instead of gh.
set -euo pipefail
run="$1"
here="$(cd "$(dirname "$0")" && pwd)"
export HOME="$run/home" GIT_CONFIG_NOSYSTEM=1
mkdir -p "$run/bin" "$run/github.com/nightowl"
cp "$here/snap-hub.py" "$run/bin/gh" && chmod +x "$run/bin/gh"
git -C "$HOME/Projects/orbit" remote set-url origin https://github.com/someone/orbit.git
# One of somebody else, to be forked.
mv "$run/github.com/someone/tide-api.git" "$run/github.com/nightowl/tide-api.git"
git -C "$HOME/Projects/tide-api" remote set-url origin https://github.com/nightowl/tide-api.git
# GitHub keeps the commits of every pull request.
hub="$run/github.com/someone/orbit.git"
git -C "$hub" update-ref refs/pull/34/head feature/trails
tree="$(git -C "$hub" rev-parse 'main^{tree}')"
table="$(git -C "$hub" commit-tree -p main -m "Read bodies from a table" "$tree")"
git -C "$hub" update-ref refs/pull/31/head "$table"
