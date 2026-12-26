import AppKit

/// A menu command that can also sit in the toolbar as a button. It uses the
/// menu's own action, so both do the same and are available at the same times.
struct ToolbarCommand {
    let id: NSToolbarItem.Identifier
    let label: String
    /// Said in the tooltip and the customization sheet where the label is short.
    let fullName: String
    let symbol: String
    /// The picture while what the button switches is on.
    let symbolWhenOn: String?
    let action: Selector

    init(
        _ id: String, _ label: String, _ symbol: String, on symbolWhenOn: String? = nil,
        fullName: String? = nil, _ action: Selector
    ) {
        self.id = .init(id)
        self.label = label
        self.fullName = fullName ?? label
        self.symbol = symbol
        self.symbolWhenOn = symbolWhenOn
        self.action = action
    }

    /// In the order the customization sheet shows them.
    static let all: [ToolbarCommand] = [
        // Going places
        .init("enclosingFolder", L("Enclosing Folder"), "arrow.up", #selector(PaneController.goUp)),
        .init("goToFolder", L("Go to Folder"), "arrow.right.circle", #selector(BrowserWindowController.goToFolder)),
        .init("palette", L("Commands"), "command", fullName: L("Command Palette"),
              #selector(BrowserWindowController.showCommandPalette(_:))),
        // What the window shows
        .init("newTab", L("New Tab"), "rectangle.stack.badge.plus", #selector(NSResponder.newWindowForTab(_:))),
        .init("newWindow", L("New Window"), "macwindow.badge.plus", #selector(AppDelegate.newWindow)),
        .init("secondPane", L("Two Panes"), "rectangle.split.2x1", on: "rectangle.split.2x1.fill",
              #selector(BrowserWindowController.toggleSecondPane)),
        .init("inspector", L("Info"), "sidebar.trailing", #selector(BrowserWindowController.getInfo)),
        .init("hiddenFiles", L("Hidden Files"), "square.dashed", on: "square.dashed.inset.filled",
              fullName: L("Show Hidden Files"), #selector(PaneController.toggleHidden)),
        .init("folderSizes", L("Folder Sizes"), "chart.pie", on: "chart.pie.fill",
              fullName: L("Show Folder Sizes"), #selector(AppDelegate.toggleFolderSizes)),
        .init("foldersFirst", L("Folders First"), "folder", on: "folder.fill", #selector(PaneController.toggleFoldersFirst)),
        .init("viewOptions", L("View Options"), "slider.horizontal.3", #selector(PaneController.showViewOptions)),
        .init("smallerIcons", L("Smaller Icons"), "minus.magnifyingglass", #selector(PaneController.makeIconsSmaller)),
        .init("largerIcons", L("Larger Icons"), "plus.magnifyingglass", #selector(PaneController.makeIconsLarger)),
        // Making files
        .init("newFolder", L("New Folder"), "folder.badge.plus", #selector(PaneController.newFolder)),
        .init("newFile", L("New File"), "doc.badge.plus", #selector(PaneController.newFile)),
        // The clipboard
        .init("cut", L("Cut"), "scissors", #selector(PaneController.cut(_:))),
        .init("copy", L("Copy"), "doc.on.doc", #selector(PaneController.copy(_:))),
        .init("paste", L("Paste"), "doc.on.clipboard", #selector(PaneController.paste(_:))),
        .init("pasteMoving", L("Move Here"), "arrow.right.doc.on.clipboard", fullName: L("Move Item Here"),
              #selector(PaneController.pasteMoving)),
        .init("copyPath", L("Copy Path"), "link", #selector(PaneController.copyPath)),
        // What is selected
        .init("openInNewTab", L("Open in New Tab"), "arrow.up.forward.square", #selector(PaneController.openInNewTab)),
        .init("quickLook", L("Quick Look"), "eye", #selector(PaneController.togglePreview)),
        .init("rename", L("Rename"), "pencil", #selector(PaneController.renameSelection)),
        .init("duplicate", L("Duplicate"), "plus.square.on.square", #selector(PaneController.duplicateSelection)),
        .init("compress", L("Compress"), "archivebox", #selector(PaneController.compressSelection)),
        .init("addToSidebar", L("Add to Sidebar"), "star", #selector(PaneController.addToFavorites)),
        .init("terminal", L("Terminal"), "terminal", fullName: L("Open in Terminal"),
              #selector(PaneController.openInTerminal)),
        .init("trash", L("Delete"), "trash", fullName: L("Move to Trash"), #selector(PaneController.moveToTrash)),
        .init("emptyTrash", L("Empty Trash"), "trash.slash", #selector(AppDelegate.emptyTrash)),
        .init("undo", L("Undo"), "arrow.uturn.backward", Selector(("undo:"))),
        .init("redo", L("Redo"), "arrow.uturn.forward", Selector(("redo:"))),
    ]

    static let byID = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })

    /// The same command as the menus have it: what actions and validation expect.
    func menuItem() -> NSMenuItem { NSMenuItem(title: label, action: action, keyEquivalent: "") }
}

/// A toolbar button that opens a menu of commands for the active pane.
struct ToolbarMenu {
    let id: NSToolbarItem.Identifier
    let label: String
    let symbol: String
    let items: (PaneController) -> [NSMenuItem]
    let isUseful: (PaneController) -> Bool

    static let all: [ToolbarMenu] = [
        .init(id: .init("sort"), label: L("Sort By"), symbol: "arrow.up.arrow.down",
              items: { _ in entries(of: MainMenu.sortItem()) }, isUseful: { _ in true }),
        .init(id: .init("tags"), label: L("Tags"), symbol: "tag",
              items: { entries(of: MainMenu.tagsItem(selection: $0.selection)) }, isUseful: { $0.selectionCount > 0 }),
        .init(id: .init("shelf"), label: L("Shelf"), symbol: "tray", items: { _ in
            [
                entry(L("Add to Shelf"), #selector(PaneController.addToShelf(_:))), .separator(),
                entry(L("Copy Shelf Here"), #selector(PaneController.copyShelfHere(_:))),
                entry(L("Move Shelf Here"), #selector(PaneController.moveShelfHere(_:))), .separator(),
                entry(L("Clear Shelf"), #selector(PaneController.clearShelf(_:))),
            ]
        }, isUseful: { $0.selectionCount > 0 || !ShelfStore.shared.isEmpty }),
        .init(id: .init("otherPane"), label: L("Other Pane"), symbol: "arrow.left.arrow.right", items: { _ in
            [
                entry(L("Copy to Other Pane"), #selector(PaneController.copyToOtherPane)),
                entry(L("Move to Other Pane"), #selector(PaneController.moveToOtherPane)),
            ]
        }, isUseful: { $0.selectionCount > 0 && $0.host?.otherPane(than: $0) != nil }),
    ]

    static let byID = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })

    private static func entry(_ title: String, _ action: Selector) -> NSMenuItem {
        NSMenuItem(title: title, action: action, keyEquivalent: "")
    }

    /// Take the entries out of a submenu made for the menu bar.
    private static func entries(of item: NSMenuItem) -> [NSMenuItem] {
        let entries = item.submenu?.items ?? []
        item.submenu?.removeAllItems()
        return entries
    }
}
