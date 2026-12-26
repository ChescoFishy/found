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

## Beyond Finder

- Two panes side by side (⇧⌘2), with F5 to copy and F6 to move across
- Cut and paste files with ⌘X and ⌘V
- Search as you type that ignores accents and word order
- Folder sizes in the list (View menu)
- New file (⌥⌘N), copy path (⌥⌘C), open in Terminal (⌥⌘T)
- Go to Folder (⇧⌘G, or click the path) with Tab completion; paste a copied path to go there
- Paste copied files with the button that appears next to the path, or by right-clicking a folder
- Tabs for folders: middle-click one anywhere, drop files on a tab, reopen closed tabs (⇧⌘T); windows and tabs come back at the next launch
- Undo for moves, copies, renames and trash
- View, order, icon size and list columns for all folders in Settings (⌘,) or for one folder and those inside it (⌘J)
- A toolbar with the buttons you choose: every command, tags, sharing, the shelf and folders of your own (View > Customize Toolbar…)
- Icons that resize with a pinch, ⌘+ and ⌘−, or the slider
- A sidebar of your own: sections, order, names, icons and colors (right-click it, or View > Edit Sidebar…), and a Most Used section that fills itself
- A command palette (⌘K) for folders, files and every menu command

## Settings

`app/src/settings.rs` holds how folders are shown: the global settings, and by path only what single folders do differently. They are saved in `~/Library/Application Support/app.found.Found.gpui`, never in your folders. The first launch takes over the theme and the general settings of the Swift app, but not its sidebar, toolbar or single folders. The pages of the Settings window are in `app/src/settings/pages.rs`.

## Tabs

The app draws its own tabs. `app/src/session.rs` saves the open windows and tabs, which come back at the next launch. Closed tabs can be reopened as long as their window is open.

## Look and motion

Files are the only color in the window; everything around them stays quiet. Shared colors and sizes live in `app/src/theme.rs`, animations in `app/src/theme/motion.rs`. With Reduce Motion on, movement becomes a short fade.

View > Theme, or Settings > Themes with a preview of each, changes the whole look, not just the colors: surfaces, type, density, how a chosen row is marked, folders, where the path sits and how things move. A theme is one entry in `app/src/theme/table.rs`; Found's own look uses the system's colors. The row height in Settings makes a theme's own rows a little lower or higher. A test checks that the text of every theme has enough contrast.
