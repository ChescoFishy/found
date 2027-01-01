#!/bin/bash
# Things a developer does on the first day, done with keys in the made-up home.
# Each says what has to be true along the way. Nothing is drawn, no window is
# opened, and all of it takes a few seconds:
#
#   scripts/snap-tasks.sh          every task
#   scripts/snap-tasks.sh undo     those with "undo" in their name
set -uo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
only="${1:-}"
(cd "$root/app" && cargo build --quiet --locked --features snapshots --profile snap) || exit 1
export FOUND_SNAP_BUILT=1 FOUND_SNAP_LANG=en
said="$(mktemp -d)"
trap 'rm -rf "$said"' EXIT
# task NAME FOLDER STEP…
task() {
    local name="$1" folder="$2" steps=()
    shift 2
    if [[ "${1:-}" == --git ]]; then steps=(--git); shift; fi
    if [[ "${1:-}" == --hub ]]; then steps=(--hub "$2"); shift 2; fi
    if [[ "${1:-}" == --size ]]; then steps+=(--size "$2"); shift 2; fi
    if [[ "${1:-}" == --settings ]]; then steps+=(--settings "$2"); shift 2; fi
    if [[ "${1:-}" == --page ]]; then steps+=(--page "$2"); shift 2; fi
    if [[ "${1:-}" == --dev ]]; then steps+=(--settings '{"developer":true}'); shift; fi
    [[ "$name" == *"$only"* ]] || return 0
    for step in "$@"; do steps+=(--do "$step"); done
    while (($(jobs -rp | wc -l) >= 4)); do sleep 0.05; done
    {
        if "$root/scripts/snap.sh" --out - --folder "$folder" "${steps[@]}" >"$said/$name" 2>&1; then
            echo "ok      $name"
        else
            echo "FAILED  $name"
            sed 's/^/        /' "$said/$name"
            touch "$said/failed"
        fi
    } &
}
orbit=Projects/orbit
task "copied path with a line number" Projects 'clip:orbit/src/main.rs:42:7' \
    "run:Go to Copied Path" wait:80 'expect:cursor "main.rs"'
task "search keeps what was chosen" $orbit select:notes.txt key:cmd-f type:main \
    'expect:query "main"' key:escape 'expect:cursor "notes.txt"'
task "search tips keep the query and filter choice" $orbit --size 640x380 key:cmd-f type:kind: \
    wait:400 key:cmd-/ key:down key:escape 'expect:keys field 0 "kind:"' key:tab \
    'expect:query "kind:code"' key:cmd-/ type:main 'expect:query "kind:code main"' \
    key:escape 'expect:query ""' 'expect:keys files'
task "choose a kind before leaving find" $orbit --size 640x380 key:cmd-f 'type:mai kind:' \
    wait:400 key:down key:up key:enter 'expect:query "mai kind:code"' key:cmd-enter wait:600 \
    'expect:cursor "main.rs"' 'expect:query ""'
task "choose an extension with arrows" $orbit key:cmd-f type:ext: wait:300 key:down key:tab \
    'expect:query "ext:ts"' wait:500 key:down 'expect:cursor "theme.ts"'
task "show a result in its folder from the list" $orbit --size 640x380 key:cmd-f \
    'type:mai kind:code' wait:400 key:down 'expect:cursor "main.rs"' key:cmd-enter wait:400 \
    'expect:* "Projects/orbit/src"' 'expect:cursor "main.rs"' 'expect:query ""'
task "letters end with a command" $orbit type:src key:cmd-down wait:80 key:cmd-a 'expect:chosen 6'
task "arrows after the trash" Downloads key:down key:down key:cmd-backspace wait:300 \
    key:down 'expect:!cursor "orbit-main"'
task "undo says what it undoes" $orbit select:notes.txt key:cmd-u wait:300 \
    'expect:Duplicated 1 item' key:cmd-z wait:300 'expect:Undone: Duplicate'
task "undo from another tab" Downloads select:invoice-0093.pdf key:shift-cmd-s go:Documents \
    "run:Move Shelf Here" wait:300 key:cmd-t key:cmd-z wait:300 go:Downloads select:invoice-0093.pdf
task "nothing behind a sheet" $orbit select:notes.txt "run:View Options" key:cmd-backspace \
    wait:300 key:escape 'expect:panel ""' 'expect:cursor "notes.txt"' 'expect:of 16'
task "a new name counts" $orbit select:notes.txt key:enter type:zz key:cmd-f wait:300 \
    'expect:cursor "zz.txt"'
task "space closes quick look" Downloads key:down key:space "expect:preview true" \
    key:cmd-backspace wait:300 key:space "expect:preview false"
task "compare and reveal differences" Downloads/orbit-main --size 640x380 key:shift-cmd-2 go:$orbit \
    key:ctrl-cmd-c wait:100 "run:Select Differences" "expect:chosen 4" "expect:!at 0 chosen 4"
task "diff in the palette keeps the comparison" Downloads/orbit-main key:shift-cmd-2 go:$orbit \
    key:alt-cmd-k type:diff key:enter wait:300 'expect:compare true' \
    key:alt-cmd-k type:diff key:enter wait:300 'expect:compare true' 'expect:chosen 4'
task "make room for info" Projects/orbit/src --size 640x380 select:lib.rs key:cmd-i \
    'expect:sidebar false inspector true' key:cmd-i 'expect:sidebar true inspector false' \
    key:cmd-i size:980x500 'expect:sidebar true inspector true' size:640x380 key:ctrl-cmd-s \
    'expect:sidebar true inspector false' 'expect:cursor "lib.rs"'
task "info when even the files barely fit" Projects/orbit/src --size 460x380 key:cmd-i \
    'expect:Widen the window' size:640x380 'expect:!Widen the window' 'expect:inspector true'
task "right starts at the first" $orbit key:cmd-1 key:right 'expect:cursor "assets"'
task "a typed place in a new tab" $orbit "run:Go to Folder" "type:~/Downloads/invoice-0093.pdf" \
    key:cmd-enter wait:300 'expect:tab 2/2' 'expect:cursor "invoice-0093.pdf"' 'expect:panel ""'
# Found by scripts/snap-random.sh.
task "a click elsewhere ends a field" $orbit select:notes.txt key:enter click:25,286 'expect:panel ""' \
    key:cmd-f 'expect:panel "Find"' click:25,286 'expect:panel ""'
task "no archive of several folders" $orbit key:cmd-f type:o wait:600 key:down key:cmd-a \
    'offered:!Compress' offered:Copy
task "the other pane goes with its folder" $orbit key:shift-cmd-2 go: select:Projects menu:Rename type:sun \
    key:enter wait:500 'expect:"sun/orbit" of 16'
task "another tab goes with its folder" $orbit key:cmd-t go: select:Projects menu:Rename type:sun \
    key:enter wait:500 key:ctrl-tab wait:300 'expect:* "sun/orbit" of 16'
task "a pane leaves what is in the trash" $orbit key:shift-cmd-2 go: select:Projects key:cmd-backspace \
    wait:500 'expect:!Projects' key:cmd-z wait:500 'expect:!panel "Error"'
task "redo leaves the trash" $orbit key:shift-cmd-2 go: select:Projects key:cmd-backspace \
    wait:400 key:cmd-z wait:400 go:$orbit key:shift-cmd-z wait:500 'expect:!.Trash'
task "what is in the trash is deleted for good" $orbit select:notes.txt key:cmd-backspace wait:500 \
    go:.Trash wait:300 select:notes.txt key:cmd-backspace wait:300 'expect:panel "Confirm"' \
    'expect:!Moved 1 item' click:697,372 wait:600 'expect:panel ""' 'expect:* ".Trash" of 0'
task "a saved column goes with its folder" Projects "menu:as Columns" select:orbit wait:300 key:right \
    wait:300 key:cmd-t go:Projects select:orbit menu:Rename type:sun key:enter wait:500 \
    key:ctrl-tab wait:300 'expect:* "Projects/sun" of 16'
task "back skips a deleted folder" $orbit go: select:Projects key:cmd-backspace wait:500 \
    key:cmd-[ wait:300 'expect:!Projects/orbit'
task "another window goes with its folder" $orbit window:new go: select:Projects menu:Rename type:sun \
    key:enter wait:500 window:0 wait:300 'expect:* "sun/orbit" of 16'
task "a tab dragged out gets a window" $orbit "run:New Tab" wait:200 go:Downloads wait:300 'expect:tab 2/2' \
    drag:900,64,900,-90 wait:300 'expect:tab 1/1' 'expect:* "Projects/orbit"' \
    window:1 wait:300 'expect:tab 1/1' 'expect:* "Downloads"'
tabs=("run:New Tab" wait:200 go:Downloads "run:New Tab" wait:200 go:Documents wait:300 'expect:tab 3/3')
task "a tab pulled aside changes its place" $orbit "${tabs[@]}" drag:900,64,300,70 wait:300 'expect:tab 1/3' \
    'expect:* "Documents"' "run:Tab 2" wait:300 'expect:* "Projects/orbit"' "run:Tab 3" wait:300 'expect:* "Downloads"'
task "a tab pulled a little stays" $orbit "${tabs[@]}" drag:900,64,880,95 wait:300 'expect:tab 3/3' 'expect:* "Documents"'
task "a tab pulled down out of the strip gets a window" $orbit "${tabs[@]}" drag:900,64,900,400 wait:300 \
    'expect:tab 2/2' 'expect:* "Downloads"' window:1 wait:300 'expect:tab 1/1' 'expect:* "Documents"'
task "esc puts a tab back" $orbit "${tabs[@]}" hold:900,64,900,400 'expect:* "Downloads"' key:escape wait:300 \
    'expect:tab 3/3' 'expect:* "Documents"' drop:900,400 wait:300 'expect:tab 3/3' 'expect:* "Documents"'
task "a tab goes in among those of another window" $orbit "${tabs[@]}" window:new go:Pictures "run:New Tab" wait:200 \
    go:Desktop window:0 hold:900,64,900,400 pull:1500,30 pull:1750,60 wait:200 'expect:tab 2/3' drop:1750,60 wait:300 \
    'expect:tab 2/2' 'expect:* "Downloads"' window:1 wait:300 'expect:tab 2/3' 'expect:* "Documents"' \
    "run:Tab 1" wait:300 'expect:* "Pictures"' "run:Tab 3" wait:300 'expect:* "Desktop"'
task "a tab goes in where none were on show" $orbit "run:Always Show Tab Bar" "${tabs[@]}" window:new go:Pictures window:0 \
    drag:900,64,2100,20 wait:300 window:1 wait:300 'expect:tab 2/2' 'expect:* "Documents"'
task "through another window and back" $orbit "${tabs[@]}" window:new go:Pictures window:0 hold:900,64,1500,30 \
    wait:200 pull:900,60 wait:200 drop:900,60 wait:300 'expect:tab 3/3' 'expect:* "Documents"' window:1 'expect:tab 1/1'
task "the only tab goes into another window" $orbit window:new go:Pictures wait:200 \
    window:0 drag:600,64,1400,64 wait:300 window:0 wait:300 'expect:tab 1/2' 'expect:* "Projects/orbit"' \
    "run:Tab 2" wait:300 'expect:* "Pictures"' "run:New Tab" 'expect:tab 3/3'
task "esc puts the only tab back" $orbit window:new go:Pictures window:0 hold:600,64,1400,64 wait:200 key:escape \
    drop:1400,64 wait:300 'expect:tab 1/1' 'expect:* "Projects/orbit"' window:1 'expect:tab 1/1'
task "closing the window of a tab in hand" $orbit "${tabs[@]}" window:new go:Pictures window:0 hold:900,64,1500,30 \
    wait:200 key:shift-cmd-w wait:300 'expect:tab'
task "the only tab stays in its window" $orbit \
    drag:600,64,600,-90 wait:300 'expect:tab 1/1' 'expect:* "Projects/orbit"' window:1 'expect:* "Projects/orbit"'
task "found in another window" $orbit key:cmd-f type:notes wait:900 window:new go:$orbit \
    select:notes.txt key:cmd-backspace wait:900 window:0 'expect:!notes.txt'
task "no name for what moved away" $orbit select:notes.txt key:cmd-backspace "+run:Rename" wait:500 \
    'expect:panel ""'
task "a question is not covered by a name" $orbit select:notes.txt "run:Delete Immediately…" \
    "+run:New Folder" wait:500 'expect:panel "Confirm"' key:escape 'expect:panel ""'
task "the palette is not covered by a name" $orbit "run:New Folder" +key:alt-cmd-k wait:500 \
    'expect:panel "Command Palette"'
task "the last path is the one copied" $orbit select:notes.txt "run:Copy Path from Project" \
    +select:benchmark.py "+run:Copy Path from Project" wait:500 'expect:clipboard "benchmark.py"'
task "tab and return before the list" $orbit "run:Go to Folder" "type:~/Pic" +key:tab +key:enter \
    wait:500 'expect:* "Pictures"'
task "a column one went into is kept up to date" Projects "menu:as Columns" select:orbit wait:300 key:right \
    wait:300 'expect:"Projects/orbit" of 16' window:new go:$orbit "run:New File" wait:300 key:enter wait:600 \
    window:0 wait:300 'expect:"Projects/orbit" of 17'
task "a pasted name keeps its accents" Documents "select:Résumé.pdf" menu:Copy go:Desktop menu:Paste \
    wait:500 'expect:"Desktop/Résumé.pdf"'
task "a field without any room" $orbit key:shift-cmd-2 size:415x700 key:shift-cmd-g 'expect:panel "Go to Folder"'
task "a folder that is there again" Projects/later window:new go:Projects "run:New Folder" wait:500 \
    type:later key:enter wait:500 go:Projects/later "run:New File" wait:500 key:escape wait:300 \
    window:0 'expect:"Projects/later" of 1'
# Inside the files, also when the words are in quotes.
task "text in files" $orbit key:cmd-f "type:text:constant" wait:600 'expect:of 1 at' \
    key:down key:cmd-enter wait:400 'expect:/orbit/src' 'expect:cursor "lib.rs"'
task "quoted text in files" $orbit key:cmd-f 'type:text:"pull on" ext:rs' wait:600 key:down 'expect:cursor "lib.rs"'
task "a quoted filter stays literal" $orbit key:cmd-f 'type:text:"use kind:' wait:400 key:down \
    'expect:panel ""' 'expect:query "text:\"use kind:"'
task "text not typed yet" $orbit key:cmd-f "type:notes text:" wait:600 key:down 'expect:cursor "notes.txt"'
# What comes before the answer to what was typed.
task "nothing found is not everything" $orbit type:zq key:cmd-a 'expect:chosen 0'
task "return before the results" $orbit key:cmd-f type:main wait:600 key:cmd-a "type:config" \
    +key:cmd-enter wait:900 'expect:cursor "config.json"' 'expect:query ""'
task "chosen while it searches" $orbit key:cmd-f type:o +key:enter wait:900 'expect:chosen 1'
task "another folder is not compared yet" Downloads/orbit-main key:shift-cmd-2 go:$orbit \
    key:ctrl-cmd-c wait:100 go:Documents "+run:Select Differences" 'expect:!chosen 4'
task "tab before the list" $orbit "run:Go to Folder" "type:~/Projects/or" wait:200 key:cmd-a \
    "type:~/Pic" +key:tab wait:300 'expect:~/Pictures/'
# Archives, which open like folders, and what comes out of them.
packed=Public/orbit-0.4.0.zip
task "into an archive and back" Public select:orbit-0.4.0.zip key:cmd-down wait:300 \
    'expect:* "Public/orbit-0.4.0.zip" of 1' select:orbit-0.4.0 key:cmd-down wait:300 'expect:of 13' \
    key:cmd-[ wait:200 key:cmd-[ wait:300 'expect:* "Public" of 8' key:cmd-] wait:300 \
    'expect:* "Public/orbit-0.4.0.zip" of 1' key:cmd-up wait:300 'expect:cursor "orbit-0.4.0.zip"'
task "a double click goes into an archive" Public double:400,246 wait:300 'expect:* "Public/orbit-0.4.0.zip" of 1'
task "archives open in columns" Public "menu:as Columns" select:orbit-0.4.0.tar.gz wait:400 key:right \
    wait:300 'expect:* "Public/orbit-0.4.0.tar.gz" of 1' key:right wait:400 'expect:of 13'
task "a typed place in an archive" $orbit "run:Go to Folder" "type:~/$packed/orbit-0.4.0/src" key:enter \
    wait:400 'expect:* "Public/orbit-0.4.0.zip/orbit-0.4.0/src" of 6'
task "nothing changes in an archive" $packed/orbit-0.4.0 select:notes.txt 'offered:!Rename' \
    'offered:!Move to Trash' 'offered:!New Folder' 'offered:!Cut' offered:Copy key:cmd-backspace \
    'expect:Archives can only be read here' wait:300 'expect:of 13'
task "copy out of an archive" $packed/orbit-0.4.0 select:notes.txt,src key:cmd-c go:Documents/Travel \
    wait:300 key:cmd-v wait:700 'expect:"Documents/Travel" of 2' 'expect:!panel "Error"' go:Documents/Travel/src \
    wait:300 'expect:of 6' go:Documents/Travel wait:200 key:cmd-z wait:600 'expect:"Documents/Travel" of 0'
task "from an archive to the other pane" $packed/orbit-0.4.0 key:shift-cmd-2 go:Documents/Travel wait:300 \
    key:tab select:README.md key:f5 wait:700 'expect:"Documents/Travel" of 1'
task "dragged out of an archive, and nothing into it" Documents/Travel key:shift-cmd-2 go:$packed/orbit-0.4.0 \
    wait:300 drag:800,218,300,400 wait:700 'expect:"Documents/Travel" of 1' drag:300,134,800,560 wait:500 \
    'expect:"Documents/Travel" of 1' 'expect:"Public/orbit-0.4.0.zip/orbit-0.4.0" of 13'
task "extract here and undo" Public select:orbit-0.4.0.zip "menu:Extract Here" wait:700 \
    'expect:of 9' 'expect:cursor "orbit-0.4.0"' key:cmd-z wait:600 'expect:of 8'
task "extract a part beside the archive" $packed/orbit-0.4.0 select:docs "menu:Extract Here" wait:700 \
    go:Public wait:300 'expect:of 9' go:Public/docs wait:300 'expect:of 3'
task "a locked archive says so" Public/secret.zip select:README.md "menu:Extract Here" wait:700 \
    'expect:panel "Error"' key:escape go:Public wait:300 'expect:of 8'
task "part of a download comes out" Public "select:half a download.tar.gz" "menu:Extract Here" wait:700 \
    'expect:panel "Error" 2 items' key:escape wait:200 'expect:of 9'
task "no archive at all" Downloads select:dataset.zip key:cmd-down wait:400 'expect:"Downloads/dataset.zip" of 0'
task "find inside an archive" $packed key:cmd-f type:lib wait:600 key:down 'expect:cursor "lib.rs"' \
    key:cmd-a "type:text:constant" wait:700 key:down 'expect:cursor "lib.rs"' key:cmd-enter wait:400 \
    'expect:/orbit-0.4.0/src"'
task "an archive that goes away" $packed/orbit-0.4.0 window:new go:Public select:orbit-0.4.0.zip \
    key:cmd-backspace wait:900 window:0 wait:500 'expect:!orbit-0.4.0.zip'
task "a new folder beside a chosen archive" Public "menu:as Columns" select:orbit-0.4.0.zip wait:400 \
    key:shift-cmd-n wait:400 'expect:"Public" of 9' key:escape

# Three moves by hand, and then by itself.
move() { hand+=("select:$1" "run:Move to Other Pane" wait:300); }
hand=(save:Downloads/invoice-0094.pdf save:Downloads/invoice-0095.pdf "run:Two Panes" go:Documents/Invoices
    "run:Switch Pane" wait:200)
move invoice-0093.pdf
move invoice-0094.pdf
twice=("${hand[@]}")
move invoice-0095.pdf
offer='expect:offers Always move invoice-*.pdf from “Downloads” to “Invoices”?'
arrive=(wait:900 wait:900 wait:900 wait:900)
one='expect:says "A routine moved “invoice-0096.pdf” to “Invoices”" with undo'
task "a habit is offered as a routine" Downloads "${twice[@]}" 'expect:!offers' select:dataset.zip \
    "${hand[@]:12:3}" "$offer" 'expect:keys files' 'expect:panel ""' "run:Not Now" 'expect:!offers'
task "a move that was undone is no habit" Downloads "${twice[@]}" key:cmd-z wait:300 \
    save:Downloads/invoice-0096.pdf wait:300 select:invoice-0096.pdf "run:Move to Other Pane" wait:300 \
    'expect:!offers'
task "an offer goes when the move is undone" Downloads "${hand[@]}" "$offer" key:cmd-z wait:300 'expect:!offers'
task "a routine moves what arrives and undo keeps it" Downloads "${hand[@]}" "run:Create Routine" wait:300 \
    save:Downloads/invoice-0096.pdf save:Downloads/dataset-2.zip "${arrive[@]}" "$one" "run:Undo" wait:300 \
    "${arrive[@]}" 'expect:!A routine' select:invoice-0096.pdf select:dataset-2.zip
task "nothing moves before a routine is accepted" Downloads "${hand[@]}" "$offer" save:Downloads/invoice-0096.pdf \
    "${arrive[@]}" "$offer" select:invoice-0096.pdf "run:Not Now" save:Downloads/invoice-0097.pdf \
    "${arrive[@]}" 'expect:!A routine' select:invoice-0096.pdf,invoice-0097.pdf 'expect:chosen 2'
task "a routine that is turned off moves nothing" Downloads "${hand[@]}" "run:Create Routine" wait:300 \
    "run:Routines" wait:300 window:1 'expect:* ""' click:564,295 wait:300 window:0 \
    save:Downloads/invoice-0096.pdf "${arrive[@]}" 'expect:!A routine' select:invoice-0096.pdf
task "two windows and one routine" Downloads "${hand[@]}" "run:Create Routine" window:new wait:300 \
    save:Downloads/invoice-0096.pdf "${arrive[@]}" 'expect:!A routine' window:0 "$one" \
    'expect:"Documents/Invoices" of 5'
task "a routine follows a folder that gets a new name" Downloads "${hand[@]}" "run:Create Routine" wait:300 \
    go:Documents select:Invoices "run:Rename" key:cmd-a type:Bills key:enter wait:400 go:Downloads \
    save:Downloads/invoice-0096.pdf "${arrive[@]}" 'expect:“invoice-0096.pdf” to “Bills”'
task "a routine pauses without its folder" Downloads "${hand[@]}" "run:Create Routine" wait:300 \
    go:Documents select:Invoices "run:Move to Trash" "${arrive[@]}" "${arrive[@]}" \
    'expect:says "The routine for invoice-*.pdf is paused. The folder “Invoices” is not there."' \
    go:Downloads save:Downloads/invoice-0096.pdf "${arrive[@]}" select:invoice-0096.pdf \
    key:cmd-z wait:300 "${arrive[@]}" "$one"
# Commands of a project. Only these really run something.
FOUND_SNAP_RUNS=1 task "run and stop a project" $orbit menu:Run 'expect:panel "Set Up Run and Build"' \
    key:cmd-a "type:echo here; sleep 20" key:enter wait:200 'expect:panel ""' 'offered:!Stop' \
    select:src menu:Run wait:900 offered:Stop go:$orbit/src offered:Stop go:Downloads 'offered:!Stop' \
    go:$orbit menu:Stop wait:900 'offered:!Stop' "offered:Show Output"
FOUND_SNAP_RUNS=1 task "a build that fails says so" $orbit menu:Build key:cmd-a "type:exit 3" \
    key:enter wait:200 menu:Build wait:1500 'expect:built' 'offered:!Stop'
FOUND_SNAP_RUNS=1 task "commands follow a renamed project" Projects select:orbit menu:Run key:cmd-a \
    "type:sleep 20" key:enter wait:200 select:orbit key:enter key:cmd-a type:orbit2 key:enter wait:500 \
    select:orbit2 menu:Run wait:900 'expect:panel ""' offered:Stop
task "projects open in the pane and remember the filter" Documents --git wait:1500 \
    run:Projects wait:350 'expect:of 5' 'expect:panel "Find"' type:feature wait:400 'expect:of 1' \
    key:enter wait:350 'expect:* "Projects/orbit"' key:cmd-[ wait:350 'expect:query "feature"' \
    key:cmd-[ wait:300 'expect:* "Documents" of 10' 'expect:query ""'
task "a project opens to its places and closes again" Documents --git wait:1500 \
    run:Projects wait:350 click:318,250 wait:350 'expect:of 8' click:318,250 wait:350 'expect:of 5' \
    click:350,250 key:right wait:350 'expect:of 8' key:down key:down key:down 'expect:cursor "fix-gravity"' \
    key:left 'expect:cursor "orbit"' key:down key:left key:left wait:350 'expect:of 5' \
    double:350,250 wait:350 'expect:of 8' 'expect:"Documents"' double:350,250 wait:350 'expect:of 5'
task "projects stay open on the way back and a worktree is found alone" Documents --git wait:1500 \
    run:Projects wait:350 click:318,250 wait:350 click:330,306 key:cmd-down wait:400 \
    'expect:* "Worktrees/orbit/docs"' key:cmd-[ wait:400 'expect:of 8' click:330,278 key:cmd-down wait:400 \
    'expect:* "Projects/orbit"' key:cmd-[ wait:400 key:cmd-f type:gravity wait:400 'expect:of 1'
task "the welcome finds the projects and lets one take some out" . --git --page Welcome:9 --dev \
    key:enter wait:200 'expect:welcome dev 10 found 0' key:enter wait:900 \
    'expect:found 5 chosen 5 done true' key:space 'expect:chosen 4' key:down key:space \
    'expect:chosen 3' key:up key:space 'expect:chosen 4'
task "the welcome asks who is a developer and goes on from there" . --page Welcome:0 \
    'expect:welcome usual 0' click:530,553 wait:100 'expect:welcome dev 0' key:right \
    'expect:welcome dev 1' key:left click:530,553 wait:100 'expect:welcome usual 0'
task "the usual welcome has no steps about projects" . --page Welcome:4 key:right \
    'expect:welcome usual 7' key:left 'expect:welcome usual 4' key:right key:right key:right \
    'expect:welcome usual 9'
task "the welcome goes on and back with the arrows" . --page Welcome:0 --dev key:right key:right \
    'expect:welcome dev 2' key:left 'expect:welcome dev 1' click:160,300 'expect:welcome dev 5' \
    click:960,576 'expect:welcome dev 6'
task "finding projects by itself starts at once" . --git --page Welcome:find wait:900 \
    'expect:found 5 chosen 5' click:780,120 'expect:chosen 0' click:780,120 'expect:chosen 5'
task "what was taken out of the found projects is not listed" Documents --git wait:2500 \
    run:Projects wait:400 'expect:lantern' show:projects-found wait:900 'expect:!lantern' \
    "run:Show Hidden Projects" wait:300 'expect:lantern'
map=(--git --size 1240x760 wait:2500 run:Projects wait:400 select:lantern "run:Get Info" wait:900)
task "the map of a project tells about what is clicked" Documents "${map[@]}" \
    'expect:map Both of 10 nodes 9 edges' click:890,340 wait:600 'expect:picked 6 +5 -0' \
    click:890,302 wait:600 'expect:picked 1 +1 -0' click:890,302 'expect:picked 0'
task "the map shows what is here, there or both" Documents "${map[@]}" \
    click:825,201 wait:300 'expect:map Local of 8 nodes' click:874,201 wait:300 'expect:map Global of 8 nodes' \
    click:922,201 wait:300 'expect:map Both of 10 nodes' click:1207,201 wait:300 'expect:of 9 nodes' \
    click:1184,201 wait:300 'expect:map Both'
task "the map is moved and zoomed" Documents "${map[@]}" \
    'expect:at 0,0 zoom 0.90' drag:1150,600,1060,555 'expect:at 100,50' 'expect:picked 0' \
    wheel:1000,500,-90 'expect:at 100,150' click:1207,686 'expect:zoom 1.1' click:1143,686 'expect:zoom 0.90' \
    click:1118,686 'expect:zoom 0.53' click:1175,686 'expect:zoom 1.00'
task "the contents of a project instead of its map" Documents "${map[@]}" \
    click:929,162 wait:300 'expect:!map Both' click:816,162 wait:300 'expect:map Both'
task "the history tab compares commits on local and remote branches" Documents "${map[@]}" \
    click:862,162 wait:500 'expect:history Paint, step 3 files 1 no preview' \
    click:855,538 wait:450 'expect:history Paint, step 3 file CHANGES.md +1 -0' \
    click:855,280 wait:500 'expect:history Paint, step 2 files 1 no preview' \
    click:870,195 pick:fix/flicker wait:500 'expect:history Flicker, step 2 files 1 no preview' \
    click:855,538 wait:450 'expect:history Flicker, step 2 file flicker.md +1 -0' \
    click:870,195 pick:origin/feature/solar wait:500 'expect:history Solar, step 3 files 1 no preview' \
    click:855,538 wait:450 'expect:history Solar, step 3 file solar.md +1 -0' \
    click:816,162 wait:300 'expect:map Both'
task "the history tab opens a file only on request" Documents "${map[@]}" \
    select:orbit wait:600 click:862,162 wait:500 'expect:history Notes about trails files 1 no preview' \
    click:855,280 wait:500 'expect:history Begin files 26 no preview' \
    click:845,588 wait:500 'expect:history Begin file Cargo.toml +4 -0' \
    click:1191,395 wait:250 'expect:floating Some(Files)' \
    click:845,604 wait:500 'expect:history Begin file src/lib.rs +57 -0' \
    key:escape 'expect:floating None' click:1191,545 wait:250 'expect:floating Some(Diff)' \
    click:1211,120 'expect:floating None' 'expect:history Begin file src/lib.rs +57 -0' \
    click:1216,545 wait:400 'expect:history Begin files 26 no preview'
task "the history tab keeps commits open while files and diffs can fold or disappear" Documents "${map[@]}" \
    click:862,162 wait:500 click:1216,198 wait:300 'expect:closed [false, false, false] hidden [false, false, true]' \
    click:805,510 wait:400 'expect:closed [false, true, false]' \
    click:1216,689 wait:400 'expect:hidden [false, true, true]' \
    click:854,231 wait:400 'expect:hidden [false, false, true]' \
    click:855,538 wait:500 click:805,545 wait:400 'expect:closed [false, false, true]' \
    click:1216,689 wait:400 'expect:hidden [false, false, true]'
task "the history tab resizes the sections and resets the dividers" Documents "${map[@]}" \
    click:862,162 wait:500 click:855,538 wait:500 drag:1010,374,1010,326 drag:1010,524,1010,581 \
    'expect:weights [23, 61, 16]' click:1191,603 wait:220 'expect:floating Some(Diff)' \
    key:escape 'expect:floating None weights [23, 61, 16]' \
    double:1010,326 'expect:weights [40, 24, 36]'
task "project contents preview opens below the list and reveals a file" Documents "${map[@]}" \
    select:orbit wait:600 click:929,162 wait:400 click:850,478 wait:500 \
    'expect:contents preview README.md text true large false' \
    click:1189,405 wait:400 'expect:contents preview README.md text true large true' \
    click:1215,198 wait:400 'expect:!contents preview' \
    right:850,347 'pick:Show in Its Folder' wait:500 'expect:cursor "Cargo.toml"'
task "history files have a right-click menu and text files can be edited and saved" Documents "${map[@]}" \
    select:orbit wait:600 click:862,162 wait:500 click:855,280 wait:500 \
    right:845,588 wait:300 'pick:Show in Its Folder' wait:500 'expect:cursor "Cargo.toml"' \
    click:1185,172 wait:400 'expect:editing Cargo.toml dirty false' \
    key:cmd-down key:enter 'type:# saved' wait:200 'expect:editing Cargo.toml dirty true' \
    key:cmd-s wait:400 'expect:editing Cargo.toml dirty false' \
    key:escape wait:250 'expect:!editing Cargo.toml'
task "history file changes can be edited directly with the pencil button" Documents "${map[@]}" \
    click:862,162 wait:500 click:855,538 wait:500 \
    'expect:history Paint, step 3 file CHANGES.md +1 -0' \
    click:1165,545 wait:400 'expect:editing CHANGES.md' \
    key:cmd-down key:enter 'type:edited from history' wait:200 \
    key:cmd-s wait:400 key:escape wait:300 'expect:!editing CHANGES.md'
task "map commits wing opens a commit directly in history" Documents "${map[@]}" \
    click:890,340 wait:600 'expect:picked 6 +5 -0' \
    click:1040,306 wait:600 'expect:history Wick, step 3 files 1 no preview'
columns=(--git --size 1240x760 wait:2500 run:Projects wait:400)
task "a column of projects is made narrower and wider" Documents "${columns[@]}" \
    'expect:shows Branch 200, Changes 172, Location 200, Date Modified 160, Size 80, Kind 140' \
    drag:390,132,370,132 'expect:shows Branch 200, Changes 172, Location 200, Date Modified 160, Size 80' \
    'expect:name 180' drag:570,132,530,132 'expect:shows Branch 160, Changes 172, Location 200' 'expect:name 180' \
    drag:702,132,662,132 'expect:shows Branch 160, Changes 132, Location 200, Date Modified 160, Size 80' \
    drag:530,132,800,132 'expect:shows Branch 430, Changes 132, Location 200, Date Modified 160, Size 80' \
    'expect:name 180' \
    go:Documents wait:300 'expect:shows Date Modified 160, Size 80, Kind 140' \
    window:new go:Documents run:Projects wait:400 'expect:Branch 430, Changes 132, Location 200' 'expect:name 180'
task "columns of projects are dragged in a narrow pane too" Documents "${columns[@]}" key:escape \
    "run:Two Panes" wait:300 run:Projects wait:400 'expect:shows Branch 113.3, Changes 104, Location' \
    drag:967,132,997,132 'expect:shows Branch 113.3, Changes 104, Location' 'expect:name 290' \
    drag:1110,132,1080,132 'expect:shows Branch 83, Changes 104, Location' 'expect:name 290' \
    drag:1120,132,1020,132 wait:200 'expect:shows Changes 104, Branch 83, Location' \
    'expect:shows Date Modified 160, Size 80, Kind 140 by'
wide='{"base":{"columns":[{"field":1,"width":160,"on":true},{"field":2,"width":160,"on":true},{"field":5,"width":160,"on":true},{"field":6,"width":90,"on":true},{"field":3,"width":90,"on":true},{"field":4,"width":140,"on":true}]}}'
task "a list with many columns scrolls to the side" $orbit --size 900x420 --settings "$wide" \
    'expect:Most Opened 90, Size 90, Kind 140' 'expect:side 0 of 352' wheel:600,250,0,-250 wait:100 \
    'expect:side 250 of 352' wheel:600,100,0,-500 wait:100 'expect:side 352 of 352' \
    wheel:600,250,-60 wait:100 'expect:side 352 of 352' wheel:600,250,0,900 wait:100 'expect:side 0 of 352' \
    drag:300,382,2000,382 wait:100 'expect:side 352 of 352' 'expect:chosen 0' go:Documents wait:200 \
    'expect:side 0 of' key:cmd-[ wait:200 'expect:side 352 of 352' size:1500x420 wait:100 'expect:side 0 of 0'
task "a column is dragged where the list is scrolled to" $orbit --size 900x420 --settings "$wide" \
    wheel:600,250,0,-250 wait:100 drag:662,100,642,100 wait:100 \
    'expect:Recently Opened 140, Most Opened 90' 'expect:side 250 of 332' drag:642,100,682,100 wait:100 \
    'expect:Recently Opened 180, Most Opened 90' 'expect:side 250 of 372'
task "a column gets narrower at the end of a scrolled list" $orbit --size 900x420 --settings "$wide" \
    wheel:600,250,0,-500 wait:100 'expect:side 352 of 352' hold:561,100,531,100 'expect:Recently Opened 130' \
    'expect:side 352 of 352' 'expect:spare 30'
task "columns of a folder leave room after them and take it back" $orbit --size 1240x760 \
    drag:841,100,741,100 'expect:Date Modified 160, Size 80, Kind 140' 'expect:side 0 of 0 name 550 spare 100' \
    drag:901,100,871,100 'expect:Date Modified 130, Size 80, Kind 140' 'expect:name 550 spare 130' \
    drag:1091,100,1141,100 'expect:Date Modified 130, Size 80, Kind 190' 'expect:name 550 spare 80' \
    window:new go:$orbit 'expect:Date Modified 130, Size 80, Kind 190' 'expect:spare 80' \
    size:1140x760 wait:100 'expect:name 450 spare 80' size:1240x760 wait:100 'expect:name 550 spare 80'
task "the place of what was found has an edge too" $orbit --size 1240x760 key:cmd-f type:o wait:600 \
    'expect:shows Location 200, Date Modified 160' drag:841,132,811,132 \
    'expect:shows Location 170, Date Modified 160, Size 80, Kind 140'
task "an edge of projects stays below the pointer where they need more room" Documents --git --size 1081x662 \
    wait:2500 run:Projects wait:400 'expect:side 0 of 232' drag:587,132,627,132 \
    'expect:Branch 231, Changes 172, Location' 'expect:side 0 of 272' drag:627,132,587,132 \
    'expect:Branch 191, Changes 172, Location' 'expect:side 0 of 232'
task "the narrowest Changes column follows the signs in filtered projects" Documents --git --size 1410x490 \
    wait:2500 run:Projects wait:400 drag:810,132,630,132 wait:150 'expect:Changes 83, Location' \
    type:docs wait:500 'expect:projects docs' 'expect:Changes 20, Location' \
    key:cmd-a key:backspace wait:500 'expect:Changes 83, Location'
task "projects scroll sideways over rows, headers and blank space" Documents --git --size 1081x662 \
    wait:2500 run:Projects wait:400 'expect:side 0 of 232' wheel:600,250,0,-80 wait:100 \
    'expect:side 80 of 232' wheel:600,132,0,60 wait:100 'expect:side 20 of 232' \
    wheel:600,500,0,-350 wait:100 'expect:side 232 of 232' wheel:600,250,0,350 wait:100 'expect:side 0 of 232'
task "reading projects again does not undo a drag" Documents --git --size 1081x662 \
    wait:2500 run:Projects wait:400 hold:587,132,547,132 'expect:Branch 151, Changes 172, Location' \
    "+run:Refresh Projects" wait:1500 'expect:Branch 151, Changes 172, Location'
task "a column of projects goes to another place" Documents "${columns[@]}" \
    drag:640,132,430,132 wait:200 'expect:shows Changes 172, Branch 200, Location 200' \
    drag:1180,132,430,132 wait:200 'expect:shows Size 80, Changes 172, Branch 200, Location 200' \
    drag:430,132,1100,132 wait:200 'expect:shows Changes 172, Branch 200, Location 200, Date Modified 160, Size 80' \
    go:Documents wait:300 'expect:shows Date Modified 160, Size 80, Kind 140'
task "columns of projects are hidden and shown" Documents "${columns[@]}" \
    right:640,132 wait:100 pick:Branch wait:200 'expect:shows Changes 172, Location 200' \
    right:640,132 wait:100 "pick:Date Modified" wait:200 right:640,132 wait:100 pick:Size wait:200 \
    right:640,132 wait:100 pick:Kind wait:200 'expect:shows Changes 172, Location 200 by' \
    right:640,132 wait:100 "pick:Most Opened" wait:200 'expect:shows Changes 172, Location 200, Most Opened 90 by' \
    right:640,132 wait:100 pick:Branch wait:200 'expect:shows Branch 200, Changes 172, Location 200, Most Opened 90 by' \
    go:Documents wait:300 'expect:shows Date Modified 160, Size 80, Kind 140 by'
task "projects are sorted by what changed and back" Documents "${columns[@]}" \
    'expect:projects dotfiles field-notes lantern orbit tide-api' \
    click:640,132 wait:300 'expect:Size 80, Kind 140 by Some(("Changes", false))' \
    'expect:projects orbit lantern field-notes dotfiles tide-api' \
    click:640,132 wait:300 'expect:projects dotfiles tide-api field-notes lantern orbit' \
    click:250,132 wait:300 'expect:projects dotfiles field-notes lantern orbit tide-api' click:250,132 wait:300 \
    'expect:projects tide-api orbit lantern field-notes dotfiles' \
    click:430,132 wait:300 'expect:projects orbit dotfiles' click:1185,132 wait:300 'expect:projects orbit lantern tide-api field-notes dotfiles' \
    "menu:Project Order" wait:300 'expect:Size 80, Kind 140 by None' 'expect:projects dotfiles field-notes lantern' \
    go:Documents wait:300 'expect:Kind 140 by Some(("Name", true))' 'offered:!Changes' 'offered:Folders First'
task "worktrees stay below their project in every order" Documents "${columns[@]}" \
    click:233,250 wait:350 click:640,132 wait:300 'expect:projects orbit orbit docs fix-gravity lantern' \
    click:640,132 wait:300 'expect:lantern orbit orbit docs fix-gravity'
task "a folder and the projects are sorted apart" Documents "${columns[@]}" \
    menu:Changes wait:300 'expect:panel "Find"' 'expect:by Some(("Changes", false))' go:Documents wait:300 \
    menu:Size wait:300 'expect:by Some(("Size", false))' run:Projects wait:400 \
    'expect:by Some(("Changes", false))' 'expect:projects orbit lantern'
task "only projects with something to do" Documents "${columns[@]}" \
    click:959,101 wait:100 "pick:To Push" wait:400 'expect:query "git:push"' 'expect:projects field-notes' \
    click:959,101 wait:100 pick:All wait:400 'expect:query ""' 'expect:of 5' \
    click:959,101 wait:100 pick:Clean wait:400 'expect:query "git:clean"' 'expect:projects dotfiles' \
    click:959,101 wait:100 "pick:With Changes" wait:400 'expect:query "git:changed"' 'expect:projects' \
    click:959,101 wait:100 "pick:With Changes" wait:400 'expect:query ""' 'expect:of 5'
task "All clears project filters and keeps the search" Documents "${columns[@]}" \
    'type:orbit git:clean' wait:400 'expect:of 0' \
    click:959,101 wait:100 pick:All wait:400 'expect:query "orbit"' 'expect:projects orbit'
task "the counts over the projects lose their words one by one from the end" Documents "${columns[@]}" \
    'expect:counts in words 6' size:1050x760 wait:300 'expect:counts in words 5' \
    size:1010x760 wait:300 'expect:counts in words 4' size:950x760 wait:300 'expect:counts in words 3' \
    size:890x760 wait:300 'expect:counts in words 2' size:830x760 wait:300 'expect:counts in words 1' \
    size:770x760 wait:300 'expect:counts in words 0' size:1240x760 wait:300 'expect:counts in words 6'
task "projects can go back while filtering" Documents --git wait:1500 \
    run:Projects type:feature wait:400 key:cmd-[ wait:350 'expect:* "Documents" of 10' 'expect:panel ""'
task "projects are a place to go back and forward to" Documents --git wait:1500 \
    run:Projects wait:350 type:lantern wait:400 key:enter wait:350 'expect:* "Projects/lantern"' \
    key:cmd-[ wait:350 'expect:query "lantern"' key:cmd-[ wait:300 'expect:* "Documents" of 10' \
    offered:Forward key:cmd-] wait:350 'expect:projects lantern' 'expect:query "lantern"' \
    offered:Forward key:cmd-] wait:350 'expect:* "Projects/lantern"' 'offered:!Forward'
task "leaving projects with escape is a step back" Documents --git wait:1500 \
    run:Projects wait:350 key:escape wait:300 'expect:* "Documents" of 10' key:cmd-] wait:350 \
    'expect:projects dotfiles' 'offered:!Forward'
task "the project one is in is opened from projects" Projects/orbit --git wait:1500 \
    run:Projects wait:350 type:feature wait:400 key:enter wait:350 'expect:query ""' \
    key:cmd-[ wait:350 'expect:query "feature"' key:cmd-[ wait:300 'expect:* "Projects/orbit" of' \
    'expect:query ""' 'offered:!Back'
task "back from projects shows the search it was opened from" Documents --git wait:1500 \
    key:cmd-f type:pdf wait:400 key:down run:Projects wait:350 'expect:of 5' key:cmd-[ wait:400 \
    'expect:query "pdf"' key:cmd-] wait:350 'expect:projects dotfiles'
task "shift chooses all rows of the sidebar between two" Documents shift-click:58,228 \
    'expect:marked Documents, Downloads, Pictures' 'expect:* "Documents" of' shift-click:58,144 \
    'expect:marked Desktop, Documents' right:58,144 "pick:Copy Paths" wait:100 'expect:Desktop\n' \
    'expect:/Documents"' key:escape 'expect:!marked' 'expect:* "Documents" of'
task "command chooses rows of the sidebar that are apart" Documents cmd-click:58,116 cmd-click:58,200 \
    cmd-click:58,172 'expect:, Downloads' 'expect:!marked Documents' 'expect:!, Documents' 'expect:tab 1/1' \
    right:58,200 "pick:Remove from Sidebar" wait:300 click:58,116 wait:300 'expect:* "Desktop" of' \
    click:58,172 wait:300 'expect:* "Pictures" of' key:cmd-z wait:300 click:58,172 wait:300 'expect:* "Documents" of'
task "several rows of the sidebar open in tabs" Documents cmd-click:58,200 right:58,172 \
    "pick:Open in New Tabs" wait:300 'expect:tab 2/3' 'expect:* "Documents" of' 'expect:!marked'
task "a right click beside what is chosen is about that row" Documents cmd-click:58,200 right:58,228 \
    'expect:!marked' "pick:Open in New Tab" wait:300 'expect:tab 2/2' 'expect:* "Pictures" of'
task "a click lets go of what is chosen in the sidebar" Documents cmd-click:58,200 'expect:marked' \
    click:600,500 'expect:!marked' cmd-click:58,200 'expect:marked' click:58,228 wait:300 'expect:!marked' \
    'expect:* "Pictures" of'
task "rows chosen in the sidebar are dragged together" Documents cmd-click:58,228 'expect:marked Documents, Pictures' \
    drag:58,228,58,84 wait:300 click:58,88 wait:300 'expect:* "Documents" of' click:58,116 wait:300 \
    'expect:* "Pictures" of' key:cmd-z wait:300 click:58,144 wait:300 'expect:* "Desktop" of'
task "several projects are hidden from the sidebar" Documents --git wait:1500 click:600,600 \
    key:escape cmd-click:60,416 cmd-click:58,172 cmd-click:60,472 'expect:marked project' \
    right:60,472 wait:200 "pick:Hide Projects" wait:300 run:Projects wait:300 'expect:projects field-notes orbit tide-api'
task "projects move with their section and independently" Documents --git wait:1500 \
    drag:45,391,55,268 wait:350 drag:65,376,54,293 wait:350 click:58,293 wait:500 \
    'expect:* "Projects/orbit"'
task "the projects heading folds and has its own buttons" Documents --git wait:1500 \
    click:40,391 wait:400 click:58,500 wait:300 'expect:* "Documents" of 10' \
    click:40,391 wait:400 click:148,391 wait:400 'expect:panel "Find"' 'expect:of 5' key:cmd-[ wait:300 \
    click:170,391 wait:200 "pick:Clone Repository…" wait:300 'expect:panel "Git Form"' key:escape wait:200 \
    click:58,500 wait:400 'expect:* "Projects/orbit"'
task "projects can be added again after hiding" Documents --git wait:1500 \
    right:60,500 wait:200 "pick:Hide Project" wait:300 run:Projects wait:300 'expect:of 4' \
    add:Projects/orbit wait:900 'expect:of 5' 'expect:is in Projects' \
    add:Documents wait:500 'expect:No Git repositories in “Documents”'
task "projects use the selected checkout for Git" Documents --git wait:1500 \
    run:Projects 'offered:!Open in Editor' type:feature wait:400 key:down 'offered:Open in Editor' \
    'offered:!Stage Selection' 'menu:Git Changes' 'expect:panel "Git Changes"'
task "a click beside Git closes it but keeps a message" $orbit --git wait:1500 \
    "run:Git Changes" wait:300 click:500,400 wait:200 'expect:panel "Git Changes"' click:1000,500 wait:200 \
    'expect:panel ""' "run:Git History" wait:300 click:1000,500 wait:200 'expect:panel ""' \
    "run:Commit Staged…" wait:300 click:1000,500 wait:200 'expect:panel "Git Form"'
task "only what changed and back" $orbit --git wait:1500 wait:300 "run:Show Only Changes" wait:500 \
    key:cmd-a 'expect:chosen 4' "run:Show Only Changes" wait:500 key:cmd-a 'expect:chosen 15'
task "find what changed" $orbit --git wait:1500 wait:300 key:cmd-f 'type:git:changed lib' wait:600 \
    key:enter 'expect:cursor "lib.rs"' key:escape 'expect:query ""'
# With a made-up GitHub, where what is changed stays changed.
github=(--hub on --size 1240x760 wait:2500 run:Projects wait:400 select:orbit "run:Get Info" wait:900)
task "pull requests are listed, opened and left" Documents "${github[@]}" \
    'offered:Pull Requests' 'offered:Issues' 'offered:Fork…' 'offered:!Publish to GitHub…' \
    "run:Pull Requests" wait:1500 'expect:github Pull Open rows #34 Open, #33 Open' 'expect:#29 Draft' \
    show:github-34 wait:1500 'expect:open #34 Some((Open, 3))' key:escape wait:200 'expect:!open #34' \
    run:Issues wait:1500 'expect:github Issue Open rows #35 Open'
task "a merge asks first and return does not do it" Documents "${github[@]}" \
    "run:Pull Requests" wait:1500 show:github-34 wait:1500 show:github-merge wait:300 \
    'expect:sheet "Merge this pull request?"' key:enter wait:500 'expect:sheet "Merge this pull request?"' \
    'expect:rows #34 Open' show:github-squash "run:GitHub Go" wait:1200 'expect:panel ""' \
    'expect:Merged on GitHub' wait:1500 'expect:rows #33 Open' 'expect:open #34 Some((Merged'
task "a pull request with conflicts can not be merged" Documents "${github[@]}" \
    "run:Pull Requests" wait:1500 show:github-33 wait:1500 show:github-merge wait:300 "run:GitHub Go" wait:900 \
    'expect:sheet "Merge this pull request?" busy false' 'expect:rows #34 Open, #33 Open'
task "an issue is written, kept while away and sent once" Documents "${github[@]}" \
    run:Issues wait:1500 show:github-issue wait:300 'expect:keys field 2' "run:GitHub Go" wait:300 \
    'expect:sheet "New Issue" busy false' 'type:Rings of Saturn' key:tab type:They key:enter type:spin \
    key:escape wait:300 'expect:panel ""' show:github-issue wait:300 'expect:"Rings of Saturn"' \
    "run:GitHub Go" wait:1200 'expect:Issue #36 created' wait:1500 'expect:rows #36 Open' \
    show:github-comment wait:300 type:Agreed "run:GitHub Go" wait:2500 'expect:open #36 Some((Open, 1))' \
    show:github-close wait:300 "run:GitHub Go" wait:2500 'expect:open #36 Some((Completed, 1))'
task "a branch that has a pull request gets no second one" Documents "${github[@]}" \
    "run:Pull Requests" wait:1500 show:github-pull wait:1500 'expect:sheet "New Pull Request"' \
    'type:Again' "run:GitHub Go" wait:900 'expect:sheet "New Pull Request" busy false' 'expect:rows #34 Open'
task "a branch is pushed before its pull request, only when asked" Worktrees/orbit/docs --hub on \
    --size 1240x760 wait:2500 "run:Pull Requests" wait:1500 show:github-pull wait:1500 \
    "run:GitHub Go" wait:500 'expect:sheet "New Pull Request" busy false' click:393,429 wait:500 \
    'expect:panel "Git Form"' "run:Git Apply" wait:3000 'expect:sheet "New Pull Request" busy false' \
    "run:GitHub Go" wait:1200 'expect:Pull request #36 created' wait:1500 'expect:rows #36 Open'
task "the branch of a pull request is checked out" Documents "${github[@]}" \
    "run:Pull Requests" wait:1500 show:github-31 wait:1500 show:github-checkout wait:300 \
    'expect:sheet "Check out this branch?"' "run:GitHub Go" wait:1500 'expect:“pr/31” is checked out'
for state in signed-out:SignedOut missing:Missing offline:Offline limited:Limited hidden:Hidden; do
    task "GitHub that says ${state%:*}" Documents --hub "${state%:*}" "${github[@]:2}" \
        "run:Pull Requests" wait:1500 "expect:trouble ${state#*:}"
done
task "a new project is published" Documents --hub on --size 1240x760 wait:2500 run:Projects wait:400 \
    "menu:New Project…" wait:300 'expect:sheet "New Project"' type:moon-base show:github-publish wait:1500 \
    "run:GitHub Go" wait:3500 'expect:over "someone/moon-base is on GitHub."' 'expect:Upload the branch “main”'
task "a name that is taken leaves the project and goes on" Documents --hub on --size 1240x760 wait:2500 \
    run:Projects wait:400 "menu:New Project…" wait:300 type:taken show:github-publish wait:1500 \
    "run:GitHub Go" wait:3000 'expect:sheet "Publish to GitHub" busy false' 'expect:name already exists' \
    key:cmd-a type:free "run:GitHub Go" wait:3000 'expect:over "someone/free is on GitHub."'
task "a project without a remote is published" Documents --hub on --size 1240x760 wait:2500 run:Projects \
    wait:400 select:dotfiles 'offered:Publish to GitHub…' 'offered:!Fork…' "menu:Publish to GitHub…" wait:1500 \
    'expect:sheet "Publish to GitHub"' "run:GitHub Go" wait:3000 'expect:over "someone/dotfiles is on GitHub."' \
    key:escape wait:900 select:dotfiles 'offered:!Publish to GitHub…'
task "a fork is cloned, or used in this checkout" Documents --hub on --size 1240x760 wait:2500 run:Projects \
    wait:400 select:tide-api 'menu:Fork…' wait:1500 'expect:sheet "Fork"' show:github-point \
    "run:GitHub Go" wait:4000 'expect:now belongs to your fork someone/tide-api'
task "a fork can stay on this mac, also without a login" Documents --hub signed-out --size 1240x760 wait:2500 \
    run:Projects wait:400 select:tide-api 'menu:Fork…' wait:1500 'expect:sheet "Fork"' "run:GitHub Go" wait:300 \
    'expect:sheet "Fork" busy false' show:github-publish wait:300 key:cmd-a type:my-tide "run:GitHub Go" wait:3000 \
    'expect:panel ""' 'expect:* "Developer/my-tide"' 'offered:Publish to GitHub…' 'offered:!Fork…' \
    run:Push wait:300 'expect:panel "Git Form"' "run:Git Apply" wait:900 'expect:panel "Error" Push'
task "one's own repository goes to an organization" Documents --hub on --size 1240x760 wait:2500 \
    run:Projects wait:400 select:orbit 'menu:Fork…' wait:1500 'expect:sheet "Fork"' "run:GitHub Go" wait:4000 \
    'expect:over "Your fork orbit-club/orbit is in ~/Developer/orbit."'
pins='{"menu_bar":{"folders":true,"shelf":true,"pins":[{"path":"~/Projects/orbit","own":true},{"path":"~/Documents"},{"path":"~/Pictures"},{"path":"~/Projects/gone"}]},"shelf_action":"Copy"}'
task "the menu bar opens folders in place and goes into them" Documents --git --settings "$pins" --page "Menu Bar" \
    wait:1500 'expect:rows ["orbit", "Documents", "Pictures", "gone"]' key:down key:right wait:200 \
    'expect:rows ["orbit", "  assets"' key:down 'expect:cursor "assets"' key:left 'expect:cursor "orbit"' key:left \
    'expect:rows ["orbit", "Documents"' key:enter wait:200 'expect:at Some("orbit")' type:src 'expect:cursor "src"' \
    key:enter wait:200 'expect:at Some("src")' key:cmd-up 'expect:at Some("orbit")' 'expect:cursor "src"' \
    key:cmd-down wait:200 'expect:at Some("src")' key:cmd-up 'expect:at Some("orbit")' 'expect:cursor "src"' \
    key:backspace 'expect:at None' 'expect:cursor "orbit"' key:end key:enter wait:200 'expect:(Error(2))'
task "the menu bar is changed from its own menu" Documents --settings "$pins" --page "Menu Bar" wait:300 \
    right:150,118 "pick:Move Up" wait:100 'expect:rows ["Documents", "orbit"' right:150,118 \
    "pick:Remove from Menu Bar" wait:100 'expect:rows ["Documents", "Pictures", "gone"]' \
    right:150,146 "pick:Remove from Menu Bar" wait:100 'expect:rows ["Documents", "Pictures"]'
task "a folder is added to the menu bar from a window" Documents --settings "$pins" --page "Menu Bar" wait:300 \
    window:new go:Projects wait:300 right:400,150 "pick:Add to Menu Bar" 'expect:says "Added to the menu bar"' \
    window:0 'expect:"gone", "field-notes"]' window:1 "run:Rename" key:cmd-a type:notes key:enter wait:500 \
    window:0 'expect:"gone", "notes"]'
task "the shelf of the menu bar is the one of the windows" Documents --settings "$pins" --page "Menu Bar:shelf" \
    keep:Projects/orbit/README.md,Projects/orbit/src wait:200 'expect:shelf ["README.md", "src"]' window:new \
    'expect:shelf 2' "run:Clear Shelf" 'expect:shelf 0' window:0 'expect:shelf []' keep:Documents/Travel wait:100 \
    window:1 'expect:shelf 1' window:0 key:down key:backspace 'expect:shelf []' window:1 'expect:shelf 0'
task "the shelf is copied from the menu bar and undone" Documents --settings "$pins" --page "Menu Bar" wait:300 \
    keep:Projects/orbit/README.md click:150,118 wait:200 'expect:at Some("Documents")' click:330,383 wait:500 \
    'expect:"README.md", "Résumé.pdf"' 'expect:with undo' menu:Undo wait:500 'expect:!"README.md", "Résumé.pdf"' \
    'expect:shelf ["README.md"]'
task "the menu bar asks about a name that is taken" Documents --settings "$pins" --page "Menu Bar" wait:300 \
    keep:Projects/orbit/README.md right:150,118 "pick:Copy Shelf Here" wait:500 right:150,118 \
    "pick:Copy Shelf Here" wait:500 'expect:panel "Confirm"' 'expect:high 432' key:enter wait:500 \
    'expect:panel ""' 'expect:high 220' click:150,118 wait:300 'expect:"README 2.md"'
# A picture can be of any folder, but changes only the made-up ones.
elsewhere="$(mktemp -d)"
echo kept >"$elsewhere/probe"
task "files of the real home stay" "$elsewhere" select:probe key:cmd-backspace wait:300 \
    'expect:panel "Error"'
task "a project has one git window for all of its checkouts" $orbit --git wait:300 \
    "offered:Open Git Window" "menu:Open Git Window" window:1 wait:300 \
    'expect:git windows 1, in one' 'expect:* "Projects/orbit"' "expect:map Both of" \
    window:0 go:Worktrees/orbit/docs wait:200 "menu:Open Git Window" wait:200 'expect:git windows 1' \
    window:1 'expect:* "Worktrees/orbit/docs"' run:Close wait:100 'expect:!git windows'
task "a git window has nothing of a window with files" $orbit --git wait:300 \
    "menu:Open Git Window" window:1 wait:300 "offered:Fetch…" "offered:New Worktree…" \
    "offered:!Rename" "offered:!Move to Trash" "offered:!New Tab" "offered:!Open Git Window" \
    "run:Merge All Windows" wait:100 'expect:git windows 1, in one' 'expect:tab 1/1' \
    window:0 "run:Merge All Windows" wait:100 'expect:git windows 1' 'expect:tab 1/1'
task "a git window reads the diff of a file in place" $orbit --git wait:300 \
    "menu:Open Git Window" window:1 wait:300 click:80,308 wait:300 'expect:panel "Git Diff"' \
    key:escape 'expect:panel ""' click:80,248 wait:300 "run:Commit Staged" 'expect:panel "Git Form"'
task "the menu of a project opens its git window" Projects --git wait:300 right:67,472 \
    "pick:Open Git Window" wait:300 window:1 'expect:git windows 1, in one' \
    'expect:* "Projects/lantern"'

# Which files are in conflict is known before, and nothing is touched for that.
notes=Projects/field-notes
clash=("menu:Merge Branch…" wait:500 type:rewr key:enter wait:600)
task "the button in the info of a chosen project opens its git window" Projects --git --size 1240x760 wait:900 \
    select:field-notes "run:Get Info" wait:600 click:1216,162 wait:300 window:1 \
    'expect:git windows 1, in one' 'expect:* "Projects/field-notes"'
task "a merge is shown before it is made" $notes --git wait:900 "menu:Merge Branch…" wait:500 \
    'expect:merge choosing of 3' type:moon key:enter wait:600 \
    'expect:feature/moon → main commits 2 files 2 conflicts 0' "run:Another Branch" wait:500 \
    'expect:merge choosing of 3' type:moon key:enter wait:600 key:enter wait:900 'expect:panel ""' \
    'expect:“feature/moon” merged into “main”' 'expect:of 5' "menu:Merge Branch…" wait:500 \
    type:moon key:enter wait:600 'expect:merge stuck'
task "a merge with conflicts is resolved and finished" $notes --git wait:900 "${clash[@]}" \
    'expect:commits 1 files 3 conflicts 3' key:enter wait:400 'expect:conflicts 3' "run:Merge Now" wait:900 \
    'expect:merge under way ready 0/3' key:enter wait:300 'expect:ready 0/3' \
    save:$notes/tides.md save:$notes/wind.md "run:Look at Merge" wait:500 'expect:ready 2/3' \
    click:603,359 wait:900 'expect:ready 2/2' key:enter wait:900 'expect:panel ""' 'expect:Merge finished'
task "a merge is stopped only after a question" $notes --git wait:900 "${clash[@]}" "run:Merge Now" wait:900 \
    "run:Abort Merge" wait:100 key:enter wait:300 'expect:merge under way' "run:Keep Merging" wait:100 \
    "run:Abort Merge" wait:100 "run:Abort Now" wait:900 'expect:Merge stopped' 'expect:panel ""'
task "a branch in the map can be merged" $notes --git wait:900 "menu:Open Git Window" window:1 wait:600 \
    click:925,421 wait:300 'expect:picked 1' click:430,669 wait:700 \
    'expect:feature/rewrite → main commits 1 files 3 conflicts 3'
task "a merge in progress opens in the git window" $notes --git wait:900 "${clash[@]}" "run:Merge Now" \
    wait:900 key:escape "menu:Open Git Window" window:1 wait:600 'expect:git windows 1, in one' \
    'expect:merge under way ready 0/3' key:escape wait:200 'expect:panel ""' "run:Merge Branch…" wait:500 \
    'expect:merge under way ready 0/3'

# The looking asks the windows what they have open, which takes a few turns.
look=(wait:1200 wait:1200 wait:400 wait:400 wait:400 wait:400)
trees=(wait:900 "run:Repository Cleanup" wait:300 click:330,129 wait:200)
task "old worktrees go once someone agrees and can be made again" $orbit --git "${trees[@]}" \
    'expect:worktrees on false after 30 agreed false' click:189,170 "${look[@]}" \
    'expect:on true after 30 agreed false own [] fit 2 removed 0' "run:Remove Worktrees" wait:300 \
    'expect:panel "Remove Worktrees"' "run:Remove Now" wait:100 'expect:panel ""' "${look[@]}" "${look[@]}" \
    "run:Repository Cleanup" "${look[@]}" 'expect:agreed true own [] fit 0 removed 2' \
    click:816,465 wait:1200 'expect:is back' "${look[@]}" files:Worktrees/orbit 'expect:removed 1'
task "a custom time for worktrees asks again" $orbit --git "${trees[@]}" click:258,201 wait:300 \
    "pick:Another Time…" wait:300 type:0 key:enter wait:200 'expect:panel "Error"' key:escape \
    "${trees[@]:1}" click:258,201 wait:300 "pick:Another Time…" wait:300 type:18 click:385,381 key:enter "${look[@]}" 'expect:after 126 agreed false own [] fit 0' \
    show:cleanup-agreed click:258,201 wait:300 "pick:1 week" wait:200 'expect:after 7 agreed false'
task "worktrees of a project can be left alone" Projects --git wait:900 right:67,498 \
    "pick:Never Remove" wait:200 "${trees[@]}" "${look[@]}" 'expect:own [(true, None)] fit 1'
task "old worktrees wait for an answer and then go by themselves" $orbit --git wait:900 \
    show:cleanup-hour "${look[@]}" 'expect:!worktrees can be' show:cleanup-agreed show:cleanup-hour "${look[@]}" "${look[@]}" \
    "run:Repository Cleanup" click:330,129 "${look[@]}" 'expect:agreed true own [] fit 0 removed 2'

task "a worktree in the menu bar is left alone" $orbit --git \
    --settings '{"menu_bar":{"pins":[{"path":"~/Worktrees/orbit/docs"}]}}' "${trees[@]}" click:189,170 "${look[@]}" \
    'expect:on true after 30 agreed false own [] fit 1'
task "the Git window has the pull requests too" Documents "${github[@]}" "run:Open Git Window" wait:1500 window:1 \
    'expect:git windows 1, in one' 'offered:Pull Requests' 'offered:Fork…' 'offered:!Publish to GitHub…' \
    "run:Pull Requests" wait:1500 'expect:github Pull Open rows #34 Open' show:github-34 wait:1500 \
    'expect:open #34 Some((Open, 3))' show:github-merge wait:300 'expect:sheet "Merge this pull request?"' \
    show:github-squash "run:GitHub Go" wait:1200 'expect:panel ""' wait:1500 'expect:rows #33 Open' \
    run:Issues wait:1500 'expect:github Issue Open rows #35 Open'

wait
[[ "$(cat "$elsewhere/probe" 2>/dev/null)" == kept ]] || {
    echo "FAILED  a real file is gone"
    touch "$said/failed"
}
rm -rf "$elsewhere"
[[ ! -e "$said/failed" ]]
