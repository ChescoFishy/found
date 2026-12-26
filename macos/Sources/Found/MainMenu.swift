import AppKit

enum MainMenu {
    static func make() -> NSMenu {
        let main = NSMenu()
        for menu in [app(), file(), edit(), view(), go(), window()] {
            let item = NSMenuItem()
            item.submenu = menu
            main.addItem(item)
        }
        return main
    }

    private static func item(
        _ title: String, _ action: Selector, _ key: String = "",
        _ modifiers: NSEvent.ModifierFlags = .command, tag: Int = 0
    ) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.keyEquivalentModifierMask = modifiers
        item.tag = tag
        return item
    }

    private static func menu(_ title: String, _ items: [NSMenuItem]) -> NSMenu {
        let menu = NSMenu(title: title)
        items.forEach(menu.addItem)
        return menu
    }

    private static func special(_ key: Int) -> String { String(UnicodeScalar(UInt16(key))!) }

    private static func app() -> NSMenu {
        let services = NSMenuItem(title: L("Services"), action: nil, keyEquivalent: "")
        services.submenu = NSMenu()
        NSApp.servicesMenu = services.submenu
        return menu("Found", [
            item(L("About Found"), #selector(NSApplication.orderFrontStandardAboutPanel(_:))),
            .separator(),
            item(L("Settings…"), #selector(AppDelegate.showSettings), ","),
            .separator(),
            item(L("Empty Trash…"), #selector(AppDelegate.emptyTrash), "\u{8}", [.command, .shift]),
            .separator(),
            services,
            .separator(),
            item(L("Hide Found"), #selector(NSApplication.hide(_:)), "h"),
            item(L("Hide Others"), #selector(NSApplication.hideOtherApplications(_:)), "h", [.command, .option]),
            item(L("Show All"), #selector(NSApplication.unhideAllApplications(_:))),
            .separator(),
            item(L("Quit Found"), #selector(NSApplication.terminate(_:)), "q"),
        ])
    }

    private static func file() -> NSMenu {
        menu(L("File"), [
            item(L("New Window"), #selector(AppDelegate.newWindow), "n"),
            item(L("New Tab"), #selector(NSResponder.newWindowForTab(_:)), "t"),
            item(L("New Folder"), #selector(PaneController.newFolder), "n", [.command, .shift]),
            item(L("New File"), #selector(PaneController.newFile), "n", [.command, .option]),
            .separator(),
            item(L("Open"), #selector(PaneController.openSelection), "o"),
            item(L("Open in New Tab"), #selector(PaneController.openInNewTab), "o", [.command, .control]),
            // With tabs, macOS turns this into Close Tab and adds Close Window.
            item(L("Close"), #selector(NSWindow.performClose(_:)), "w"),
            item(L("Reopen Closed Tab"), #selector(AppDelegate.reopenClosedTab), "t", [.command, .shift]),
            .separator(),
            item(L("Get Info"), #selector(BrowserWindowController.getInfo), "i"),
            item(L("Rename"), #selector(PaneController.renameSelection)),
            item(L("Duplicate"), #selector(PaneController.duplicateSelection), "d"),
            item(L("Compress"), #selector(PaneController.compressSelection)),
            item(L("Quick Look"), #selector(PaneController.togglePreview), "y"),
            tagsItem(),
            .separator(),
            item(L("Add to Shelf"), #selector(PaneController.addToShelf(_:)), "s", [.command, .shift]),
            item(L("Copy Shelf Here"), #selector(PaneController.copyShelfHere(_:))),
            item(L("Move Shelf Here"), #selector(PaneController.moveShelfHere(_:))),
            item(L("Clear Shelf"), #selector(PaneController.clearShelf(_:))),
            .separator(),
            item(L("Copy to Other Pane"), #selector(PaneController.copyToOtherPane), special(NSF5FunctionKey), []),
            item(L("Move to Other Pane"), #selector(PaneController.moveToOtherPane), special(NSF6FunctionKey), []),
            .separator(),
            item(L("Add to Sidebar"), #selector(PaneController.addToFavorites), "t", [.command, .control]),
            item(L("Open in Terminal"), #selector(PaneController.openInTerminal), "t", [.command, .option]),
            .separator(),
            item(L("Move to Trash"), #selector(PaneController.moveToTrash), "\u{8}"),
            item(L("Delete Immediately…"), #selector(PaneController.deleteForever), "\u{8}", [.command, .option]),
            .separator(),
            item(L("Find"), #selector(BrowserWindowController.find), "f"),
        ])
    }

    private static func edit() -> NSMenu {
        menu(L("Edit"), [
            item(L("Undo"), Selector(("undo:")), "z"),
            item(L("Redo"), Selector(("redo:")), "z", [.command, .shift]),
            .separator(),
            item(L("Cut"), #selector(NSText.cut(_:)), "x"),
            item(L("Copy"), #selector(NSText.copy(_:)), "c"),
            item(L("Paste"), #selector(NSText.paste(_:)), "v"),
            item(L("Move Item Here"), #selector(PaneController.pasteMoving), "v", [.command, .option]),
            item(L("Copy Path"), #selector(PaneController.copyPath), "c", [.command, .option]),
            item(L("Select All"), #selector(NSResponder.selectAll(_:)), "a"),
        ])
    }

    static func tagsItem(target: AnyObject? = nil, selection: [FileItem]? = nil) -> NSMenuItem {
        let submenu = NSMenu(title: L("Tags"))
        for color in FinderTagColor.allCases {
            let entry = item(color.title, #selector(PaneController.toggleTag(_:)), tag: color.rawValue)
            entry.image = color.dotImage()
            // macOS 27 hides pictures in menus, but here the color is the point.
            if #available(macOS 27, *) { entry.preferredImageVisibility = .visible }
            entry.target = target
            if let selection, !selection.isEmpty {
                let known = selection.compactMap { FinderTags.shared.cached(for: $0) }
                if known.count == selection.count {
                    let withColor = known.filter { $0.contains(where: { $0.colorIndex == color.rawValue }) }.count
                    entry.state = withColor == 0 ? .off : (withColor == selection.count ? .on : .mixed)
                }
            }
            submenu.addItem(entry)
        }
        submenu.addItem(.separator())
        let clear = item(L("Remove All Tags"), #selector(PaneController.clearTags(_:)))
        clear.target = target
        submenu.addItem(clear)
        let root = NSMenuItem(title: L("Tags"), action: nil, keyEquivalent: "")
        root.submenu = submenu
        return root
    }

    static func sortItem() -> NSMenuItem {
        let names: [(Core.Order.Key, String)] = [
            (.name, L("Name")), (.kind, L("Kind")), (.modified, L("Date Modified")),
            (.created, L("Date Created")), (.size, L("Size")),
        ]
        let sort = NSMenuItem(title: L("Sort By"), action: nil, keyEquivalent: "")
        sort.submenu = menu(L("Sort By"), names.map { key, name in
            item(name, #selector(PaneController.changeOrder), tag: Int(key.rawValue))
        } + [.separator(), item(L("Folders First"), #selector(PaneController.toggleFoldersFirst))])
        return sort
    }

    private static func themeItem() -> NSMenuItem {
        let root = NSMenuItem(title: L("Theme"), action: nil, keyEquivalent: "")
        root.submenu = menu(L("Theme"), Theme.all.enumerated().map { index, theme in
            let entry = item(theme.name, #selector(AppDelegate.changeTheme(_:)), tag: index)
            entry.toolTip = L(theme.idea)
            entry.image = theme.swatch
            return entry
        })
        return root
    }

    private static func view() -> NSMenu {
        let mode = #selector(PaneController.changeViewMode)
        return menu(L("View"), [
            item(L("as Icons"), mode, "1", tag: ViewMode.icons.rawValue),
            item(L("as List"), mode, "2", tag: ViewMode.list.rawValue),
            item(L("as Columns"), mode, "3", tag: ViewMode.columns.rawValue),
            .separator(),
            sortItem(),
            .separator(),
            item(L("Larger Icons"), #selector(PaneController.makeIconsLarger), "+"),
            item(L("Smaller Icons"), #selector(PaneController.makeIconsSmaller), "-"),
            .separator(),
            themeItem(),
            .separator(),
            item(L("Two Panes"), #selector(BrowserWindowController.toggleSecondPane), "2", [.command, .shift]),
            item(L("Toggle Sidebar"), #selector(NSSplitViewController.toggleSidebar(_:)), "s", [.command, .control]),
            item(L("Always Show Tab Bar"), #selector(NSWindow.toggleTabBar(_:))),
            item(L("Edit Sidebar…"), #selector(BrowserWindowController.editSidebar(_:))),
            .separator(),
            item(L("Show Hidden Files"), #selector(PaneController.toggleHidden), ".", [.command, .shift]),
            item(L("Show Folder Sizes"), #selector(AppDelegate.toggleFolderSizes)),
            item(L("View Options for This Folder…"), #selector(PaneController.showViewOptions), "j"),
            .separator(),
            item(L("Hide Toolbar"), #selector(NSWindow.toggleToolbarShown(_:))),
            item(L("Customize Toolbar…"), #selector(NSWindow.runToolbarCustomizationPalette(_:))),
            item(L("Reset Toolbar"), #selector(BrowserWindowController.resetToolbar)),
        ])
    }

    private static func go() -> NSMenu {
        let home = NSHomeDirectory()
        // Static localized titles avoid synchronous disk/TCC checks on launch.
        let places: [(String, String, String, NSEvent.ModifierFlags)] = [
            (home, L("Home"), "h", [.command, .shift]),
            (home + "/Desktop", L("Desktop"), "d", [.command, .shift]),
            (home + "/Documents", L("Documents"), "o", [.command, .shift]),
            (home + "/Downloads", L("Downloads"), "l", [.command, .option]),
            ("/Applications", L("Applications"), "a", [.command, .shift]),
        ]
        return menu(L("Go"), [
            item(L("Back"), #selector(PaneController.goBack(_:)), "["),
            item(L("Forward"), #selector(PaneController.goForward(_:)), "]"),
            item(L("Enclosing Folder"), #selector(PaneController.goUp), special(NSUpArrowFunctionKey)),
            item(L("Open Selection"), #selector(PaneController.openSelection), special(NSDownArrowFunctionKey)),
            .separator(),
        ] + places.map { path, title, key, modifiers in
            let place = item(title, #selector(BrowserWindowController.goToFavorite), key, modifiers)
            place.representedObject = path
            return place
        } + [
            .separator(),
            item(L("Go to Folder…"), #selector(BrowserWindowController.goToFolder), "g", [.command, .shift]),
            item(L("Go to Copied Path"), #selector(PaneController.goToCopiedPath)),
            item(L("Command Palette…"), #selector(BrowserWindowController.showCommandPalette(_:)), "k"),
        ])
    }

    private static func tabItems() -> [NSMenuItem] {
        // Safari's shortcuts work too, without a second line for each.
        let more = [
            item(L("Show Next Tab"), #selector(NSWindow.selectNextTab(_:)), "}"),
            item(L("Show Previous Tab"), #selector(NSWindow.selectPreviousTab(_:)), "{"),
        ]
        let numbered = NSMenuItem(title: L("Go to Tab"), action: nil, keyEquivalent: "")
        numbered.submenu = menu(L("Go to Tab"), (1...9).map { number in
            item(number == 9 ? L("Last Tab") : "", #selector(BrowserWindow.goToTab), "\(number)", [.command, .control], tag: number)
        })
        for item in more + numbered.submenu!.items { item.allowsKeyEquivalentWhenHidden = true }
        for item in more { item.isHidden = true }
        return [
            .separator(),
            item(L("Show Next Tab"), #selector(NSWindow.selectNextTab(_:)), "\t", .control),
            item(L("Show Previous Tab"), #selector(NSWindow.selectPreviousTab(_:)), "\u{19}", [.control, .shift]),
        ] + more + [
            numbered,
            item(L("Show All Tabs"), #selector(NSWindow.toggleTabOverview(_:)), "\\", [.command, .shift]),
            .separator(),
            item(L("Duplicate Tab"), #selector(BrowserWindow.duplicateTab)),
            item(L("Move Tab to New Window"), #selector(NSWindow.moveTabToNewWindow(_:))),
            item(L("Close Other Tabs"), #selector(BrowserWindow.closeOtherTabs)),
            item(L("Merge All Windows"), #selector(NSWindow.mergeAllWindows(_:))),
        ]
    }

    private static func window() -> NSMenu {
        let menu = menu(L("Window"), [
            item(L("Minimize"), #selector(NSWindow.performMiniaturize(_:)), "m"),
            item(L("Zoom"), #selector(NSWindow.performZoom(_:))),
        ] + tabItems())
        NSApp.windowsMenu = menu
        return menu
    }
}
