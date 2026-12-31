#!/bin/bash
# The scenes that say most about a change, into a folder of their own:
#   scripts/snap-all.sh build/snaps/before
#   … change something …
#   scripts/snap-all.sh build/snaps/after
#   scripts/snap.sh --compare build/snaps/before build/snaps/after
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:?a folder for the pictures}"
mkdir -p "$out"
"$root/scripts/snap.sh" --out "$out/themes.png" --folder Projects/orbit --theme all --both --sheet 6 --scale 1 --do select:src,README.md >/dev/null
export FOUND_SNAP_BUILT=1
shot() {
    # A few at a time: each draws with the graphics card.
    while (($(jobs -rp | wc -l) >= 5)); do sleep 0.05; done
    "$root/scripts/snap.sh" --out "$out/$1.png" "${@:2}" >/dev/null || echo "failed: $1" &
}
both=(--both --sheet 2 --scale 1)
orbit=(--folder Projects/orbit "${both[@]}")
shot list "${orbit[@]}" --do select:src,README.md
shot icons --folder Pictures/Lisbon --view icons "${both[@]}" --do select:DSC_0103.jpg
shot columns "${orbit[@]}" --view columns --do click:400,200
shot columns-file "${orbit[@]}" --view columns --do select:README.md
shot inspector "${orbit[@]}" --do select:README.md --do "run:Get Info"
shot panes "${orbit[@]}" --do "run:Two Panes"
panes=("${orbit[@]}" --do "run:Two Panes" --do go:Downloads/orbit-main --do "run:Compare Panes" --do "run:Switch Pane")
shot panes-compared "${panes[@]}"
shot panes-differences "${panes[@]}" --do "run:Select Differences"
shot panes-small "${panes[@]}" --size 640x380
shot panes-icons "${panes[@]}" --view icons
shot path-list --folder Projects/orbit/src "${both[@]}" --do "run:Neighboring Folders"
shot path-list-small --folder Projects/orbit/src/engine "${both[@]}" --size 640x380 --do "run:Two Panes" --do "run:Neighboring Folders" --do type:r
shot tabs-same-name --folder Projects/orbit/src "${both[@]}" --do "run:New Tab" --do go:Downloads/orbit-main/src --do "run:New Tab" --do go:Projects/orbit/docs
shot tabs "${orbit[@]}" --do "run:New Tab" --do "run:New Tab"
shot search "${orbit[@]}" --do key:cmd-f --do type:main
shot nothing-found "${orbit[@]}" --do key:cmd-f --do type:zzqx
shot palette "${orbit[@]}" --do "run:Command Palette"
shot palette-typed "${orbit[@]}" --do "run:Command Palette" --do type:theme
shot go "${orbit[@]}" --do "run:Go to Folder"
shot rename "${orbit[@]}" --do select:README.md --do "run:Rename"
shot batch-rename "${orbit[@]}" --do select:README.md,notes.txt,config.json --do "run:Rename"
shot delete "${orbit[@]}" --do select:notes.txt --do "run:Delete Immediately"
shot options "${orbit[@]}" --do "run:View Options"
shot shelf "${orbit[@]}" --do select:README.md,src --do "run:Add to Shelf"
shot sidebar-editor "${orbit[@]}" --do "run:Edit Sidebar"
shot toolbar-editor "${orbit[@]}" --do "run:Customize Toolbar"
shot empty --folder Documents/Travel "${both[@]}"
shot small "${orbit[@]}" --size 640x380
shot large "${orbit[@]}" --size 1700x1000
shot contrast "${orbit[@]}" --contrast --do select:README.md
for page in General Views Files Sidebar Routines Shortcuts Themes About; do shot "settings-$page" --page "$page" "${both[@]}"; done
bar='{"menu_bar":{"folders":true,"shelf":true,"pins":[{"path":"~/Projects/orbit","own":true},{"path":"~/Projects/lantern"},{"path":"~/Documents"}]}}'
shot menu-bar --page "Menu Bar" --settings "$bar" "${both[@]}" --do key:down --do key:right --do wait:300
shot menu-bar-shelf --page "Menu Bar:shelf" --settings "$bar" "${both[@]}" --do keep:Projects/orbit/README.md,Projects/orbit/src
shot menu-bar-first --page "Menu Bar" --settings '{"menu_bar":{"folders":true}}' "${both[@]}"
shot settings-routines-some --page Routines "${both[@]}" --do show:routines
for step in 0 1 2 3 4 7 8 9; do shot "intro-$step" --page "Welcome:$step" --scale 1; done
for step in 0 1 2 3 4 5 6 7 8 9 10; do
    shot "intro-dev-$step" --page "Welcome:$step" --settings '{"developer":true}' --scale 1
done
for at in 0.6 0.9 1.3 1.9 2.6; do
    shot "intro-turn-$at" --page Welcome:0 --do "show:welcome-turn-$at" --scale 1
done
wait
