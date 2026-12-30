<div align="center">

<img src="assets/icon.svg" width="112" height="112" alt="">

# Found

**A native file manager for macOS that does what Finder does, plus the things you kept wishing it did.**

[**Download for Mac**](https://found-explorer.vercel.app/download)&emsp;[Try it in your browser](https://found-explorer.vercel.app)&emsp;[Buy me a coffee](https://buymeacoffee.com/chescofishy)

Apple silicon, macOS 14 or later. Windows comes next.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/window-dark.webp">
  <img src="docs/pictures/window.webp" width="860" alt="A window of Found with a list of files, and the code of the chosen one beside it">
</picture>

</div>

## What it adds

- **Two panes side by side.** Copy across with F5, move with F6, and compare two folders.
- **Cut and paste for files.** ⌘X and ⌘V, as you’d expect.
- **A command palette.** Folders, files, themes and every menu command, a few letters away.
- **It can stand in for Finder.** Finder’s windows, “Show in Finder” and archives come to Found, and it can wait in the menu bar from login on. Turn it on, or go back, in **Settings > Finder**.
- **Archives that open like folders.** Look inside a `.zip`, `.rar` or `.tar.gz`, read a file and take out only what you need.
- **Search that looks inside files.** Filters like `>10mb`, `today` or `kind:image` narrow it down.
- **Routines.** Move invoices from Downloads to the same place three times and Found offers to do it by itself.
- **All your Git projects in one place.** With their branches, worktrees and what you haven’t committed or pushed.
- **A text editor where you look.** Change a file right beside the list and save it with ⌘S.
- **Run and build buttons for your projects.** You say which command, once. ⌘R runs it, and Found shows the output and the local address.
- **A shelf.** Gather files from anywhere, then drop them all in one place.
- **Undo, with a button.** For moves, copies, renames and the Trash.
- **Tabs that come back.** Each keeps its place and selection, and they open again after you quit.
- **24 themes.** They change type, spacing and folders, not just the colors.

[Everything Found does](docs/guide.md) has the rest.

### See where every project stands

⇧⌘P lists your repositories, and Found can look through your home folder for them. **Get Info** draws the history of one as a map, with its branches, versions and worktrees. Read what changed line by line, stage it and commit, without leaving the window.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/pictures/projects-dark.webp">
  <img src="docs/pictures/projects.webp" width="860" alt="The list of projects with their branches and changes, and the map of the history of the chosen one beside it">
</picture>

Clones you no longer use can go, once everything in them is on GitHub, and come back with a click.

### Compare two folders

Marks show what is only on one side, newer, older or different. **Select Differences** picks what is worth copying over.

<img src="docs/pictures/compare.webp" width="860" alt="Two panes with a folder and its backup, with marks next to the files that differ">

### Find words inside files

`text:orbit` finds every file that says “orbit”. Put quotes around several words to keep them together.

<img src="docs/pictures/search.webp" width="860" alt="A search for the text orbit, with nine files that contain it">

### Look inside without unpacking

Double-click a `.zip`, `.rar`, `.tar`, `.tar.gz`, `.tar.bz2` or `.tar.xz` and you are in it, as in any folder. Copy or drag out what you want, or choose **Extract Here** for all of it. Nothing inside is ever changed.

Tables can be read too: ⌘I shows the first rows of a `.csv`, a list in `.json` or a SQLite database.

### Let it put files away

After the third time, Found asks once: “Always move invoice-*.pdf from Downloads to Invoices?” New files then go there as soon as they are complete, with a button to undo it. It never replaces a file, and what it remembers stays on your Mac.

**Settings > Routines** has the list. You can write one yourself there, or turn the suggestions off.

### Make it yours

Pick a theme in **Settings > Themes**. **Adjust** changes its accent, tabs and rows, and saves the result under a name of your own.

<img src="docs/pictures/themes.webp" width="860" alt="The same window in all 24 themes">

## Install

1. [Download Found](https://found-explorer.vercel.app/download) and open the disk image.
2. Drag Found to Applications.
3. Open it once. macOS stops it, because Found is not notarized by Apple yet. Close the warning.
4. Go to **System Settings > Privacy & Security** and click **Open Anyway** next to Found.

You only do this once. After that, Found looks for a new version once a day and installs it with one click. It checks the signature of every update first, and **Settings > About** turns the daily look off.

Older versions are on the [releases page](https://github.com/ChescoFishy/found/releases).

## Shortcuts to start with

| Press | To |
| --- | --- |
| ⌥⌘K | Open the command palette |
| ⇧⌘2 | Open two panes, or go back to one |
| F5, F6 | Copy or move to the other pane |
| ⌃⌘C | Compare the panes |
| ⌘X, ⌘V | Cut and paste files |
| ⇧⌘S | Put files on the shelf |
| ⇧⌘P | See all your projects |
| ⌘R, ⌘B | Run or build the project |
| ⌘F | Search |
| ⇧⌘G | Go to a folder by typing its path |
| ⌥⌘C | Copy the path of a file |
| ⌘U | Duplicate (not ⌘D, as in Finder) |

You can also just type a name to jump to a file. **Settings > Shortcuts** changes any shortcut.

## Support Found

Found is free to download. If it saves you some time, you can [buy me a coffee](https://buymeacoffee.com/chescofishy). It helps me keep working on it.

Something broken or missing? [Open an issue](https://github.com/ChescoFishy/found/issues).

## Build it yourself

Found is written in Rust and drawn with [gpui](https://www.gpui.rs). With Xcode and Rust 1.100.0 installed:

```sh
scripts/build.sh --run
```

[Contributing to Found](CONTRIBUTING.md) covers setup, conventions, and how to send changes. [Building and releasing Found](docs/development.md) covers the architecture, tests, snapshots, the installer, and how releases are made.

## License

Found is licensed under the [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`). You are free to study, modify, and redistribute the code under the same license.

The **Found** name and app icon (`assets/icon.svg`, `app/resources/AppIcon.icns`) are not licensed for forks or unofficial distributions — if you publish a modified version, please give it a distinct name and icon and make it clear it is not official.

Third-party notices are included in `app/LICENSE-GPUI` (Apache-2.0), `app/LICENSE-LUCIDE` (ISC), and **Settings > About > View Licenses…**.
