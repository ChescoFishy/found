<img src="assets/icon.svg" width="64" height="64" alt="">

# Found

A native file manager for macOS, modeled on Finder and built to go further. Windows comes next.

## How it is built

| Part | Language | What it does |
| --- | --- | --- |
| `core/` | Rust | The engine: listing, sorting, searching, folder sizes, copying, moving, deleting. No dependencies, no UI. |
| `macos/` | Swift, AppKit | The Mac app. Talks to the engine through `core/include/found_core.h`. |

A Windows app will be a second native interface over the same engine. The engine's system calls live in `core/src/sys/`; Windows needs its own module there, and `core/src/ffi.rs` needs a Windows way to turn C strings into paths.

## Build and run

Needs Xcode and Rust 1.80 or later.

```sh
scripts/build-macos.sh --run   # builds build/Found.app and opens it
cargo test                     # tests the engine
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

`ViewSettings.swift` holds how folders are shown: the global settings, and by path only what single folders do differently, in the app's own preferences and never in your folders. Panes ask it and follow its changes. Everything else is in `Preferences.swift`. The Settings window is built from the list in `SettingsPages.swift`: one entry per page, one line per option.

## Tabs

Tabs are the ones macOS gives every window; `BrowserWindow.swift` and `TabDrop.swift` add what those lack. `Session.swift` saves the open folders and their history in the app's preferences and keeps closed tabs until you quit. A tab in the background reads nothing until it is first shown.

The clipboard is only looked at when a window comes to the front, when a menu opens or after copying in Found, never on a timer. If macOS would ask first, Found reads only what kind of content there is.

## Look and motion

Files are the only color in the window; everything around them stays quiet. Shared colors, sizes and animations live in `macos/Sources/Found/Style.swift`. Views change to their final state at once, and only layers animate toward it, so nothing waits for an animation. With Reduce Motion on, movement becomes a short fade.

View > Theme, or Settings > Themes with a preview of each, changes the whole look, not just the colors: surfaces, type, density, how a chosen row is marked, folders, where the path sits and how things move. A theme is one file in `macos/Sources/Found/Themes` plus a line in `Theme.all`; every trait it leaves out stays as in Found's own look, which uses the system's colors. The row height in Settings makes a theme's own rows a little lower or higher. `Look` works a theme out once, and views read it through `Style.look`. A view that caches something painted compares `Look.version` to know when it is out of date. `scripts/check-themes.sh` checks that the text of every theme has enough contrast.

## Rust interface on macOS

Run `scripts/build-gpui.sh --run` with Rust 1.100.0 installed through rustup.
The independent `app/` workspace pins that toolchain, links the engine directly
and uses gpui's runtime Metal shaders. The bundle is `build/FoundGpui.app`
(app.found.Found.gpui). Use `--debug` before `--run` for faster development
builds. Run `cd app && cargo test && cargo clippy --all-targets` for this interface.
See [the parity checklist](app/PARITY.md) for differences from the Swift app.
