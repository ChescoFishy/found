# Everything Found does

The [README](../README.md) is the short version of this page.

## Finding things

- A command palette (⌥⌘K) for folders, files, themes and every menu command. It opens with the places and commands you are likely to want, and ⌘Return shows a file in its folder
- Search as you type that ignores accents and word order, marks what it matched and puts the best match first. It also understands `*.rs`, `>10mb`, `today`, `kind:image`, `folder:src` and `text:orbit`, which looks inside files up to 64 MB and marks what it found in Info
- Type in a folder to go to a file: every match is underlined, and ⌘A selects them all
- Go to Folder (⇧⌘G, or click the path) with Tab completion and a few letters of each step, as in `~/p/or/s`. A copied path can be pasted there. ⌘Return opens it in a new tab
- Each arrow in the path lists the folders next to that one (⌥⌘↑), and holding Back or Forward lists where you were

## Looking at files

- Code and text to read beside the list, in the details (⌘I) or as the last column, with light coloring from the theme
- Tables in the same place: the first 500 rows of a `.csv` or `.tsv`, of a `.json` with a list of flat objects, and of a SQLite database, with a menu to choose the table. Databases are only read, and nothing is ever written next to them. What an app has not yet moved from the `-wal` file into the database is not shown
- Item counts or folder sizes in the list (View menu)
- View, order, icon size and list columns for all folders in Settings (⌘,) or for one folder and those inside it (⌘J)
- Icons that resize with a pinch, ⌘+ and ⌘−, or the slider

## Two panes (⇧⌘2)

- F5 copies and F6 moves across, ⌥⌘→ goes to the other pane, and dragging the line between them makes one wider (double-click for halves)
- Compare Panes (⌃⌘C) marks what is only here, newer, older or different by name, date and size. Select Differences picks what is worth copying over

## Working with files

- Cut and paste files with ⌘X and ⌘V, or paste with the button that appears next to the path
- Undo for moves, copies, renames and trash, also with a button right after each
- When a name is taken, Found shows both files with the newer and the larger one marked, and says what each answer does
- Copy the path of a file (⌥⌘C), or only its name, or the path from your home, the project or the other pane
- New file (⌥⌘N), open in Terminal (⌥⌘T). Duplicate is ⌘U, not ⌘D as in Finder; any shortcut can be changed in Settings > Shortcuts
- Gather files with ⇧⌘S or drop them on the Shelf toolbar icon. Its badge counts each folder once. Drag one item, or the handle in front to drag the whole shelf. Choose Copy, Move, or Ask Every Time in Settings > Files > Shelf. Hold Option while dragging to copy

## Archives

- A `.zip`, `.tar`, `.tar.gz`, `.tar.bz2` or `.tar.xz` opens like a folder with a double-click or ⌘↓, in every view, with tabs, the path, Back and Forward. So do their short names, such as `.tgz`, and `.jar`, `.war`, `.whl`, `.apk` and the like
- Read code and text inside with ⌘I or in the last column, search with ⌘F, and press Space for Quick Look. Opening a file takes out just that one, to a private place that is emptied later, so changes to it are not kept
- Take things out with ⌘C and ⌘V, F5 to the other pane, or by dragging them to a folder in Found. Extract Here and Extract To… (File menu, or a right click) take out what is chosen or everything. They show progress, ask about names that are taken and can be undone
- Archives can only be read. What would change one is not offered, and the status bar says so
- Names that lead out of the archive are left out and named afterward, and nothing that is there is written over. Files that need a password are listed but can't be opened
- Open in Default App hands an archive to the app macOS has for it. To unpack on opening, as Finder does, turn off Settings > Files > Open archives like folders

Dragging from an archive to another app does not work yet. Take the file out first.

## Routines

- When you move files that have something in common from one folder to another for the third time, Found offers to do it by itself, in the corner of the window. Moves you undo don't count. Create makes the routine, Not Now asks again after a month at the earliest, and Never for This is for good
- It proposes the narrowest pattern that fits, such as `invoice-*.pdf`, and nothing at all if that would also take files you left there. `*` stands for anything, `?` for one letter and `{png,jpg}` for one of several
- A routine moves files that arrive while Found is open, once they are complete: not while a browser is still downloading, the file still grows or an app is writing to it. Several files make one notice, with Undo. A file you put back stays
- Files that were already there stay. Apply to Files Already Here… shows which ones would move, and then moves them
- Nothing is replaced: if the name is taken, the new file gets another one. Hidden files, folders and links are left alone
- If a folder is missing or its disk is not connected, the routine pauses and says so. Found never makes the folder. One that was renamed or moved is followed
- Settings > Routines lists them with what each did last. Turn them on or off, change the pattern and the folders, delete one, or write one yourself
- To notice a habit, Found keeps the names of the files in your last 40 moves, for 30 days, in its own settings folder. Turning suggestions off deletes them

## The window

- Tabs for folders: middle-click one anywhere, drop files on a tab, reopen closed tabs (⇧⌘T). Each keeps its selection and place, and windows and tabs come back at the next launch
- A toolbar with the buttons you choose: every command, tags, sharing, the shelf and folders of your own (View > Customize Toolbar…)
- Customize the sidebar in Settings > Sidebar or View > Edit Sidebar. Drag folders and sections or use the arrows to reorder them. Choose icon style, size, row spacing and how many folders appear in Most Used. Select a folder to change its sidebar name, symbol or color
- Trackpad gestures: swipe with two fingers to go back and forward (or three, as set in System Settings > Trackpad > More Gestures), force click a file for Quick Look. The side buttons of a mouse go back and forward too

## Themes and motion

Finder-like follows macOS Finder in light and dark, with native folders, a translucent sidebar, compact striped lists and separate path and status bars. Choose it in View > Theme or Settings > Themes.

Found and Lumen share a translucent sidebar, raised toolbar buttons, alternating rows and subtle gradients. Found keeps neutral grays and the system accent. Lumen adds a cool blue tint. Settings and View Options (⌘J) use the same grouped controls and switches in every theme. Panels and sections ease open and closed, and controls respond to hover and selection. With Reduce Motion on, changes use short fades or happen immediately. Turn off Animate changes in Settings > General to disable these effects.

View > Theme, or Settings > Themes with a preview of each, changes the whole look, not just the colors: surfaces, type, density, how a chosen row is marked, folders, where the path sits and how things move. The row height in Settings makes a theme's own rows a little lower or higher.

Settings > Themes shows every theme as a small window in its own colors, type and shapes. Click one, or go from one to the next with the arrow keys. Appearance makes Found light or dark whatever macOS is set to, also in View > Appearance. Use another theme in the dark gives each its own theme: click the light or the dark sample, or press Tab, to say which one you are choosing.

Adjust opens what can be changed about every theme. The accent, selection color and sidebar tint take swatches or six-digit hex colors. An arrow at the end of a line gives back the theme’s own, and Use Theme’s Own does so for all of them. Save keeps the theme and its adjustments under a name, in a group of its own. Copy as Text and Paste Theme, in the menu next to it, pass a theme on as a few lines of text. Everything pasted is checked first.

You can also adjust the shape of tabs and toolbar groups, path bar visibility (also View > Show Path Bar), its pill shape, rows plain, with lines or alternating and how much they differ, the dividers between parts, and gradients. Until one is touched the theme decides, and they stay when the theme changes. A hidden path bar still comes back for Go to Folder and for messages.

## The first launch

The first time Found opens, a short animated introduction shows four things it does differently from Finder, then sets up the theme, how folders look and Full Disk Access. The theme is Finder-like, Found or Custom, which opens every theme and the colors to mix with it. It can be skipped at any point, and Settings > General > Replay Introduction… plays it again. It never shows by itself to someone who already has settings. If Found quits halfway, as macOS asks after giving Full Disk Access, the introduction goes on from the same page.

## Settings and tabs

Settings are saved in `~/Library/Application Support/app.found.Found.gpui`, never in your folders. The open windows and tabs come back at the next launch. Closed tabs can be reopened as long as their window is open.

## Updates

Once a day Found looks for a new release on GitHub and says so in the corner of its windows. Found > Check for Updates… asks right away, and Settings > General turns the daily look off. Installing takes one click: Found downloads the release, checks it, takes its own place on the disk and opens again with the same windows.

Found does not open an archive before its signature, size and SHA-256 are right, and only takes an app that is newer than the one that runs.
