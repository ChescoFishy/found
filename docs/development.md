# Building and releasing Found

For those who want to work on Found. To use it, the [README](../README.md) is enough. For contributor rules, PR workflow, and conventions, see [CONTRIBUTING.md](../CONTRIBUTING.md). Every command here runs from the top of the repository.

## How it is built

| Part | Workspace | Toolchain / Edition | What it does |
| --- | --- | --- | --- |
| `core/` (`found-core`) | Root `Cargo.toml` | Rust `1.80+`, edition 2021 | The file engine: listing, sorting, fuzzy/content searching, folder sizes, batch rename, copying, moving, deleting, access history, background jobs. **Zero dependencies, no UI.** |
| `app/` (`found`) | Standalone (`exclude = ["app"]`) | Rust `1.100.0` (`app/rust-toolchain.toml`), edition 2024 | The desktop app, drawn with [gpui](https://www.gpui.rs) `0.3.0` (`runtime_shaders`). macOS integration lives in `app/src/platform/`. |

`app/` is intentionally excluded from the root workspace so older Rust toolchains can still inspect `core/` and because `gpui` `0.3.0` requires Rust `1.100.0`. For a Windows port, `core/src/sys/` and `app/src/platform/` each need a Windows counterpart.

An earlier Swift/AppKit version over the same engine lives on the archived `swift` branch (not on GitHub). [app/PARITY.md](../app/PARITY.md) records the initial port baseline from 26 December 2026; Found has grown significantly since then (`v0.5.0`).

### Bundle identity and user data

- App name: **Found** (`build/Found.app`)
- Bundle identifier: **`app.found`** (`app/resources/Info.plist`)
- User settings, projects library, routines, and cleaned-repo backups: `~/Library/Application Support/app.found` (override with `FOUND_DATA`)
- Cached GitHub commit avatars: `~/Library/Caches/Found/avatars`

> Releases before `v0.5.0` used `app.found.Found.gpui` and legacy names (`Found gpui` / `Found dev`). Do not reintroduce those names. Existing pre-`0.5.0` installs cannot auto-update to `0.5.0` because of the identifier change; users download `0.5.0` once by hand. `app/src/platform.rs` only reads `app.found.Found` on first launch to migrate basic settings from the old Swift app.

## Build, test, and lint

Needs Xcode (or Command Line Tools) and Rust installed through rustup (`app/rust-toolchain.toml` selects `1.100.0` automatically inside `app/`).

```sh
scripts/build.sh --run                               # release build build/Found.app and open it
scripts/build.sh --debug --run                       # faster dev compile, slower runtime
cargo test                                           # test found-core (66 active, 2 ignored)
cd app && cargo test --locked                        # test the app (430+ tests)
cd app && cargo test --locked --features snapshots   # include snapshot harness tests
cd app && cargo clippy --all-targets -- -D warnings
cd app && cargo clippy --features snapshots -- -D warnings
```

Cross-volume `found-core` tests are ignored by default and require a second disk:

```sh
FOUND_TEST_VOLUME=/Volumes/YourDisk cargo test -- --ignored
```

Ad-hoc local signing may cause macOS to re-prompt for folder permissions after a rebuild. Set `FOUND_SIGN_IDENTITY` to a signing certificate to avoid that. Opening the Trash requires Full Disk Access.

To run a dev copy side by side without touching your real settings:

```sh
open -n --env FOUND_DATA="$HOME/Library/Application Support/app.found.sandbox" build/Found.app
```

### Environment variables

| Variable | Effect |
| --- | --- |
| `FOUND_DATA` | Override settings/data directory (defaults to `~/Library/Application Support/app.found`) |
| `FOUND_BUNDLE` | Override output `.app` path for `scripts/build.sh` (defaults to `build/Found.app`) |
| `FOUND_SIGN_IDENTITY` | Codesign identity for `scripts/build.sh` (defaults to `-`, ad-hoc) |
| `FOUND_SIGNING` | Signing keychain directory for `scripts/release.sh` (defaults to `~/Library/Application Support/Found Signing`) |
| `FOUND_UPDATE_FEED` | Override update feed URL in `--debug` builds (e.g. `file:///tmp/update.json`) |
| `FOUND_TIMING` | Milliseconds threshold to log slow main-thread turns (`app/src/platform/timing.rs`) |
| `FOUND_SNAP_LANG` | Language for snapshots (`en` default, or `es`) |
| `FOUND_SNAP_BUILT` | Set to `1` to reuse an already-built `app/target/snap/Found` binary |
| `FOUND_SNAP_RUNS` | Enables running commands inside snapshot tests |
| `FOUND_TEST_VOLUME` | Secondary disk path for ignored exFAT/FAT32/cross-volume tests in `core/src/ops.rs` |

## Where things are

### Engine (`core/src/`)

| Path | What it holds |
| --- | --- |
| `listing.rs`, `name.rs` | Directory reading, `Hidden` (`None` / `Dotfiles` / `All`), sorting, collation, collision-safe naming |
| `search.rs`, `content.rs`, `fuzzy.rs` | Word/filter search, `text:` content search (skips binaries & >64 MiB, `O_NOFOLLOW`), accent-insensitive fuzzy ranking |
| `size.rs` | Parallel folder size calculation with `getattrlistbulk`, bounded estimate mode, cloud/non-local skipping, parent-indexed caches |
| `ops.rs`, `batch_rename.rs`, `job.rs` | Copy/move/rename/delete/merge, conflict checks, batch rename planner, background jobs with `catch_unwind` |
| `access.rs` | Recently/Most Opened tracking (`access.json`) |
| `sys.rs`, `sys/macos.rs` | OS boundary (`getattrlistbulk`, xattrs, volumes, file identity) |

### App (`app/src/`)

| Path | What it holds |
| --- | --- |
| `main.rs`, `view.rs`, `browser.rs`, `panes.rs` | App lifecycle, window layout, tab/pane controller, dual panes |
| `files.rs`, `files/` | List/icons/columns views, folder counts, grid, column header resize/reorder/hide, marquee, empty notices, scrollbars, type-ahead |
| `columns.rs`, `bar.rs`, `beside.rs`, `history.rs`, `swipe.rs` | Column view, path bar, sibling-folder popup, navigation history, trackpad swipe state machine |
| `actions.rs`, `operations.rs`, `jobs.rs`, `drag.rs`, `dialog.rs` | File commands, owned-path mutations, shared undo/redo queue, drags, sheets/conflicts |
| `search.rs`, `search/tips.rs`, `palette.rs`, `menu.rs`, `context.rs` | Search field & bilingual `⌘/` Search Tips, command palette (`⌥⌘K`), menu bar/shortcut table, native context menus |
| `menubar_panel.rs`, `menubar_panel/` | The icon in the macOS menu bar and the panel below it, a `Browser` with a page like Settings: `pins.rs` (what is in the settings, menus, Settings rows), `tree.rs` (what is open, entered and chosen, without a window), `reading.rs` (listing off the main thread, one watch), `ui.rs`, `shelf.rs`, `keys.rs` |
| `customize.rs`, `customize/` | Sidebar layout, `marks.rs` (`⌘`/`⇧` multi-select), `editor.rs`, `places.rs`, `toolbar.rs` |
| `inspector.rs`, `inspector/` | Get Info panel, `code.rs` highlighting, `diff.rs` Git diff, `editor.rs` multiline atomic editor, `inside.rs` Contents selection, `text.rs`, `table.rs`, `table/sqlite.rs` |
| `projects.rs`, `projects/` | Git project index, `ui.rs` Projects list/summary/columns, `order.rs`, `find.rs` deep home scan, `icon.rs`, `changed.rs`, `git.rs` (`passive`/`careful`), `actions.rs` |
| `projects/map.rs`, `projects/map/` | Interactive history map (`graph.rs`, `paint.rs`), History branch browser (`log.rs`), GitHub avatar cache (`avatars.rs`) |
| `projects/window.rs` | The Git window: a `Browser` that shows only the project section of Get Info. One per repository, in `session::Windows.git`, never in the session or `Merge All Windows` |
| `projects/merge.rs`, `projects/merge/` | Merging: preview with `git merge-tree`, conflicts, finish and abort (`sheet.rs` is what one sees) |
| `projects/github.rs`, `projects/github/` | Pull requests, issues, new repositories and forks. `gh.rs` is the only way to GitHub (the `gh` program, JSON through stdin, timeouts, what went wrong), `data.rs` queries and changes, `local.rs` Git on this Mac, `publish.rs`, `fork.rs`, `views.rs` tabs, `sheet.rs` sheets, `text.rs` Markdown as plain text |
| `projects/clean.rs`, `projects/clean/` | Unused-repo cleanup rules, live GitHub check, active-process check, preserved ignored files, restore UI |
| `projects/clean/trees.rs`, `projects/clean/trees/` | The same for linked worktrees: every reason to stay (`spare`), when they are looked at (`flow.rs`), list and question (`sheet.rs`) |
| `run.rs`, `run/` | Per-project Run (`⌘R`) & Build (`⌘B`) auto-suggestion, PTY runner, output log, localhost link detection |
| `archive.rs`, `archive/`, `inside.rs` | Read-only `.zip`/`.tar.*` browsing, bounds-checked tree/zip/tar parsers, search, safe extraction with undo |
| `routines.rs`, `routines/` | Learned file-move habits, pattern matching, download-completion checks, folder watchers, Settings UI |
| `settings.rs`, `settings/` | Global & per-folder settings (`settings.json`), `pages.rs` (9 tabs), `form.rs`, `shortcuts.rs`, `about.rs` (updates, intro, licenses) |
| `theme.rs`, `theme/` | 24 built-in themes (`table.rs`, `sets/{bold,code,quiet}.rs`), `options.rs`, `adjust.rs`, `custom.rs`, `share.rs`, `picker.rs`, `sample.rs`, `shapes.rs`, `folders.rs`, `motion.rs`, `checks.rs` |
| `intro.rs`, `intro/` | Standard & developer onboarding, animated `turn.rs` transition, commit `rail.rs`, `scenes.rs`, `art.rs`, `look.rs`, `portrait.rs`, `setup.rs`, `seek.rs` |
| `strip.rs`, `tear.rs` | The tab strip with its own layout and motion; a tab in hand, on its way into another window or one of its own |
| `vanish.rs`, `update.rs`, `update/` | Fades of deleted, moved and added files, auto-updater (`feed.rs`, `sheet.rs`) |
| `locale.rs`, `es.strings` | Localization (`tr`/`trf`); English is the key, Spanish table in `es.strings` |
| `svg_art.rs`, `app/build.rs`, `platform/vector.rs` | Build-time SVG compilation (`usvg` → `vectors.bin`) replayed via CoreGraphics |
| `platform.rs`, `platform/` | macOS bridge: native file/app drags, `pictures.rs` (`platform::paint`), `menubar.rs`, `popup.rs`, `preview.rs` (Quick Look), `watch.rs`, `windows.rs` (places on the screen), `status_item.rs` (icons in the menu bar, the place of the panel), `writers.rs`, `kinds.rs`, `tags.rs`, `sound.rs`, `pacing.rs`, `timing.rs`, `trackpad.rs`, `identity.rs`, `services.rs`, `words.rs` |
| `snap.rs`, `snap/random.rs` | Offscreen snapshot & invariant-fuzz harness behind `--features snapshots` |

### Key scripts (`scripts/`)

- `build.sh` — builds `build/Found.app` (with path remapping and `-Wl,-dead_strip_dylibs` in release) and signs it.
- `make-dmg.sh` — builds `build/Found-<version>.dmg` with hash-pinned `dmgbuild` via `uv` and verifies signature + hardened runtime.
- `make-signing-key.sh` — creates the local release-signing keychain once.
- `release.sh` — builds, signs, checks for leaked `$HOME`/`user.email`, drafts and publishes `.dmg`, `.zip`, and `update.json` to GitHub Releases.
- `licenses.py` — regenerates `app/resources/licenses.json.gz` (283 libraries) from `app/Cargo.lock`.
- `snap.sh`, `snap-all.sh`, `snap-tasks.sh`, `snap-random.sh`, `snap-git.sh`, `snap-hub.sh`, `snap-hub.py`, `snap-home.sh` — offscreen UI/task/fuzz verification.
- `pictures.sh` — regenerates and frames the README hero and Projects screenshots in `docs/pictures/`.

## Bundle size and SVG pipeline

`v0.3.5` cut the release bundle from ~23 MB down to ~7 MB without giving up runtime speed:

- `app/Cargo.toml` sets `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = "symbols"`, and overrides `found-core`, `flate2`, `miniz_oxide`, `crc32fast`, `bzip2`, `libbz2-rs-sys`, `lzma-rust2`, and `serde_json` to `opt-level = 3`.
- `found-core` keeps `panic = "unwind"` so `catch_unwind` in `core/src/job.rs` isolates panics in background jobs.
- `scripts/build.sh` remaps source/cargo/home paths out of release binaries and links with `-Wl,-dead_strip_dylibs`.
- **Vector artwork:** `app/build.rs` compiles `app/src/svg_art.rs` at build time via `usvg` into a compact `vectors.bin` replayed by CoreGraphics (`app/src/platform/vector.rs`), so no SVG parser ships in the release app.
- **Avoid `gpui::img(...)`:** it pulls in unused image codecs and `resvg`/`tiny_skia` even under fat LTO. Use `platform::paint` (`app/src/platform/pictures.rs`).

## Pictures and verification without a window

```sh
scripts/snap.sh                         # prints all flags and options
scripts/snap.sh --out build/snaps/find.png --folder Projects/orbit --both --sheet 2 --do key:cmd-f --do type:main
scripts/snap-all.sh build/snaps/now     # every important view (light & dark)
scripts/snap.sh --compare build/snaps/before build/snaps/now
scripts/snap-tasks.sh                   # 188 keyboard/state checks
scripts/snap-tasks.sh undo              # filter checks by name
scripts/snap.sh --hub on --do run:Projects …   # with a made-up GitHub; also signed-out, missing, offline, limited, hidden, slow
scripts/snap-random.sh 1 40             # seeds 1..40, 300 random steps each
scripts/snap-random.sh 1 40 300 git     # with real throwaway git repositories
scripts/snap-random.sh --again FILE     # replay a failing seed log
scripts/snap-random.sh --cut FILE       # minimize a failing seed log
```

These run the real app offscreen in a staged demo home folder (`scripts/snap-home.sh`, plus throwaway repos from `scripts/snap-git.sh` with `--git`) and isolated `FOUND_DATA`, so nothing on screen moves and your real files are untouched. Native macOS chrome such as menus and folder pickers is not rendered. Snapshot code sits behind `--features snapshots` and is excluded from releases.

- `--page "Menu Bar"`, `"Menu Bar:shelf"` or `"Menu Bar:Projects/orbit"` draws the panel of the menu bar; pins come from `--settings` (`"~/…"` is the staged home) and `keep:PATH` fills the Shelf. The icon itself is native and not drawn.
- Pass `FOUND_SNAP_LANG=es` to inspect Spanish layouts.
- With `--hub` the script `scripts/snap-hub.py` takes the place of `gh`, and a folder is github.com for Git. Builds for tests and snapshots only ever use the program in `FOUND_GH`, never the `gh` of this Mac, so they can’t reach anyone’s account. Never test what changes GitHub against the real one.
- Do not run multiple `scripts/snap*.sh` commands concurrently — they share the staged demo home and `app/target/snap/Found`.
- Note: `scripts/snap-random.sh` takes **start seed** and **last seed** (not count).
- `scripts/pictures.sh` regenerates `docs/pictures/window{,-dark}.webp` and `docs/pictures/projects{,-dark}.webp`.

## Platform and gpui gotchas

- **gpui shadows `#[test]`:** files with `use gpui::*` must use `#[::core::prelude::v1::test]`.
- **gpui overlays and drags:** `.occlude()` overlays swallow mouse-move/up events, breaking sliders/scrollbars unless tracked via window-level events. Setting the same hover style twice can panic in `gpui`.
- **Display sync:** `app/src/platform/pacing.rs` disables `CAMetalLayer.setDisplaySyncEnabled` outside full screen to prevent main-thread stalls while scrolling or pressing keys quickly.
- **Headless test windows:** `HeadlessAppContext` windows always report inactive; `Keystroke::parse` wants `'static` strings; menu `enabled` callbacks cannot read global state directly.
- **macOS open-file limit (256 FDs):** folder watching keeps handles open; test watching changes under `ulimit -n 256`.
- **Clipboard performance & safety:** `NSPasteboard` is not thread-safe and carries per-file overhead; large copies slice on the main thread (≤4 ms slices) instead of blocking or running on a background thread.
- **Quick Look & TCC:** calling Quick Look thumbnails on protected folders triggers TCC prompts unless guarded by silent `sandbox_check` first.
- **`unsafe` `getattrlistbulk`:** validate cursor bounds and reject negative `data_offset` values (`core/src/sys/macos.rs`).
- **Git safety:** use `git::passive` (sets `GIT_NO_LAZY_FETCH=1`) and `git::careful` (disables untrusted repo-local filters/commands), pass `--no-show-signature`, set `SSH_ASKPASS_REQUIRE=never` / `BatchMode=yes`, and drain `stderr` concurrently to avoid 64 KiB pipe deadlocks.
- **SVG icon security:** `NSImage`/Quick Look mishandle SVG `dy` baselines, and `usvg` allows local file reads by default — `app/src/projects/icon.rs` and `app/src/platform/pictures.rs` validate SVG tags/content and reject external refs, `<filter>`, `<mask>`, `<pattern>`, extreme aspect ratios, and symlinks (`O_NOFOLLOW | O_NONBLOCK`).
- **Flaky test note:** `projects::clean` tests can occasionally flake under heavy CPU load when Git auto-maintenance touches temp repos; rerun serially if seen.
- **`codesign` details:** piping `codesign` into `grep -q` can race with SIGPIPE; hiding `.app` extensions with xattrs breaks `--strict` verification.
- **macOS 27.3 Full Disk Access URL:** direct navigation to the FDA pane changed in macOS 27.3; onboarding handles both paths.
- **The panel of the menu bar** takes the keyboard without making Found the app in front, so `cx.active_window()` can be it while another app is active. gpui hears of a native move or resize at once: call `status_item::Panel` only from a spawned task, with nothing of gpui borrowed. It closes when it loses the keyboard, which a native sheet would take, so questions there are Found's own or a menu.
- **Theme ordering:** saved settings index themes in order, so only append new themes at the end.

## Make the installer

```sh
scripts/make-dmg.sh   # builds build/Found-<version>.dmg
```

Needs [uv](https://docs.astral.sh/uv/), which installs `dmgbuild` pinned by hash in `assets/dmg/requirements.txt`. The image contains `Found.app`, an Applications symlink, and `assets/dmg/background.svg`. The script verifies the extracted app matches byte-for-byte, passes `codesign --verify --strict`, and has the hardened runtime enabled.

Installers are Apple silicon, macOS 14+, and **not notarized** yet (requires an Apple Developer certificate), so first launch on another Mac requires **System Settings > Privacy & Security > Open Anyway**.

## Updates and releases

Updates are verified before extraction: both the archive and `Found.app` inside must be signed by the key whose SHA-1 fingerprint is `SIGNER` in `app/src/update/feed.rs`, with matching size and SHA-256, and only accepted if strictly newer than the running version. `update.rs` and `update/sheet.rs` drive the flow. Debug builds accept a custom feed via `FOUND_UPDATE_FEED` (e.g. `file:///tmp/update.json`).

To publish a release:

1. Bump the version in `app/Cargo.toml` and `app/resources/Info.plist`.
2. Write bilingual release notes in `notes/<version>.en.md` and `notes/<version>.es.md`.
3. Run `scripts/licenses.py` if `app/Cargo.lock` changed.
4. Update `README.md` (and `scripts/pictures.sh` if UI changed noticeably).
5. Commit and push to `main`.
6. Build and publish:

```sh
scripts/release.sh --dry-run   # only produces build/release/<version>
scripts/release.sh             # creates a draft release, uploads all assets, then publishes
```

`scripts/release.sh` unlocks the signing keychain (`~/Library/Application Support/Found Signing`, or `FOUND_SIGNING`) only while `codesign` runs, scans the built app, DMG, and `update.json` to ensure the builder's `$HOME` and `git user.email` do not leak into artifacts, creates a **draft** GitHub Release first (so auto-updaters never see half-uploaded files), and then flips it to published/latest.

> **Keep the signing key backed up.** Without it, existing installations cannot update. Changing signing certificates in a single jump (e.g., when adopting Apple Developer ID notarization) breaks auto-updates — ship a dual-trust transition release first. Note that if GitHub SSH port 22 is blocked on a network, push via HTTPS. Keep automated uninstallers away from the `Found Signing` folder.

## Known limitations and open work

- **No Apple Developer ID notarization** or GitHub Actions CI yet.
- **Windows port** not started (`core/src/sys/` + `app/src/platform/`).
- **Archives:** dragging directly from an archive to another app and password-protected archives are not supported yet.
- **Routines:** requires Found open with at least one window; handles files only (not folders).
- **Projects:** multi-row dragging works for sidebar folders, not yet for the Projects list.
- **Manual QA items:** VoiceOver itself, real trackpad gestures, external/network volumes, delete sound/fade tuning, and live GitHub cleanup flows.
- See [app/PARITY.md](../app/PARITY.md) for the initial Swift-vs-Rust/gpui differences.
