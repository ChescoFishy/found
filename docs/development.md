# Building and releasing Found

For those who want to work on Found. To use it, the [README](../README.md) is enough. Every command here runs from the top of the repository.

## How it is built

| Part | What it does |
| --- | --- |
| `core/` | The engine: listing, sorting, searching, folder sizes, copying, moving, deleting. No dependencies, no UI. |
| `app/` | The app, drawn with [gpui](https://www.gpui.rs). What it needs from macOS itself is in `app/src/platform/`. |

Both are Rust. For Windows, the engine's system calls in `core/src/sys/` and the app's `platform` module each need a Windows counterpart.

An earlier version of the app was written in Swift and AppKit over the same engine. Its branch, `swift`, is not on GitHub. [The parity checklist](../app/PARITY.md) says how the two differ.

## Build and run

Needs Xcode and Rust 1.100.0, installed through rustup.

```sh
scripts/build.sh --run          # builds build/Found.app and opens it
scripts/build.sh --debug --run  # the same, faster to build and slower to run
cargo test                      # tests the engine
cd app && cargo test && cargo clippy --all-targets   # tests the app
```

The app is signed ad hoc, so macOS may ask for folder permissions again after a rebuild. Set `FOUND_SIGN_IDENTITY` to a signing certificate to avoid that. Opening the Trash needs Full Disk Access.

## Where things are

| Path in `app/src/` | What it holds |
| --- | --- |
| `settings.rs` | How folders are shown: the global settings, and by path only what single folders do differently. The first launch takes over the theme and the general settings of the Swift app, but not its sidebar, toolbar or single folders |
| `settings/pages.rs` | The pages of the Settings window |
| `settings/about.rs` | The page about Found and the licenses of its libraries, which `scripts/licenses.py` collects after `app/Cargo.lock` changes |
| `session.rs` | The open windows and tabs, which come back at the next launch. The app draws its own tabs |
| `routines.rs` | Routines: what is saved, what is learned from moves by hand, and what to say |
| `routines/habits.rs`, `routines/pattern.rs` | The moves that are remembered, and the patterns read from their names |
| `routines/arrivals.rs`, `routines/keeper.rs` | Which new files are complete, and the watching of folders that have a routine |
| `routines/page.rs` | The page in Settings, its sheets and the offer |
| `theme.rs` | Shared colors and sizes. Found's own look uses the system's colors |
| `theme/table.rs`, `theme/sets/` | The themes, one entry each. A test checks that the text of every theme has enough contrast |
| `theme/options.rs` | What can be adjusted about every theme |
| `theme/motion.rs` | Animations |
| `intro.rs` | The window of the introduction and its steps, for developers and for everyone else |
| `intro/turn.rs` | How the one becomes the other. `scripts/snap.sh --page Welcome:0 --do show:welcome-turn-1.2` draws it at a moment |
| `intro/rail.rs` | The steps for developers down the side, as commits |
| `intro/scenes.rs`, `intro/art.rs` | The six comparisons, and what they are drawn with. `scripts/snap.sh --page Welcome:3 --do show:welcome-2.1` draws one at a moment |
| `intro/look.rs`, `intro/portrait.rs` | The choice of a theme with its paint, and the window that shows it |
| `intro/setup.rs` | The pages about folders and Full Disk Access |
| `intro/seek.rs`, `projects/find.rs` | The page that lists the projects in the home folder, and the search behind it |
| `archive.rs` | Places in an archive as paths, such as `a.zip/src/main.rs`, and which archives are open |
| `archive/tree.rs`, `zip.rs`, `tar.rs` | What an archive says is in it. Everything it says is checked and counted here, as anyone could have written it |
| `archive/extract.rs`, `search.rs` | Taking things out, through a folder of its own that is moved into place by the engine, and finding them |
| `inside.rs` | What the app does with places in an archive: extract, open, Quick Look, and what it refuses |
| `inspector/table.rs`, `table/sqlite.rs` | Tables beside the list. SQLite is the one that comes with macOS |
| `update.rs`, `update/sheet.rs` | The steps of an update, and what they look like |

Found reads the lists in archives itself, so that it can check them. Unpacking is done by `flate2`, `bzip2` and `lzma-rust2`, all in Rust, and only the app needs them: the engine in `core/` still has no dependencies.

With Reduce Motion on, or Animate changes off, each scene of the introduction shows its last picture.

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

The pictures of the README are in `docs/pictures/` and were made this way, then framed. `scripts/pictures.sh` makes the main window and Projects again.

## Make the installer

```sh
scripts/make-dmg.sh   # builds build/Found-<version>.dmg
```

Needs [uv](https://docs.astral.sh/uv/), which fetches dmgbuild as pinned in `assets/dmg/requirements.txt`. The image holds the app and a link to Applications, and the script checks the signature of the app inside it. The picture behind them is `assets/dmg/background.svg`.

The installer is for Apple silicon and macOS 14 or later. It is not notarized, which needs an Apple Developer certificate: on another Mac, macOS blocks the first launch until it is allowed in System Settings > Privacy & Security > Open Anyway.

## Updates and releases

The check is what keeps an update safe. The archive and the app inside it are both signed with the key of Found, whose fingerprint is `SIGNER` in `app/src/update/feed.rs`. Found does not open an archive before its signature, size and SHA-256 are right, and only takes an app that is newer than the one that runs. `update.rs` holds the steps, `update/sheet.rs` what they look like. An app built with `--debug` takes another feed from `FOUND_UPDATE_FEED`, such as `file:///tmp/update.json`.

To publish a release, raise the version in `app/Cargo.toml` and `app/resources/Info.plist`, write `notes/<version>.en.md` and `.es.md`, commit, push, and then:

```sh
scripts/release.sh --dry-run   # only makes the files, in build/release/<version>
scripts/release.sh             # the same, and publishes them
```

It signs with the key in `~/Library/Application Support/Found Signing`, made once with `scripts/make-signing-key.sh`. Keep a copy of that folder: without it no installed Found can be updated anymore. The signature also lets macOS remember the permissions of Found from one version to the next.
