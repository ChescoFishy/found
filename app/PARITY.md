# FoundGpui compared with Found

Found is the Swift app in `macos/`, FoundGpui the one in `app/`. State of
26 December 2026. Three groups: what was tried in the running app, what only
tests or the code speak for, and what is missing or different.

## Tried in the running app (30)

Through posted keys, clicks and drags. After file work the disk was compared
with what the window said, always on throwaway copies.

1. Opening folders, Back, Forward, Enclosing Folder, range and separate
   selection, keys and type-ahead.
2. List, icons and columns, with thumbnails, sorting and hidden files.
3. Folders opened inside the list.
4. View options, and a folder that keeps a view of its own.
5. Column width and order, sidebar width, scroll bar.
6. Changes by other apps show up; an open folder is followed when it moves.
7. New folder and file, rename, batch rename, duplicate, compress.
8. Copy, cut, paste, Paste Into.
9. Conflicts: Replace, Keep Both, Merge, Cancel.
10. Move to Trash, Delete Immediately and its question.
11. Undo and redo. Replacing and deleting for good have none, as in Found.
12. Dragging within the app: move, copy with Option, into folders, the path bar
    and empty space. A folder can't be dropped into itself.
13. Every Trash shortcut, in the sidebar and the toolbar, with undo.
14. A copy of 10,000 files goes on to its end after its window closes.
15. Tags.
16. Quick Look, which follows the selection.
17. Go to Folder with completion, and the path bar.
18. Search in a folder.
19. The command palette.
20. Two panes and commands between them, the inspector.
21. The shelf.
22. Tabs, new windows, Merge All Windows, and all of it back after a restart.
    Without windows the app stays open.
23. Editing the sidebar: order, sections, names, icons, colors, Add to Sidebar.
24. Shortcuts, visits and views follow a folder that was renamed or moved
    elsewhere, also while the app was closed.
25. Customizing the toolbar by dragging.
26. The ten themes. All were looked at; Drift and Cyanotype were compared with
    Found side by side, light and dark.
27. Settings and view options.
28. Menus with their shortcuts, checkmarks and unavailable commands.
29. Spanish in the windows that were opened.
30. Names and roles of all controls in the accessibility tree.

## Only covered by tests or the code (10)

1. Spanish for every text: a test looks for texts without a translation.
2. Contrast of the main text in every theme, light and dark: a test.
3. Reduce Motion, and animations turned off in Settings.
4. Increase Contrast.
5. Dragging files to and from other apps.
6. Ejecting disks and what happens when one is unplugged.
7. Undo when parts of it fail: tests, not in the window.
8. A new window from the Dock when none is open. New Window in the menu was
   tried.
9. Move Item Here.
10. View options that reach the folders inside, or all folders.

VoiceOver itself was never used, only the tree it reads. Pinching and scrolling
were only tried with posted events, not on a trackpad.

## Missing or different (13)

1. Files dropped from other apps: gpui does not say which operations the other
   app allows. The rule is Found's own: move on one disk, copy across disks or
   with Option.
2. The search field, palette and popovers are opaque instead of glass, and
   toolbar groups lack the glass edge.
3. Two themes use other fonts, as gpui can't reach the condensed and expanded
   cuts of the system font: Avenir Next Condensed and Verdana.
4. Tabs are drawn by the app, not by macOS, so tab commands of macOS itself
   don't know them.
5. Closed tabs belong to their window. After the window closes, Reopen Closed
   Tab can't bring them back.
6. VoiceOver can step the icon size slider, but not set a value directly.
7. Themes in Settings are chosen by click or from the View menu, not with the
   arrow keys.
8. A shortcut taken out of the sidebar, whose folder is moved elsewhere before
   the removal is undone, comes back at the old place.
9. A frame can wait for the display inside gpui when input comes faster than
   the display hands back its buffers. That is waiting, not work, but it delays
   what comes next.
10. Memory is higher: 80 MB after launch, 137 MB after 10,000 icons, at most
    190 MB and then steady near 150 MB over 30 rounds through two such folders.
    Found was measured at 62 to 80 MB.
11. Apps that hide `.app` in a name with letters that look alike are shown with
    the ending. Found does not check this.
12. Several files of one name dropped together with Replace: the second is kept
    next to the first. By its code Found lets it replace the first, which is then lost;
    this was not tried.
13. Quitting during a job stops it without a question. Found does the same.
