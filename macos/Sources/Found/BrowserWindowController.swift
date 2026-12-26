import AppKit

/// A window (or tab): sidebar, one or two panes, and the inspector.
final class BrowserWindowController: NSWindowController, NSWindowDelegate {
    private(set) static var open: Set<BrowserWindowController> = []

    private let split = NSSplitViewController()
    private let sidebar = SidebarController()
    private let inspector = InspectorController()
    private let inspectorItem: NSSplitViewItem
    private var panes: [PaneController] = []
    private(set) var activePane: PaneController
    private var palette: CommandPaletteController?
    private var focusObservation: NSKeyValueObservation?
    private var inspectorObservation: NSKeyValueObservation?

    private let navigation = NSToolbarItemGroup(
        itemIdentifier: .init("navigation"), images: [
            NSImage(systemSymbolName: "chevron.left", accessibilityDescription: L("Back"))!,
            NSImage(systemSymbolName: "chevron.right", accessibilityDescription: L("Forward"))!,
        ], selectionMode: .momentary, labels: [L("Back"), L("Forward")], target: nil, action: nil)
    private let viewModes = NSToolbarItemGroup(
        itemIdentifier: .init("viewModes"), images: [
            NSImage(systemSymbolName: "square.grid.2x2", accessibilityDescription: L("as Icons"))!,
            NSImage(systemSymbolName: "list.bullet", accessibilityDescription: L("as List"))!,
            NSImage(systemSymbolName: "rectangle.split.3x1", accessibilityDescription: L("as Columns"))!,
        ], selectionMode: .selectOne, labels: [L("as Icons"), L("as List"), L("as Columns")], target: nil, action: nil)
    private let searchItem = NSSearchToolbarItem(itemIdentifier: .init("search"))

    /// Open a window on `folder`, as a tab of `sibling` if given.
    @discardableResult
    static func show(_ folder: String, asTabOf sibling: NSWindow? = nil, inBackground: Bool = false) -> BrowserWindowController {
        show(TabState(folder: folder), asTabOf: sibling, inBackground: inBackground)
    }

    /// A tab goes right after `sibling` unless it has a place of its own. In
    /// the background it reads nothing from the disk until it is looked at.
    @discardableResult
    static func show(
        _ state: TabState, asTabOf sibling: NSWindow? = nil, at index: Int? = nil,
        inBackground: Bool = false, frame: String? = nil
    ) -> BrowserWindowController {
        let controller = BrowserWindowController(state)
        guard let window = controller.window as? BrowserWindow else { return controller }
        open.insert(controller)
        if let sibling {
            if let index, let group = sibling.tabGroup {
                group.insertWindow(window, at: min(index, group.windows.count))
            } else {
                sibling.addTabbedWindow(window, ordered: .above)
            }
        } else {
            if let frame {
                window.setFrame(from: frame)
            } else if let front = NSApp.mainWindow as? BrowserWindow {
                // On top of the other it would look as if nothing had happened.
                window.setFrame(front.frame, display: false)
                window.cascadeTopLeft(from: window.cascadeTopLeft(from: .zero))
            }
            window.showTabBarIfWanted()
        }
        if !inBackground {
            controller.wake()
            window.makeKeyAndOrderFront(nil)
            controller.activePane.focus()
        }
        Session.changed()
        return controller
    }

    private init(_ state: TabState) {
        let panes = state.panes.map(PaneController.init)
        activePane = panes[state.panes.indices.contains(state.active) ? state.active : 0]
        inspectorItem = NSSplitViewItem(inspectorWithViewController: inspector)
        let window = BrowserWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1080, height: 660),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered, defer: true)
        super.init(window: window)

        let sidebarItem = NSSplitViewItem(sidebarWithViewController: sidebar)
        sidebarItem.minimumThickness = 170
        sidebarItem.maximumThickness = 320
        inspectorItem.minimumThickness = 220
        inspectorItem.maximumThickness = 380
        inspectorItem.isCollapsed = true
        split.addSplitViewItem(sidebarItem)
        split.addSplitViewItem(inspectorItem)
        panes.forEach(add)
        assignRoles()
        sidebar.onGo = { [weak self] in self?.activePane.go(to: $0) }
        sidebar.onOpenTab = { [weak self] in self?.openTab($0) }

        window.contentViewController = split
        window.setContentSize(NSSize(width: 1080, height: 660))
        window.minSize = NSSize(width: 560, height: 320)
        window.tabbingIdentifier = "browser"
        window.isReleasedWhenClosed = false
        window.isRestorable = false // Session does that, tab by tab
        window.delegate = self
        window.center()
        window.setFrameAutosaveName("Browser")
        setUpToolbar(window)
        split.splitView.layoutSubtreeIfNeeded()
        split.splitView.setPosition(210, ofDividerAt: 0)
        splitEvenly()
        for change in [Notification.Name.NSUndoManagerWillUndoChange, .NSUndoManagerWillRedoChange] {
            NotificationCenter.default.addObserver(
                self, selector: #selector(willUndo), name: change, object: FileOperations.shared.undoManager)
        }

        focusObservation = window.observe(\.firstResponder) { [weak self] window, _ in
            DispatchQueue.main.async { self?.focusMoved(to: window.firstResponder) }
        }
        inspectorObservation = inspectorItem.observe(\.isCollapsed, options: [.initial]) { [weak self] item, _ in
            self?.inspector.isOpen = !item.isCollapsed
        }
        TabDrop.attach(to: self)
        paneChanged(activePane)
    }

    required init?(coder: NSCoder) { fatalError() }

    func windowWillClose(_ notification: Notification) {
        palette?.tearDown()
        palette = nil
        Session.tabWillClose(self)
        BrowserWindowController.open.remove(self)
    }
    func windowDidBecomeKey(_ notification: Notification) {
        wake()
        // Also when Found comes back from another app. At launch the window goes first.
        DispatchQueue.main.async { Clipboard.check() }
        Session.changed()
    }
    /// Closing the tab in front can bring up another without giving it the keyboard.
    func windowDidChangeOcclusionState(_ notification: Notification) {
        if window?.occlusionState.contains(.visible) == true { wake() }
    }
    func windowDidResignKey(_ notification: Notification) { palette?.close() }

    @objc private func willUndo(_ notification: Notification) {
        guard window?.isKeyWindow == true, let manager = notification.object as? UndoManager else { return }
        if notification.name == .NSUndoManagerWillUndoChange {
            activePane.announce(L("Undone: %@", manager.undoActionName), symbol: "arrow.uturn.backward")
        } else {
            activePane.announce(L("Redone: %@", manager.redoActionName), symbol: "arrow.uturn.forward")
        }
    }

    func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? { FileOperations.shared.undoManager }

    override func newWindowForTab(_ sender: Any?) {
        openTab(Preferences.newTabsStartOver ? AppDelegate.startFolder : activePane.folder)
    }
    func openTab(_ folder: String, inBackground: Bool = false) {
        BrowserWindowController.show(folder, asTabOf: window, inBackground: inBackground)
    }

    /// Everything needed to open this tab again.
    var state: TabState {
        TabState(panes: panes.map(\.state), active: panes.firstIndex { $0 === activePane } ?? 0)
    }

    /// The tab is about to be seen for the first time.
    private func wake() { panes.forEach { $0.wake() } }

    // MARK: Panes

    private func add(_ pane: PaneController) {
        pane.host = self
        panes.append(pane)
        let item = NSSplitViewItem(viewController: pane)
        item.minimumThickness = 260
        split.insertSplitViewItem(item, at: panes.count)
    }

    func otherPane(than pane: PaneController) -> PaneController? { panes.first { $0 !== pane } }

    @objc func toggleSecondPane(_ sender: Any?) {
        // Both ways the new layout is there at once, instead of being worked
        // out again for every frame.
        if let other = otherPane(than: activePane) {
            split.removeSplitViewItem(split.splitViewItem(for: other)!)
            panes.removeAll { $0 === other }
        } else {
            let pane = PaneController(.init(folder: activePane.folder))
            add(pane)
            pane.wake()
            splitEvenly()
            Motion.arrive(pane.view, from: CGVector(dx: 60, dy: 0))
        }
        activePane.showNewWidth()
        assignRoles()
        Session.changed()
    }

    /// Two panes share the room between them. AppKit may wrap a pane in a view
    /// of its own, so its frame alone does not say where it is.
    private func splitEvenly() {
        guard panes.count == 2 else { return }
        let view = split.splitView
        view.layoutSubtreeIfNeeded()
        let room = panes.map { $0.view.convert($0.view.bounds, to: view) }
        view.setPosition((room[0].minX + room[1].maxX) / 2, ofDividerAt: 1)
    }

    private func assignRoles() {
        for pane in panes { pane.role = panes.count == 1 ? .only : pane === activePane ? .active : .waiting }
    }

    private func focusMoved(to responder: NSResponder?) {
        guard let view = responder as? NSView,
              let pane = panes.first(where: { view.isDescendant(of: $0.view) }), pane !== activePane else { return }
        activePane = pane
        assignRoles()
        paneChanged(pane)
        selectionChanged(in: pane, selection: pane.selection)
    }

    /// Commands still go to the active pane when the sidebar has the focus.
    override func supplementalTarget(forAction action: Selector, sender: Any?) -> Any? {
        activePane.responds(to: action) ? activePane : super.supplementalTarget(forAction: action, sender: sender)
    }

    func paneChanged(_ pane: PaneController) {
        guard pane === activePane, let window else { return }
        let path = pane.folder
        window.title = SidebarController.quickName(for: path)
        window.tab.toolTip = path
        window.representedURL = path.fileURL
        Session.changed()
        // Resolve localized title (e.g. Desktop -> Escritorio) off the main thread.
        // A tab nobody has looked at yet leaves the disk alone.
        if !pane.isAsleep {
            DispatchQueue.global(qos: .utility).async { [weak self, weak window] in
                let localized = FileManager.default.displayName(atPath: path)
                DispatchQueue.main.async {
                    guard let self, self.activePane.folder == path, let window, window.title != localized else { return }
                    window.title = localized
                }
            }
        }
        sidebar.highlight(path)
        navigation.subitems[0].isEnabled = pane.canGoBack
        navigation.subitems[1].isEnabled = pane.canGoForward
        viewModes.selectedIndex = pane.viewMode.rawValue
        if searchItem.searchField.stringValue.trimmingCharacters(in: .whitespaces) != pane.searchText {
            searchItem.searchField.stringValue = pane.searchText
        }
    }

    func selectionChanged(in pane: PaneController, selection: [FileItem]) {
        if pane === activePane { inspector.show(selection) }
    }

    // MARK: Window commands

    @objc func find(_ sender: Any?) { searchItem.beginSearchInteraction() }
    @objc func getInfo(_ sender: Any?) {
        // Letting the split view animate would lay out every file again for
        // every frame; this does it once.
        inspectorItem.isCollapsed.toggle()
        panes.forEach { $0.showNewWidth() }
        if !inspectorItem.isCollapsed { Motion.arrive(inspector.view, from: CGVector(dx: 60, dy: 0)) }
    }

    @objc func showCommandPalette(_ sender: Any?) {
        if let palette, palette.isShown {
            palette.close()
            return
        }
        if !activePane.isSearching { searchItem.endSearchInteraction() }
        let target = palette ?? CommandPaletteController(host: self)
        palette = target
        target.show()
    }
    @objc func goToFavorite(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String { activePane.go(to: path) }
    }

    @objc func goToFolder(_ sender: Any?) { activePane.editPath(sender) }
}

// MARK: - Toolbar

extension BrowserWindowController: NSToolbarDelegate, NSSearchFieldDelegate {
    private func setUpToolbar(_ window: NSWindow) {
        navigation.isNavigational = true
        navigation.autovalidates = false
        navigation.subitems.forEach { $0.autovalidates = false }
        navigation.target = self
        navigation.action = #selector(navigate)
        navigation.label = L("Back/Forward")
        viewModes.target = self
        viewModes.action = #selector(pickViewMode)
        viewModes.label = L("View")
        searchItem.searchField.delegate = self
        searchItem.preferredWidthForSearchField = 200
        for (item, name) in zip(navigation.subitems + viewModes.subitems, navigation.subitems.map(\.label) + viewModes.subitems.map(\.label)) {
            item.toolTip = name
        }
        searchItem.searchField.placeholderString = L("Search this folder")
        searchItem.searchField.toolTip = L("Filter with kind:image, ext:pdf, size:>10mb, date:week")

        let toolbar = NSToolbar(identifier: "browser")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        window.toolbarStyle = .unified
        window.toolbar = toolbar
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.toggleSidebar, .sidebarTrackingSeparator, navigation.itemIdentifier, .flexibleSpace,
         viewModes.itemIdentifier, .init("secondPane"), .init("newFolder"), searchItem.itemIdentifier,
         .inspectorTrackingSeparator, .flexibleSpace, .init("inspector")]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    func toolbar(
        _ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool
    ) -> NSToolbarItem? {
        switch identifier.rawValue {
        case "navigation": navigation
        case "viewModes": viewModes
        case "search": searchItem
        case "secondPane": button(identifier, "rectangle.split.2x1", L("Two Panes"), #selector(toggleSecondPane))
        case "newFolder": button(identifier, "folder.badge.plus", L("New Folder"), #selector(newFolderInPane))
        case "inspector": button(identifier, "sidebar.trailing", L("Info"), #selector(getInfo))
        default: nil
        }
    }

    private func button(_ id: NSToolbarItem.Identifier, _ symbol: String, _ label: String, _ action: Selector) -> NSToolbarItem {
        let item = NSToolbarItem(itemIdentifier: id)
        item.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
        item.label = label
        item.toolTip = label
        item.isBordered = true
        item.target = self
        item.action = action
        return item
    }

    @objc private func newFolderInPane() { if !activePane.isSearching { activePane.newFolder(nil) } }

    @objc private func navigate(_ sender: NSToolbarItemGroup) {
        sender.selectedIndex == 0 ? activePane.goBack() : activePane.goForward()
    }

    @objc private func pickViewMode(_ sender: NSToolbarItemGroup) {
        ViewMode(rawValue: sender.selectedIndex).map(activePane.setViewMode)
    }

    func controlTextDidChange(_ notification: Notification) {
        activePane.setSearch(searchItem.searchField.stringValue)
    }

    /// Return and the down arrow move from the search box into the results.
    /// Escape ends the search and gives the keyboard back to the files.
    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        if selector == #selector(cancelOperation(_:)) {
            searchItem.searchField.stringValue = ""
            activePane.setSearch("")
            activePane.focus()
            return true
        }
        guard selector == #selector(insertNewline(_:)) || selector == #selector(moveDown(_:)),
              let first = activePane.items.first else { return false }
        activePane.focus()
        activePane.select([first.path])
        return true
    }
}
