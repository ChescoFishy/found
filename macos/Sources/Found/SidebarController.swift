import AppKit

/// The sidebar of a window: the sections and places of `SidebarStore`.
final class SidebarController: NSViewController, NSOutlineViewDelegate {
    var onGo: ((String) -> Void)?
    var onOpenTab: ((String) -> Void)?

    let outline = SidebarOutlineView()
    private(set) lazy var tree = SidebarTree(outline)
    /// The folder on show in the pane.
    private(set) var current = ""
    private var isHighlighting = false
    private var isRenaming = false
    private var size = SidebarStore.shared.layout.iconSize
    private var ownHighlight = NSTableView.SelectionHighlightStyle.regular
    private let scroll = NSScrollView()
    private var tabBarObservation: NSKeyValueObservation?
    var lookPopover: NSPopover?

    static var mountedVolumes: [(path: String, name: String)] { SidebarStore.shared.mountedVolumes }

    override func loadView() {
        let column = NSTableColumn(identifier: .init("place"))
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .sourceList
        outline.floatsGroupRows = false
        // The sizes are Found's own, whatever the system's are.
        outline.rowSizeStyle = .custom
        ownHighlight = outline.selectionHighlightStyle
        outline.delegate = self
        outline.onLeave = { [weak self] in self?.update() }
        tree.takesFiles = true
        tree.refresh = { [weak self] in self?.refresh($0) }
        let menu = NSMenu()
        menu.delegate = self
        outline.menu = menu
        addTabClicks()
        scroll.documentView = outline
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        // The system's sidebar paints over a scroll view's own background.
        view = Surface()
        scroll.frame = view.bounds
        scroll.autoresizingMask = [.width, .height]
        view.addSubview(scroll)
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)

        NotificationCenter.default.addObserver(
            self, selector: #selector(update), name: SidebarStore.changed, object: nil)
        update()
    }

    private func dress() {
        let look = Style.look
        outline.rowHeight = look.sidebarRowHeight(size)
        // The system paints a source list's selection itself, in its own
        // colors; a theme's rows do it instead.
        // Changing this selects the row again, which is not a click on it.
        isHighlighting = true
        defer { isHighlighting = false }
        outline.selectionHighlightStyle = look.isSystem ? ownHighlight : .none
        (view as? Surface)?.fill = look.sidebar
        view.needsLayout = true
    }

    override func viewWillAppear() {
        super.viewWillAppear()
        // The tab bar comes and goes without a new layout here.
        tabBarObservation = view.window?.observe(\.contentLayoutRect) { [weak self] _, _ in
            self?.view.needsLayout = true
        }
    }

    /// Below the low toolbar the system leaves room for the tabs here too,
    /// though they are only next to the sidebar.
    override func viewDidLayout() {
        super.viewDidLayout()
        var toolbar: CGFloat?
        if Style.look.theme.window.hasCompactToolbar, let window = view.window,
           let button = window.standardWindowButton(.closeButton), button.window === window {
            let middle = button.convert(NSPoint(x: button.bounds.midX, y: button.bounds.midY), to: nil).y
            toolbar = 2 * (window.frame.height - middle)
        }
        let own = view.safeAreaInsets.top - view.additionalSafeAreaInsets.top
        let extra = toolbar.map { own - $0 > 10 ? $0 - own : 0 } ?? 0
        if view.additionalSafeAreaInsets.top != extra {
            view.additionalSafeAreaInsets = NSEdgeInsets(top: extra, left: 0, bottom: 0, right: 0)
        }
    }

    @objc private func restyle() {
        dress()
        tree.reload()
        highlight(current)
    }

    @objc private func update() {
        // A new row would take the name being typed away.
        guard !isRenaming else { return }
        let store = SidebarStore.shared
        if size != store.layout.iconSize {
            size = store.layout.iconSize
            outline.rowHeight = Style.look.sidebarRowHeight(size)
            outline.reloadData()
        }
        tree.show(store.shown.map { section in
            guard section.id == SidebarLayout.Section.mostUsed, outline.isInUse else { return section }
            return holdingStill(section)
        })
        highlight(current)
    }

    /// Most Used as it was, for as long as someone is about to click in it:
    /// folders leave when they no longer belong and new ones fill up the end,
    /// but nothing changes places.
    private func holdingStill(_ section: SidebarSection) -> SidebarSection {
        guard let old = tree.sections.first(where: { $0.section.id == section.id })?.section.places else { return section }
        let candidates = Set(SidebarStore.shared.mostUsedCandidates)
        let count = SidebarStore.shared.layout.mostUsedCount
        var held = section
        let staying = old.filter { candidates.contains($0.path) }
        let new = section.places.filter { place in !staying.contains { $0.path == place.path } }
        held.places = Array((staying + new).prefix(count))
        return held
    }

    /// The name macOS shows for a well-known folder, without asking the disk.
    static func quickName(for path: String) -> String {
        let home = NSHomeDirectory()
        return switch path {
        case home: FileItem.shown(home.fileName)
        case "/Applications": L("Applications")
        case home + "/Desktop": L("Desktop")
        case home + "/Documents": L("Documents")
        case home + "/Downloads": L("Downloads")
        case home + "/Pictures": L("Pictures")
        case home + "/Movies": L("Movies")
        case home + "/Music": L("Music")
        default: path == "/" ? "/" : FileItem.shown(path.fileName)
        }
    }

    func highlight(_ path: String) {
        current = path
        isHighlighting = true
        defer { isHighlighting = false }
        let row = tree.node(at: path).map { outline.row(forItem: $0) } ?? -1
        if row < 0 {
            outline.deselectAll(nil)
        } else if outline.selectedRow != row {
            outline.selectRowIndexes([row], byExtendingSelection: false)
        }
    }

    // MARK: Rows

    func outlineView(_ outlineView: NSOutlineView, isGroupItem item: Any) -> Bool { item is SidebarSectionNode }
    func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool { item is SidebarPlaceNode }

    func outlineView(_ outlineView: NSOutlineView, rowViewForItem item: Any) -> NSTableRowView? {
        Style.look.isSystem ? nil : SidebarRowView()
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor column: NSTableColumn?, item: Any) -> NSView? {
        let isPlace = item is SidebarPlaceNode
        let identifier = NSUserInterfaceItemIdentifier((isPlace ? "place" : "section") + "\(Style.look.version)")
        let cell = outlineView.makeView(withIdentifier: identifier, owner: nil) as? SidebarCell
            ?? SidebarCell(identifier, withSymbol: isPlace)
        fill(cell, item)
        return cell
    }

    private func fill(_ cell: SidebarCell, _ item: Any) {
        if let node = item as? SidebarPlaceNode {
            cell.show(node.place, size: size)
            let path = node.place.path
            cell.onEject = { SidebarController.eject(path) }
        } else if let node = item as? SidebarSectionNode {
            cell.label.stringValue = node.section.title
        }
    }

    private func cell(for node: NSObject) -> SidebarCell? {
        let row = outline.row(forItem: node)
        return row < 0 ? nil : outline.view(atColumn: 0, row: row, makeIfNecessary: false) as? SidebarCell
    }

    private func refresh(_ node: NSObject) { cell(for: node).map { fill($0, node) } }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        guard !isHighlighting, !tree.isUpdating,
              let node = outline.item(atRow: outline.selectedRow) as? SidebarPlaceNode else { return }
        onGo?(node.place.path)
    }

    func outlineViewItemDidCollapse(_ notification: Notification) { rememberState(of: notification, isCollapsed: true) }
    func outlineViewItemDidExpand(_ notification: Notification) { rememberState(of: notification, isCollapsed: false) }

    private func rememberState(of notification: Notification, isCollapsed: Bool) {
        guard !tree.isUpdating, let node = notification.userInfo?["NSObject"] as? SidebarSectionNode else { return }
        SidebarStore.shared.edit(nil) {
            $0.change(section: node.section.id) { $0.isCollapsed = isCollapsed }
        }
        highlight(current)
    }

    // MARK: Editing in place

    /// Type a new name over the old one. An empty name brings back the original.
    func rename(_ node: NSObject) {
        guard let cell = cell(for: node) else { return }
        isRenaming = true
        let old = cell.label.stringValue
        cell.label.edit { [weak self] typed in
            guard let self else { return }
            self.isRenaming = false
            if let typed, typed != old { SidebarStore.shared.rename(node, to: typed) }
            self.update()
            // A title stays lit up after typing until it is loaded again.
            if node is SidebarSectionNode {
                self.tree.reload()
                self.highlight(self.current)
            }
        }
    }

    func showLook(of node: SidebarPlaceNode) {
        let row = outline.row(forItem: node)
        guard row >= 0 else { return }
        lookPopover = SidebarLookController.show(for: node.place.path, at: outline.rect(ofRow: row), of: outline)
    }

    @objc func edit(_ sender: Any?) {
        if let window = view.window { SidebarEditor.show(on: window) }
    }
}

// MARK: - Opening in a new tab: ⌘-click, or the middle button

extension SidebarController {
    private func addTabClicks() {
        let click = NSClickGestureRecognizer(target: self, action: #selector(middleClick))
        click.buttonMask = 1 << 2
        outline.addGestureRecognizer(click)
    }

    @objc private func middleClick(_ click: NSClickGestureRecognizer) {
        openPlace(at: click.location(in: outline))
    }

    /// Asked before a click changes the selection, also on the place that is
    /// selected already, which ⌘ would otherwise deselect.
    func selectionShouldChange(in outlineView: NSOutlineView) -> Bool {
        guard let event = NSApp.currentEvent, event.type == .leftMouseDown || event.type == .leftMouseUp,
              event.modifierFlags.contains(.command) else { return true }
        openPlace(at: outline.convert(event.locationInWindow, from: nil))
        return false
    }

    private func openPlace(at point: NSPoint) {
        if let place = outline.item(atRow: outline.row(at: point)) as? SidebarPlaceNode { onOpenTab?(place.place.path) }
    }
}
