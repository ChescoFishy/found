# Contributing to Found

Thanks for helping build Found. This page covers how to get set up, the rules the repository follows, and where things live. For architecture, module maps, snapshots, signing, and releases, see [docs/development.md](docs/development.md). For what Found does from a user's point of view, see [docs/guide.md](docs/guide.md).

> **License:** Found's source code is licensed under [GPL-3.0-only](LICENSE). By submitting a pull request, you agree that your contribution is licensed under the same terms. The **Found** name and app icon are reserved for official releases — forks and derivative apps should use distinct branding.

## Setup

Found currently targets **Apple silicon macOS 14 or later**. Windows is planned next.

Install:

- **Xcode** (or Command Line Tools)
- **rustup** — `core/` builds with Rust **1.80+** (edition 2021, zero dependencies), and `app/rust-toolchain.toml` automatically selects Rust **1.100.0** (edition 2024) for `app/`
- **[uv](https://docs.astral.sh/uv/)** (optional, only for building DMGs with `scripts/make-dmg.sh` and regenerating README pictures with `scripts/pictures.sh`)
- **Python 3** (optional, only for `scripts/licenses.py` after changing `app/Cargo.lock`)

Quick start from the repository root:

```sh
scripts/build.sh --debug --run   # builds build/Found.app (fast compile) and opens it
cargo test                       # tests found-core (root workspace)
cd app && cargo test --locked    # tests the app
```

To run a development build without touching your real settings or recents, pass `FOUND_DATA`:

```sh
open -n --env FOUND_DATA="$HOME/Library/Application Support/app.found.sandbox" build/Found.app
```

## Before opening a pull request

There is no GitHub Actions CI configured yet, so run checks locally:

```sh
cargo test                                         # found-core (uses repo root)
cd app
cargo test --locked                                # app unit & integration tests
cargo test --locked --features snapshots           # tests including snapshot harness
cargo clippy --all-targets -- -D warnings
cargo clippy --features snapshots -- -D warnings
```

For UI, layout, search, sidebar, or Projects changes, also run the offscreen verification suite (no window opens and your real files/settings are untouched):

```sh
scripts/snap-tasks.sh                              # keyboard, pointer and state checks
scripts/snap-all.sh build/snaps/after              # key views in light & dark
scripts/snap.sh --compare build/snaps/before build/snaps/after
scripts/snap-random.sh 1 40                        # randomized invariant checks
```

Use `FOUND_SNAP_LANG=es` when checking Spanish layouts. Don't run two `scripts/snap*.sh` scripts in parallel: they share the staged demo home and cargo output directory.

If you changed `app/Cargo.lock`, regenerate the bundled license list (a test in `app/src/settings/about.rs` fails if it drifts):

```sh
scripts/licenses.py
```

## Branches and workflow

- **`main`** — stable, released code (`v0.5.0` at the time of writing). Releases are tagged and published from `main`.
- **`dev`** — active development branch (kept synced with `main` after a release). Open feature PRs against `dev` unless fixing a release blocker.
- **`swift`** — archived earlier Swift/AppKit app. Do not target it for new work.
- **Parallel work:** use separate `git worktree` checkouts when working on multiple changes at once so builds and edits don't collide.
- **Commit hygiene:** keep commits focused, don't commit unrelated `cargo fmt` churn, and never commit personal home paths or private email addresses.

## Conventions

- **One name and identifier:** the app is **Found** with bundle identifier `app.found` and settings in `~/Library/Application Support/app.found`. Do not reintroduce legacy names (`Found gpui`, `Found dev`, `app.found.Found.gpui`). Only mention `gpui` when referring to the UI library itself.
- **Bilingual UI (English and Spanish):** English strings are the lookup keys. Every `tr(...)` and `trf(...)` string must have a Spanish entry in `app/src/es.strings` — a test in `app/src/locale.rs` enforces this. Release notes require both `notes/<version>.en.md` and `notes/<version>.es.md`.
- **Keep `core/` dependency-free and portable:** `found-core` has no external crates and isolates OS calls behind `core/src/sys.rs`. Compression, JSON, and platform code belong in `app/`.
- **Themes:**
  - Leave the default **Found** theme unchanged unless discussed first; new visual directions should be new themes.
  - Saved settings depend on theme order — **only append** new themes at the end.
  - New themes avoid orange and are checked automatically by `app/src/theme/checks.rs` (contrast in light/dark, distinctness, folder bounds, and label length).
- **Motion and accessibility:** keep animations smooth, understated, and interruptible. Respect macOS Reduce Motion and **Settings > General > Animate changes**. Give controls accessible labels and roles.
- **Bundle size and performance:** release builds use `opt-level = "z"`, fat LTO, and symbol stripping, with `found-core` and decompression/JSON crates overridden to `opt-level = 3`. Don't use `gpui::img(...)` (it pulls in unused image codecs and `resvg`/`tiny_skia`); draw via `platform::paint` and build-time compiled SVGs (`app/build.rs` + `app/src/svg_art.rs`). Avoid synchronous disk I/O inside `render()`.
- **Security and user-data safety:**
  - Run passive/background Git inspection through `git::passive` or `git::careful` (`app/src/projects/git.rs`) so untrusted repositories cannot trigger lazy fetches, repo-local filters, or interactive SSH/credential prompts.
  - Drain subprocess `stderr` concurrently to avoid pipe deadlocks.
  - Validate SVG/image project icons by parsed tags and content (`O_NOFOLLOW`), blocking external references, `<filter>`, `<mask>`, `<pattern>`, and extreme aspect ratios.
  - Tests must never touch the user's real home folder, repositories, clipboard, or `~/Library/Application Support/app.found`.
- **Keep `tests` working with `gpui`:** `use gpui::*` shadows `#[test]`, so write `#[::core::prelude::v1::test]` in `app/` modules that glob-import `gpui::*`.

## Good areas to contribute

- **Windows port:** add Windows counterparts to `core/src/sys/` and `app/src/platform/`.
- **Archive drag-out & encrypted archives:** dragging items directly from an archive to another app, and opening password-protected archives.
- **Projects multi-row drag:** dragging multiple selected rows in the Projects list (sidebar multi-select already works).
- **Routines:** folder routines and background operation when no window is open.
- **Accessibility & manual QA:** VoiceOver testing, real trackpad gestures, network/external disks (FAT32/exFAT), and items listed in [app/PARITY.md](app/PARITY.md).
- **Bug fixes & small improvements:** check [GitHub Issues](https://github.com/ChescoFishy/found/issues).
