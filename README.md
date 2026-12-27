<img src="assets/icon.svg" width="64" height="64" alt="">

# Found

A native file manager for macOS, modeled on Finder and built to go further. Windows comes next.

## How it is built

| Part | What it does |
| --- | --- |
| `core/` | The engine: listing, sorting, searching, folder sizes, copying, moving, deleting. No dependencies, no UI. |
| `app/` | The app, drawn with [gpui](https://www.gpui.rs). What it needs from macOS itself is in `app/src/platform/`. |

Both are Rust. For Windows, the engine's system calls in `core/src/sys/` and the app's `platform` module each need a Windows counterpart.

An earlier version of the app, written in Swift and AppKit over the same engine, is on the `swift` branch. [The parity checklist](app/PARITY.md) says how the two differ.

## Build and run

Needs Xcode and Rust 1.100.0, installed through rustup.

```sh
scripts/build-gpui.sh --run          # builds build/FoundGpui.app and opens it
scripts/build-gpui.sh --debug --run  # the same, faster to build and slower to run
cargo test                           # tests the engine
cd app && cargo test && cargo clippy --all-targets   # tests the app
```

The app is signed ad hoc, so macOS may ask for folder permissions again after a rebuild. Set `FOUND_SIGN_IDENTITY` to a signing certificate to avoid that. Opening the Trash needs Full Disk Access.

## Pictures without a window

```sh
scripts/snap.sh                       # says what it can do
scripts/snap.sh --out build/snaps/find.png --folder Projects/orbit --both --sheet 2 --do key:cmd-f --do type:main
scripts/snap-all.sh build/snaps/now   # every important view
scripts/snap.sh --compare build/snaps/before build/snaps/now
scripts/snap-tasks.sh                 # things to do with the keyboard, each checked
scripts/snap-random.sh 1 40           # 40 people who do a bit of everything
```

These draw the real app offscreen, in a made-up home folder and with settings of its own, so nothing on the screen moves and nothing of yours is in the picture. `--time 200` says how long a frame takes. What macOS draws itself, such as menus, is missing. The code is in `app/src/snap.rs`, behind the `snapshots` feature, and is not in the app that is released.

## Make the installer

```sh
scripts/make-dmg.sh   # builds build/Found-<version>.dmg
```

Needs [uv](https://docs.astral.sh/uv/), which fetches dmgbuild as pinned in `assets/dmg/requirements.txt`. The image holds the app and a link to Applications, and the script checks the signature of the app inside it. The picture behind them is `assets/dmg/background.svg`.

The installer is for Apple silicon and macOS 14 or later. It is not notarized, which needs an Apple Developer certificate: on another Mac, macOS blocks the first launch until it is allowed in System Settings > Privacy & Security > Open Anyway.

## Updates

Once a day Found looks for a new release on GitHub and says so in the corner of its windows. Found > Check for Updates… asks right away, and Settings > General turns the daily look off. Installing takes one click: Found downloads the release, checks it, takes its own place on the disk and opens again with the same windows.

The check is what keeps it safe. The archive and the app inside it are both signed with the key of Found, whose fingerprint is `SIGNER` in `app/src/update/feed.rs`. Found does not open an archive before its signature, size and SHA-256 are right, and only takes an app that is newer than the one that runs. `update.rs` holds the steps, `update/sheet.rs` what they look like. An app built with `--debug` takes another feed from `FOUND_UPDATE_FEED`, such as `file:///tmp/update.json`.

To publish a release, raise the version in `app/Cargo.toml` and `app/resources/Info.plist`, write `notes/<version>.en.md` and `.es.md`, commit, push, and then:

```sh
scripts/release.sh --dry-run   # only makes the files, in build/release/<version>
scripts/release.sh             # the same, and publishes them
```

It signs with the key in `~/Library/Application Support/Found Signing`, made once with `scripts/make-signing-key.sh`. Keep a copy of that folder: without it no installed Found can be updated anymore. The signature also lets macOS remember the permissions of Found from one version to the next.

## Beyond Finder

### Finding things

- A command palette (⌥⌘K) for folders, files, themes and every menu command. It opens with the places and commands you are likely to want, and ⌘Return shows a file in its folder
- Search as you type that ignores accents and word order, marks what it matched and puts the best match first. It also understands `*.rs`, `>10mb`, `today`, `kind:image`, `folder:src` and `text:orbit`, which looks inside files up to 64 MB and marks what it found in Info
- Type in a folder to go to a file: every match is underlined, and ⌘A selects them all
- Go to Folder (⇧⌘G, or click the path) with Tab completion and a few letters of each step, as in `~/p/or/s`. A copied path can be pasted there. ⌘Return opens it in a new tab
- Each arrow in the path lists the folders next to that one (⌥⌘↑), and holding Back or Forward lists where you were

### Looking at files

- Code and text to read beside the list, in the details (⌘I) or as the last column, with light coloring from the theme
- Item counts or folder sizes in the list (View menu)
- View, order, icon size and list columns for all folders in Settings (⌘,) or for one folder and those inside it (⌘J)
- Icons that resize with a pinch, ⌘+ and ⌘−, or the slider

### Two panes (⇧⌘2)

- F5 copies and F6 moves across, ⌥⌘→ goes to the other pane, and dragging the line between them makes one wider (double-click for halves)
- Compare Panes (⌃⌘C) marks what is only here, newer, older or different by name, date and size. Select Differences picks what is worth copying over

### Working with files

- Cut and paste files with ⌘X and ⌘V, or paste with the button that appears next to the path
- Undo for moves, copies, renames and trash, also with a button right after each
- When a name is taken, Found shows both files with the newer and the larger one marked, and says what each answer does
- Copy the path of a file (⌥⌘C), or only its name, or the path from your home, the project or the other pane
- New file (⌥⌘N), open in Terminal (⌥⌘T). Duplicate is ⌘U, not ⌘D as in Finder; any shortcut can be changed in Settings > Shortcuts
- Gather files with ⇧⌘S or drop them on the Shelf toolbar icon. Its badge counts each folder once. Drag one item, or the handle in front to drag the whole shelf. Choose Copy, Move, or Ask Every Time in Settings > Files > Shelf. Hold Option while dragging to copy

### The window

- Tabs for folders: middle-click one anywhere, drop files on a tab, reopen closed tabs (⇧⌘T). Each keeps its selection and place, and windows and tabs come back at the next launch
- A toolbar with the buttons you choose: every command, tags, sharing, the shelf and folders of your own (View > Customize Toolbar…)
- Customize the sidebar in Settings > Sidebar or View > Edit Sidebar. Drag folders and sections or use the arrows to reorder them. Choose icon style, size, row spacing and how many folders appear in Most Used. Select a folder to change its sidebar name, symbol or color
- Trackpad gestures: swipe with two fingers to go back and forward (or three, as set in System Settings > Trackpad > More Gestures), force click a file for Quick Look. The side buttons of a mouse go back and forward too

## The first launch

The first time Found opens, a short animated introduction shows four things it does differently from Finder, then sets up the theme, how folders look and Full Disk Access. The theme is Finder-like, Found or Custom, which opens every theme and the colors to mix with it. It can be skipped at any point, and Settings > General > Replay Introduction… plays it again. It never shows by itself to someone who already has settings. If Found quits halfway, as macOS asks after giving Full Disk Access, the introduction goes on from the same page.

`app/src/intro.rs` holds the window and its steps, `intro/scenes.rs` the four comparisons, `intro/art.rs` what they are drawn with, `intro/look.rs` the choice of a theme with its paint, `intro/portrait.rs` the window that shows it, and `intro/setup.rs` the other setup pages. With Reduce Motion on, or Animate changes off, each scene shows its last picture.

## Settings

`app/src/settings.rs` holds how folders are shown: the global settings, and by path only what single folders do differently. They are saved in `~/Library/Application Support/app.found.Found.gpui`, never in your folders. The first launch takes over the theme and the general settings of the Swift app, but not its sidebar, toolbar or single folders. The pages of the Settings window are in `app/src/settings/pages.rs`.

## Tabs

The app draws its own tabs. `app/src/session.rs` saves the open windows and tabs, which come back at the next launch. Closed tabs can be reopened as long as their window is open.

## Look and motion

Finder-like follows macOS Finder in light and dark, with native folders, a translucent sidebar, compact striped lists and separate path and status bars. Choose it in View > Theme or Settings > Themes.

Found and Lumen share a translucent sidebar, raised toolbar buttons, alternating rows and subtle gradients. Found keeps neutral grays and the system accent. Lumen adds a cool blue tint. Settings and View Options (⌘J) use the same grouped controls and switches in every theme. Shared colors and sizes live in `app/src/theme.rs`, animations in `app/src/theme/motion.rs`. Panels and sections ease open and closed, and controls respond to hover and selection. With Reduce Motion on, changes use short fades or happen immediately. Turn off Animate changes in Settings > General to disable these effects.

View > Theme, or Settings > Themes with a preview of each, changes the whole look, not just the colors: surfaces, type, density, how a chosen row is marked, folders, where the path sits and how things move. A theme is one entry in `app/src/theme/table.rs` or `app/src/theme/sets/`; Found's own look uses the system's colors. The row height in Settings makes a theme's own rows a little lower or higher. A test checks that the text of every theme has enough contrast.

Settings > Themes shows every theme as a small window in its own colors, type and shapes. Click one, or go from one to the next with the arrow keys. Appearance makes Found light or dark whatever macOS is set to, also in View > Appearance. Use another theme in the dark gives each its own theme: click the light or the dark sample, or press Tab, to say which one you are choosing.

Adjust opens what can be changed about every theme. The accent, selection color and sidebar tint take swatches or six-digit hex colors. An arrow at the end of a line gives back the theme’s own, and Use Theme’s Own does so for all of them. Save keeps the theme and its adjustments under a name, in a group of its own. Copy as Text and Paste Theme, in the menu next to it, pass a theme on as a few lines of text. Everything pasted is checked first.

You can also adjust the shape of tabs and toolbar groups, path bar visibility (also View > Show Path Bar), its pill shape, rows plain, with lines or alternating and how much they differ, the dividers between parts, and gradients. These are in `app/src/theme/options.rs`. Until one is touched the theme decides, and they stay when the theme changes. A hidden path bar still comes back for Go to Folder and for messages.
