# FoundGpui compared with Found

Done means implemented. Manual checks are listed separately.

- Done — separate toolchain, signed bundle, Rust engine and virtual list.
- Done — folder navigation, history, range and disjoint selection, keyboard navigation and type ahead.
- Partial — sidebar and title bar have basic controls. No editing yet.
- Partial — cached system icons by type, no thumbnails yet.
- Done — virtual icon grid, pinch, sorting, folder-specific sparse preferences with inheritance, hidden files, row density and dates.
- Partial — outline, two-column drill-down, image thumbnails, directory change watching and folder sizes. No recursive metadata stream, column resizing, long column chains or offline identity recovery.
- Partial — settings and view options use panels in the main window. Advanced customization still pending.
- Done — create, duplicate, copy, move, safe rename, trash, delete and Empty Trash confirmation, copy/move conflicts, progress, cancellation and undo/redo. Replacement and permanent deletion have no undo, as in Swift.
- Done — cut, copy, paste, paste button, path parsing, completion, copy path and Terminal.
- Partial — batch rename has all three modes and preview in one field. Renaming uses a sheet. Compression uses zip and requires one parent.
- Partial — file drags in and out and internal drops are wired. Incoming native drops copy, since gpui passes paths without the source mask.
- Partial — Finder tags and legacy label bits, Quick Look via qlmanage. No live preview selection sync.
- Missing — search, commands, split, inspector, shelf, tabs, customization, themes. Stage 4.
- Missing — menus, complete shortcuts, Spanish, motion and full accessibility. Stage 5.

Checked launch, selection, opening a folder and Back in the debug bundle.
Checked view switching, thumbnail, child column, options and external file creation in the running bundle.
Checked rename, undo, redo, duplicate, batch preview, permanent delete cancellation and relative path navigation in a scratch folder.
