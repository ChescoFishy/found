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
    private var toolbar: ToolbarController?
    private var focusObservation: NSKeyValueObservation?
    private var inspectorObservation: NSKeyValueObservation?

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
        toolbar = ToolbarController(host: self)
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(lookChanged), name: Style.changed, object: nil)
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

    // MARK: Look

    /// In the look of before; only tabs behind others ever are.
    private var isOutdated = false
    private static var isCatchingUp = false

    /// What is on show changes at once. With many tabs open the ones behind it
    /// would make that take long, so they follow one at a time.
    @objc private func lookChanged() {
        guard let window, window.isVisible, window.tabGroup?.selectedWindow ?? window === window else {
            isOutdated = true
            return BrowserWindowController.catchUp()
        }
        restyle()
    }

    private static func catchUp() {
        guard !isCatchingUp else { return }
        isCatchingUp = true
        // Without a pause several would share one turn of the main thread.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
            isCatchingUp = false
            guard let next = open.first(where: \.isOutdated) else { return }
            next.restyle()
            catchUp()
        }
    }

    private func restyle() {
        isOutdated = false
        dress()
        sidebar.restyle()
        inspector.restyle()
        panes.forEach { $0.restyle() }
    }

    private func dress() {
        let look = Style.look
        window?.toolbarStyle = look.theme.window.hasCompactToolbar ? .unifiedCompact : .unified
        window?.backgroundColor = look.window
        // Files that stop below the toolbar leave it nothing to stand out from.
        window?.titlebarAppearsTransparent = look.theme.window.margin > 0 || look.theme.bar.edge == .top
        // The palette is made once and kept; the next one comes in the new look.
        palette?.tearDown()
        palette = nil
    }

    func windowWillClose(_ notification: Notification) {
        palette?.tearDown()
        palette = nil
        Session.tabWillClose(self)
        BrowserWindowController.open.remove(self)
    }
    func windowDidBecomeKey(_ notification: Notification) {
        wake()
        // Also when Found comes back from another app. At launch the window goes first.
        DispatchQueue.main.async { [weak self] in
            Clipboard.check()
            self?.toolbar?.refresh()
        }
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
    private func wake() {
        if isOutdated { restyle() }
        panes.forEach { $0.wake() }
    }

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
        toolbar?.refresh()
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
        toolbar?.paneChanged()
    }

    func selectionChanged(in pane: PaneController, selection: [FileItem]) {
        guard pane === activePane else { return }
        inspector.show(selection)
        toolbar?.refresh()
    }

    // MARK: Window commands

    @objc func find(_ sender: Any?) { toolbar?.beginSearch() }
    @objc func resetToolbar(_ sender: Any?) { ToolbarController.reset() }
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
        toolbar?.endSearch()
        let target = palette ?? CommandPaletteController(host: self)
        palette = target
        target.show()
    }
    @objc func editSidebar(_ sender: Any?) { sidebar.edit(sender) }
    @objc func goToFavorite(_ sender: NSMenuItem) {
        if let path = sender.representedObject as? String { activePane.go(to: path) }
    }

    @objc func goToFolder(_ sender: Any?) { activePane.editPath(sender) }
}
