import AppKit

/// The toolbar of one window. Which items it has, their order and whether they
/// show labels is the user's choice; macOS keeps that the same in every window
/// and saves it, because all of them share one identifier.
final class ToolbarController: NSObject {
    private(set) weak var host: BrowserWindowController?
    private let toolbar = NSToolbar(identifier: "browser")
    private lazy var strip = SearchStrip(
        placeholder: L("Search this folder"), toolTip: ToolbarController.searchHelp, delegate: self)
    private var isRefreshPending = false

    private static let navigation = NSToolbarItem.Identifier("navigation")
    private static let viewModes = NSToolbarItem.Identifier("viewModes")
    private static let search = NSToolbarItem.Identifier("search")
    private static let searchHelp = L("Filter with kind:image, ext:pdf, size:>10mb, date:week")

    static let defaultItems: [NSToolbarItem.Identifier] = [
        .toggleSidebar, .sidebarTrackingSeparator, navigation, .flexibleSpace,
        viewModes, .init("secondPane"), .init("newFolder"), .init("paste"), search,
        .inspectorTrackingSeparator, .flexibleSpace, .init("inspector"),
    ]

    init(host: BrowserWindowController) {
        self.host = host
        super.init()
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        toolbar.allowsUserCustomization = true
        toolbar.autosavesConfiguration = true
        host.window?.toolbarStyle = .unified
        host.window?.toolbar = toolbar
        for change in [Preferences.changed, ViewSettings.changed, ShelfStore.changed] {
            NotificationCenter.default.addObserver(self, selector: #selector(refresh), name: change, object: nil)
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(foldersChanged), name: ToolbarFolders.changed, object: nil)
    }

    // MARK: Keeping up with the pane

    /// The active pane shows another folder, view or search.
    func paneChanged() {
        guard let pane = host?.activePane else { return }
        if let group = item(ToolbarController.navigation) as? NSToolbarItemGroup {
            group.subitems[0].isEnabled = pane.canGoBack
            group.subitems[1].isEnabled = pane.canGoForward
        }
        (item(ToolbarController.viewModes) as? NSToolbarItemGroup)?.selectedIndex = pane.viewMode.rawValue
        for field in searchFields where field.stringValue.trimmingCharacters(in: .whitespaces) != pane.searchText {
            field.stringValue = pane.searchText
        }
        if !pane.isSearching, isStripOpen, strip.field.currentEditor() == nil { closeStrip() }
        refresh()
    }

    /// Ask every button whether it can be used, once for all the changes that
    /// happen together. macOS asks too, but only well after an event.
    @objc func refresh() {
        guard !isRefreshPending else { return }
        isRefreshPending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.isRefreshPending = false
            // Not `validateVisibleItems`, which would also ask the two groups
            // that only `paneChanged` knows about.
            self.toolbar.visibleItems?.filter(\.autovalidates).forEach { $0.validate() }
        }
    }

    private func item(_ id: NSToolbarItem.Identifier) -> NSToolbarItem? {
        toolbar.items.first { $0.itemIdentifier == id }
    }

    // MARK: Commands

    /// Buttons always act on files, even while the search field has the focus.
    private func target(for action: Selector) -> NSObject? {
        let candidates: [NSObject?] = [
            host?.activePane, host, host?.contentViewController, host?.window, NSApp.delegate as? NSObject,
        ]
        return candidates.lazy.compactMap { $0 }.first { $0.responds(to: action) }
    }

    func state(of command: ToolbarCommand) -> (isEnabled: Bool, isOn: Bool) {
        guard let host, let target = target(for: command.action) else { return (false, false) }
        let item = command.menuItem()
        let isEnabled = if let pane = target as? PaneController {
            pane.validate(item, whileTyping: pane.isRenaming)
        } else {
            (target as? NSMenuItemValidation)?.validateMenuItem(item) ?? true
        }
        if command.action == #selector(BrowserWindowController.toggleSecondPane) {
            item.state = host.otherPane(than: host.activePane) == nil ? .off : .on
        }
        return (isEnabled, item.state == .on)
    }

    @objc func runCommand(_ sender: Any?) {
        let id = (sender as? NSToolbarItem)?.itemIdentifier
            ?? (sender as? NSMenuItem)?.identifier.map { NSToolbarItem.Identifier($0.rawValue) }
        guard let command = id.flatMap({ ToolbarCommand.byID[$0] }), let target = target(for: command.action) else { return }
        leaveTextField()
        NSApp.sendAction(command.action, to: target, from: command.menuItem())
        refresh()
    }

    /// Commands and their menus leave typed text alone; from the toolbar they
    /// are meant for the files.
    private func leaveTextField() {
        guard host?.window?.firstResponder is NSText else { return }
        // Left to itself the search field would close later, and take the focus
        // away from a name that the command lets you type.
        searchInToolbar?.endSearchInteraction()
        host?.activePane.focus()
    }

    @objc private func navigate(_ sender: NSToolbarItemGroup) {
        sender.selectedIndex == 0 ? host?.activePane.goBack() : host?.activePane.goForward()
    }

    @objc private func pickViewMode(_ sender: NSToolbarItemGroup) {
        guard let mode = ViewMode(rawValue: sender.selectedIndex) else { return }
        host?.activePane.setViewMode(mode)
    }

    // MARK: Arranging

    /// Show the customization sheet, over a window that has the toolbar.
    static func customize() {
        let window = NSApp.orderedWindows.first { $0.windowController is BrowserWindowController }
            ?? BrowserWindowController.show(AppDelegate.startFolder).window
        window?.makeKeyAndOrderFront(nil)
        window?.runToolbarCustomizationPalette(nil)
    }

    /// Put back the items and look that Found comes with. ⌘Z brings back yours.
    static func reset() { arrange(defaultItems, .iconOnly) }

    private static func arrange(_ items: [NSToolbarItem.Identifier], _ mode: NSToolbar.DisplayMode) {
        // They are all the same one to the user, so any window's will do.
        guard let toolbar = NSApp.windows.lazy.compactMap({ $0.toolbar }).first(where: { $0.identifier == "browser" })
        else { return }
        let old = toolbar.items.map(\.itemIdentifier)
        let oldMode = toolbar.displayMode
        guard old != items || oldMode != mode else { return }
        let undo = FileOperations.shared.undoManager
        undo.registerUndo(withTarget: FileOperations.shared) { _ in arrange(old, oldMode) }
        undo.setActionName(L("Reset Toolbar"))
        toolbar.displayMode = mode
        if #available(macOS 15, *) {
            toolbar.itemIdentifiers = items
        } else {
            for _ in old { toolbar.removeItem(at: 0) }
            for (index, id) in items.enumerated() { toolbar.insertItem(withItemIdentifier: id, at: index) }
        }
    }
}

// MARK: - Items

extension ToolbarController: NSToolbarDelegate {
    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        ToolbarController.defaultItems
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [ToolbarController.navigation, ToolbarController.viewModes]
            + ToolbarMenu.all.map(\.id) + ToolbarCommand.all.map(\.id) + [ToolbarShareItem.id] + ToolbarFolders.ids
            + [ToolbarController.search, .toggleSidebar, .space, .flexibleSpace,
               .sidebarTrackingSeparator, .inspectorTrackingSeparator]
    }

    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar isReal: Bool
    ) -> NSToolbarItem? {
        let controller = isReal ? self : nil
        if let command = ToolbarCommand.byID[id] { return ToolbarCommandItem(command, controller: controller) }
        if let menu = ToolbarMenu.byID[id] { return ToolbarMenuItem(menu, controller: controller) }
        if ToolbarFolders.ids.contains(id) { return ToolbarFolderItem(id, controller: controller) }
        return switch id {
        case ToolbarShareItem.id: ToolbarShareItem(controller: controller)
        case ToolbarController.navigation: navigationItem()
        case ToolbarController.viewModes: viewModesItem(isReal: isReal)
        case ToolbarController.search: searchItem(isReal: isReal)
        default: nil
        }
    }

    func toolbarWillAddItem(_ notification: Notification) {
        // The new item is not in the toolbar yet.
        DispatchQueue.main.async { [weak self] in self?.paneChanged() }
    }

    private func navigationItem() -> NSToolbarItem {
        let item = group(
            ToolbarController.navigation, L("Back/Forward"),
            [("chevron.left", L("Back")), ("chevron.right", L("Forward"))], .momentary, #selector(navigate))
        item.isNavigational = true
        item.menuFormRepresentation = submenu(L("Back/Forward"), [
            NSMenuItem(title: L("Back"), action: #selector(PaneController.goBack(_:)), keyEquivalent: ""),
            NSMenuItem(title: L("Forward"), action: #selector(PaneController.goForward(_:)), keyEquivalent: ""),
        ])
        return item
    }

    private func viewModesItem(isReal: Bool) -> NSToolbarItem {
        let modes: [(symbol: String, label: String)] = [
            ("square.grid.2x2", L("as Icons")), ("list.bullet", L("as List")), ("rectangle.split.3x1", L("as Columns")),
        ]
        let item = group(ToolbarController.viewModes, L("View"), modes, .selectOne, #selector(pickViewMode))
        item.selectedIndex = (host?.activePane.viewMode ?? .list).rawValue
        // In the customization sheet there is room to show what it does.
        if !isReal { item.controlRepresentation = .expanded }
        item.menuFormRepresentation = submenu(L("View"), modes.enumerated().map { index, mode in
            let entry = NSMenuItem(title: mode.label, action: #selector(PaneController.changeViewMode), keyEquivalent: "")
            entry.tag = index
            return entry
        })
        return item
    }

    private func group(
        _ id: NSToolbarItem.Identifier, _ label: String, _ parts: [(symbol: String, label: String)],
        _ mode: NSToolbarItemGroup.SelectionMode, _ action: Selector
    ) -> NSToolbarItemGroup {
        let group = NSToolbarItemGroup(
            itemIdentifier: id,
            images: parts.map { NSImage(systemSymbolName: $0.symbol, accessibilityDescription: $0.label)! },
            selectionMode: mode, labels: parts.map(\.label), target: self, action: action)
        group.label = label
        group.paletteLabel = label
        group.autovalidates = false
        for (item, part) in zip(group.subitems, parts) {
            item.autovalidates = false
            item.toolTip = part.label
        }
        return group
    }

    private func submenu(_ title: String, _ items: [NSMenuItem]) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = NSMenu(title: title)
        items.forEach { item.submenu?.addItem($0) }
        return item
    }

    private func searchItem(isReal: Bool) -> NSToolbarItem {
        let item = NSSearchToolbarItem(itemIdentifier: ToolbarController.search)
        item.label = L("Search")
        item.paletteLabel = L("Search")
        item.preferredWidthForSearchField = 200
        // The last to go when the window gets too narrow for everything.
        item.visibilityPriority = .high
        item.searchField.placeholderString = L("Search this folder")
        item.searchField.toolTip = ToolbarController.searchHelp
        if isReal { item.searchField.delegate = self }
        // What a click does when there is only text to click on.
        let form = NSMenuItem(title: L("Search"), action: #selector(beginSearch), keyEquivalent: "")
        form.target = isReal ? self : nil
        item.menuFormRepresentation = form
        return item
    }
}

// MARK: - Menus of items

extension ToolbarController: NSMenuDelegate, NSMenuItemValidation, NSSharingServicePickerToolbarItemDelegate {
    func menuNeedsUpdate(_ menu: NSMenu) {
        guard let id = menu.identifier.map({ NSToolbarItem.Identifier($0.rawValue) }), let pane = host?.activePane else { return }
        menu.removeAllItems()
        if ToolbarFolders.ids.contains(id) { return fillFolderMenu(menu, id) }
        leaveTextField()
        // macOS takes the first entry for the title of the button and leaves it out.
        menu.addItem(withTitle: menu.title, action: nil, keyEquivalent: "").isHidden = true
        for item in ToolbarMenu.byID[id]?.items(pane) ?? [] {
            if item.action != nil { item.target = pane }
            menu.addItem(item)
        }
    }

    /// For commands in the overflow menu.
    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        guard item.action == #selector(runCommand(_:)), let id = item.identifier,
              let command = ToolbarCommand.byID[.init(id.rawValue)] else { return true }
        let state = state(of: command)
        item.state = state.isOn ? .on : .off
        return state.isEnabled
    }

    func items(for pickerToolbarItem: NSSharingServicePickerToolbarItem) -> [Any] {
        host?.activePane.selection.map { $0.url as NSURL } ?? []
    }

    // MARK: Folder shortcuts

    @objc private func foldersChanged() {
        toolbar.items.forEach { ($0 as? ToolbarFolderItem)?.showFolder() }
    }

    @objc func openFolderShortcut(_ sender: NSToolbarItem) { openFolder(sender.itemIdentifier) }

    private func openFolder(_ id: NSToolbarItem.Identifier) {
        guard let path = ToolbarFolders.path(for: id) else { return chooseFolder(for: id) }
        // A folder that is gone says so in the pane, as from anywhere else.
        host?.activePane.go(to: path)
    }

    private func fillFolderMenu(_ menu: NSMenu, _ id: NSToolbarItem.Identifier) {
        func add(_ title: String, _ action: Selector) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.representedObject = id
        }
        let isSet = ToolbarFolders.path(for: id) != nil
        if isSet {
            add(L("Open"), #selector(openChosenFolder))
            add(L("Open in New Tab"), #selector(openChosenFolderInTab))
            menu.addItem(.separator())
        }
        add(L("Use Current Folder"), #selector(useCurrentFolder))
        add(L("Choose Folder…"), #selector(pickFolder))
        if isSet { add(L("Forget Folder"), #selector(forgetFolder)) }
    }

    private func id(_ sender: NSMenuItem) -> NSToolbarItem.Identifier { sender.representedObject as! NSToolbarItem.Identifier }

    @objc private func openChosenFolder(_ sender: NSMenuItem) { openFolder(id(sender)) }
    @objc private func openChosenFolderInTab(_ sender: NSMenuItem) {
        if let path = ToolbarFolders.path(for: id(sender)) { host?.openTab(path) }
    }
    @objc private func useCurrentFolder(_ sender: NSMenuItem) { ToolbarFolders.set(host?.activePane.folder, for: id(sender)) }
    @objc private func pickFolder(_ sender: NSMenuItem) { chooseFolder(for: id(sender)) }
    @objc private func forgetFolder(_ sender: NSMenuItem) { ToolbarFolders.set(nil, for: id(sender)) }

    private func chooseFolder(for id: NSToolbarItem.Identifier) {
        guard let host, let window = host.window else { return }
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.directoryURL = host.activePane.folder.fileURL
        panel.message = L("Choose a folder for this button")
        panel.prompt = L("Choose")
        panel.beginSheetModal(for: window) { response in
            if response == .OK, let url = panel.url { ToolbarFolders.set(url.path, for: id) }
        }
    }
}

// MARK: - Search

extension ToolbarController: NSSearchFieldDelegate {
    private var searchInToolbar: NSSearchToolbarItem? { item(ToolbarController.search) as? NSSearchToolbarItem }
    private var isStripOpen: Bool { strip.parent != nil }
    private var searchFields: [NSSearchField] {
        [searchInToolbar?.searchField, isStripOpen ? strip.field : nil].compactMap { $0 }
    }

    @objc func beginSearch() {
        if let item = searchInToolbar, item.isVisible, toolbar.isVisible, toolbar.displayMode != .labelOnly {
            return item.beginSearchInteraction()
        }
        if !isStripOpen {
            strip.field.stringValue = host?.activePane.searchText ?? ""
            host?.window?.addTitlebarAccessoryViewController(strip)
        }
        host?.window?.makeFirstResponder(strip.field)
    }

    /// Put an empty search field away, for something else that takes text.
    func endSearch() {
        guard host?.activePane.isSearching == false else { return }
        searchInToolbar?.endSearchInteraction()
        closeStrip()
    }

    private func closeStrip() {
        if isStripOpen { strip.removeFromParent() }
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSSearchField else { return }
        host?.activePane.setSearch(field.stringValue)
    }

    /// Return and the down arrow move from the search box into the results.
    /// Escape ends the search and gives the keyboard back to the files.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard let pane = host?.activePane else { return false }
        if selector == #selector(NSResponder.cancelOperation(_:)) {
            (control as? NSSearchField)?.stringValue = ""
            pane.setSearch("")
            closeStrip()
            pane.focus()
            return true
        }
        guard selector == #selector(NSResponder.insertNewline(_:)) || selector == #selector(NSResponder.moveDown(_:)),
              let first = pane.items.first else { return false }
        pane.focus()
        pane.select([first.path])
        return true
    }
}
