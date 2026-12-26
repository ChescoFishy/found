import AppKit

/// Rows with details. Folders open in place with their triangle.
final class ListViewController: FileViewController, NSOutlineViewDataSource, NSOutlineViewDelegate {
    fileprivate enum Column: String, CaseIterable {
        case name, modified, size, kind, location

        var title: String {
            switch self {
            case .name: L("Name")
            case .modified: L("Date Modified")
            case .size: L("Size")
            case .kind: L("Kind")
            case .location: L("Location")
            }
        }

        var width: CGFloat {
            switch self {
            case .name: 320
            case .modified: 160
            case .size: 80
            case .kind: 140
            case .location: 260
            }
        }

        var sortKey: Core.Order.Key? {
            switch self {
            case .name: .name
            case .modified: .modified
            case .size: .size
            case .kind: .kind
            case .location: nil
            }
        }
    }

    private let outline = FileOutlineView()
    /// Narrow panes show when in as few letters as possible, to leave room for names.
    private var isCompact = false
    private var fullDateWidth = Column.modified.width
    /// Tracks how many children the outline currently believes exist for each parent path
    /// (empty string for root), so incremental diffs never mismatch AppKit's state.
    private var displayedCounts: [String: Int] = [:]
    /// Snapshot of root items so NSOutlineView's O(N) child queries avoid repeated store lookups.
    private var rootItems: [FileItem] = []
    private var shownFolder = ""
    private var wasSearching = false

    override func loadView() {
        for column in Column.allCases {
            let tableColumn = NSTableColumn(identifier: .init(column.rawValue))
            tableColumn.title = column.title
            tableColumn.width = column.width
            tableColumn.minWidth = column == .name ? 140 : column == .modified ? 130 : 60
            if let key = column.sortKey {
                let ascending = key == .name || key == .kind
                tableColumn.sortDescriptorPrototype = NSSortDescriptor(key: "\(key.rawValue)", ascending: ascending)
            }
            if column == .size { tableColumn.headerCell.alignment = .right }
            outline.addTableColumn(tableColumn)
        }
        outline.outlineTableColumn = outline.tableColumns[0]
        outline.pane = pane
        outline.style = .inset
        outline.rowHeight = Style.rowHeight
        outline.allowsMultipleSelection = true
        outline.columnAutoresizingStyle = .noColumnAutoresizing
        outline.autosaveName = "FoundList"
        outline.autosaveTableColumns = true
        outline.dataSource = self
        outline.delegate = self
        outline.target = self
        outline.doubleAction = #selector(doubleClick)
        outline.registerForDraggedTypes([.fileURL])
        outline.setDraggingSourceOperationMask([.copy, .move, .link], forLocal: false)
        outline.setDraggingSourceOperationMask([.copy, .move], forLocal: true)

        let scroll = NSScrollView()
        scroll.documentView = outline
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        view = scroll
        showOrder()
    }

    override var focusTarget: NSView { outline }
    /// The rows but not the header, which reads the same everywhere.
    override var movingPart: NSView { (view as? NSScrollView)?.contentView ?? view }

    override var selection: [FileItem] {
        let indexes = outline.selectedRowIndexes
        guard !indexes.isEmpty else { return [] }
        let rootItems = pane.items
        // Fast path when no non-empty subfolder is expanded: rows map 1:1 to `rootItems`.
        if outline.numberOfRows == rootItems.count {
            if indexes.count == rootItems.count { return rootItems }
            var out: [FileItem] = []
            out.reserveCapacity(indexes.count)
            indexes.forEach { row in
                if rootItems.indices.contains(row) { out.append(rootItems[row]) }
            }
            return out
        }
        var out: [FileItem] = []
        out.reserveCapacity(indexes.count)
        indexes.forEach { row in
            if let item = outline.item(atRow: row) as? FileItem { out.append(item) }
        }
        return out
    }

    override var selectionCount: Int { outline.selectedRowIndexes.count }

    override var count: Int { outline.numberOfRows }

    override func forEachVisible(_ body: (FileItem, NSView & FileFace) -> Void) {
        let visible = outline.rows(in: outline.visibleRect)
        for row in visible.location..<(visible.location + visible.length) {
            guard let item = outline.item(atRow: row) as? FileItem,
                  let cell = outline.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileCell else { continue }
            body(item, cell)
        }
    }

    override func reload(_ folder: String) {
        let sameView = shownFolder == pane.folder && wasSearching == pane.isSearching
        let selected = (sameView && selectionCount > 0) ? Set(selection.map(\.path)) : Set<String>()
        reloadInternal(folder, selecting: selected, reveal: false)
    }

    override func reload(_ folder: String, selecting: Set<String>) {
        reloadInternal(folder, selecting: selecting, reveal: true)
    }

    private func reloadInternal(_ folder: String, selecting: Set<String>, reveal: Bool) {
        isRestoring = true
        defer { isRestoring = false }
        showOrder()
        if view.bounds.width > 0 && view.bounds.width != fittedWidth {
            fittedWidth = view.bounds.width
            fitColumns()
        }

        let isRoot = folder == pane.folder || pane.isSearching
        if isRoot {
            shownFolder = pane.folder
            wasSearching = pane.isSearching
            rootItems = pane.items
            displayedCounts = [pane.folder: rootItems.count]
            outline.reloadData()
        } else if let parent = pane.store.item(atPath: folder), outline.row(forItem: parent) >= 0 {
            displayedCounts[folder] = pane.store.items(in: folder)?.count ?? 0
            outline.reloadItem(parent, reloadChildren: true)
        }
        select(selecting, reveal: reveal)
    }

    override func apply(diff: ListDiff, in folder: String, oldCount: Int) {
        showOrder()
        if diff.shouldReloadAll {
            reload(folder)
            return
        }
        if diff.isEmpty {
            return
        }

        let isRoot = (folder == pane.folder || pane.isSearching)
        let parentItem: FileItem?
        if isRoot {
            parentItem = nil
        } else {
            guard let item = pane.store.item(atPath: folder),
                  outline.row(forItem: item) >= 0,
                  outline.isItemExpanded(item) else {
                return
            }
            parentItem = item
        }

        let key = isRoot ? pane.folder : folder
        guard displayedCounts[key] == oldCount else {
            reload(folder)
            return
        }

        let newItems = isRoot ? pane.items : (pane.store.items(in: folder) ?? [])
        if isRoot { rootItems = newItems }
        displayedCounts[key] = newItems.count

        // Structural row-level updates preserve selection, scroll position and expanded folders!
        if !diff.removals.isEmpty || !diff.tableMoves.isEmpty || !diff.insertions.isEmpty {
            isRestoring = true
            let animated = diff.isSmall && !pane.isSearching
            Motion.changeRows(animated: animated) {
                outline.beginUpdates()
                if !diff.removals.isEmpty {
                    outline.removeItems(
                        at: diff.removals, inParent: parentItem, withAnimation: animated ? Motion.rowsOut : [])
                }
                for move in diff.tableMoves {
                    outline.moveItem(at: move.from, inParent: parentItem, to: move.to, inParent: parentItem)
                }
                if !diff.insertions.isEmpty {
                    outline.insertItems(
                        at: diff.insertions, inParent: parentItem, withAnimation: animated ? Motion.rowsIn : [])
                }
                outline.endUpdates()
            }
            isRestoring = false
        }

        // Refresh only visible cells whose metadata changed (size, modified date, etc.)
        if !diff.updates.isEmpty {
            let visible = outline.rows(in: outline.visibleRect)
            if visible.length > 0 {
                let visibleRange = visible.location..<(visible.location + visible.length)
                for idx in diff.updates where newItems.indices.contains(idx) {
                    let item = newItems[idx]
                    let row = outline.row(forItem: item)
                    guard visibleRange.contains(row) else { continue }
                    refreshVisibleRow(row, item: item)
                }
            }
        }
        pane.selectionChanged()
    }

    /// Updates visible cells in place without tearing down row views or interrupting edits.
    private func refreshVisibleRow(_ row: Int, item: FileItem) {
        if let nameCol = outline.outlineTableColumn.flatMap({ outline.tableColumns.firstIndex(of: $0) }),
           let cell = outline.view(atColumn: nameCol, row: row, makeIfNecessary: false) as? FileCell {
            cell.show(item)
        }
        if let rowView = outline.rowView(atRow: row, makeIfNecessary: false) as? ListRowView {
            rowView.showDetails(for: item, owner: self)
        }
    }

    fileprivate func detailText(for kind: Column, item: FileItem) -> String {
        switch kind {
        case .modified: isCompact ? Format.shortDate(item.entry.modified) : Format.date(item.entry.modified)
        case .size: Format.size(item.entry.size)
        case .kind: item.kind
        default: location(of: item.path.parentFolder)
        }
    }

    private func markVisibleDetailsNeedDisplay() {
        let visible = outline.rows(in: outline.visibleRect)
        guard visible.length > 0 else { return }
        for row in visible.location..<(visible.location + visible.length) {
            (outline.rowView(atRow: row, makeIfNecessary: false) as? ListRowView)?.invalidateDetails()
        }
    }

    /// Where a search result is, starting from the folder that was searched.
    private func location(of folder: String) -> String {
        guard folder.isInside(pane.folder), pane.folder != "/" else {
            return (folder as NSString).abbreviatingWithTildeInPath
        }
        let below = folder.dropFirst(pane.folder.count).split(separator: "/").map { FileItem.shown(String($0)) }
        return ([FileItem.shown(pane.folder.fileName)] + below).joined(separator: " › ")
    }

    /// Show the columns that apply and fit, and give the name what they leave.
    func fitColumns() {
        let width = view.bounds.width
        guard width > 0 else { return }
        setCompact(width < 600)
        for column in outline.tableColumns {
            let isHidden = switch Column(rawValue: column.identifier.rawValue) {
            case .location: !pane.isSearching
            // Where a result is says more than what kind of file it is.
            case .kind: width < (pane.isSearching ? 760 : 600)
            case .modified: width < 340
            case .size: width < 300
            default: false
            }
            if column.isHidden != isHidden { column.isHidden = isHidden }
        }
        let gap = outline.intercellSpacing.width
        let shown = outline.tableColumns.dropFirst().filter { !$0.isHidden }
        // The inset style keeps a margin on both sides.
        var room = width - 60
        if let location = shown.first(where: { $0.identifier.rawValue == Column.location.rawValue }) {
            let rest = shown.filter { $0 !== location }.map { $0.width + gap }.reduce(0, +)
            // The name comes first; the location gives way until neither fits.
            location.width = min(Column.location.width, max(location.minWidth, room - rest - gap - 180))
            room -= rest + location.width + gap
        } else {
            room -= shown.map { $0.width + gap }.reduce(0, +)
        }
        outline.tableColumns[0].width = max(140, room)
        markVisibleDetailsNeedDisplay()
    }

    private func setCompact(_ compact: Bool) {
        guard compact != isCompact, let index = outline.tableColumns.firstIndex(where: {
            $0.identifier.rawValue == Column.modified.rawValue
        }) else { return }
        isCompact = compact
        let column = outline.tableColumns[index]
        column.title = compact ? L("Modified") : Column.modified.title
        if compact { fullDateWidth = column.width }
        column.minWidth = compact ? 70 : 130
        column.width = compact ? 70 : fullDateWidth
        let visible = outline.rows(in: outline.visibleRect)
        if visible.length > 0 {
            for row in visible.location..<(visible.location + visible.length) {
                if let item = outline.item(atRow: row) as? FileItem,
                   let rowView = outline.rowView(atRow: row, makeIfNecessary: false) as? ListRowView {
                    rowView.showDetails(for: item, owner: self)
                }
            }
        }
    }

    private var fittedWidth: CGFloat = 0
    override func viewDidLayout() {
        super.viewDidLayout()
        guard view.bounds.width != fittedWidth else { return }
        fittedWidth = view.bounds.width
        fitColumns()
    }

    override func select(_ paths: Set<String>, reveal: Bool) {
        isRestoring = true
        if paths.isEmpty {
            if !outline.selectedRowIndexes.isEmpty {
                outline.deselectAll(nil)
            }
            isRestoring = false
            pane.selectionChanged()
            return
        }

        // O(k) lookup via store index when no subfolder is expanded, else item identity.
        var rows = IndexSet()
        if pane.isSearching {
            for path in paths {
                if let item = pane.searchItem(atPath: path) {
                    let row = outline.row(forItem: item)
                    if row >= 0 { rows.insert(row) }
                }
            }
        } else if outline.numberOfRows == rootItems.count {
            for path in paths {
                if let idx = pane.store.index(of: path, in: pane.folder) {
                    rows.insert(idx)
                }
            }
        } else {
            for path in paths {
                if let item = pane.store.item(atPath: path) {
                    let row = outline.row(forItem: item)
                    if row >= 0 { rows.insert(row) }
                }
            }
        }
        outline.selectRowIndexes(rows, byExtendingSelection: false)
        if reveal, let first = rows.first { outline.scrollRowToVisible(first) }
        isRestoring = false
        pane.selectionChanged()
    }

    override func scrollToTop(_ path: String) {
        let row: Int
        if !pane.isSearching, outline.numberOfRows == rootItems.count,
           let idx = pane.store.index(of: path, in: pane.folder) {
            row = idx
        } else if let item = pane.store.item(atPath: path) {
            row = outline.row(forItem: item)
        } else {
            return
        }
        if row >= 0 { (view as? NSScrollView)?.scrollToTop(outline.rect(ofRow: row).minY - (outline.headerView?.frame.height ?? 0)) }
    }

    override func nameField(for item: FileItem) -> NameField? {
        let row = outline.row(forItem: item)
        guard row >= 0 else { return nil }
        outline.scrollRowToVisible(row)
        return (outline.view(atColumn: 0, row: row, makeIfNecessary: true) as? FileCell)?.nameField
    }

    private func showOrder() {
        let order = pane.store.order
        let descriptor = NSSortDescriptor(key: "\(order.key.rawValue)", ascending: order.ascending)
        if outline.sortDescriptors.first?.key != descriptor.key
            || outline.sortDescriptors.first?.ascending != descriptor.ascending {
            isRestoring = true
            outline.sortDescriptors = [descriptor]
            isRestoring = false
        }
    }

    @objc private func doubleClick() {
        if outline.clickedRow >= 0 { pane.openSelection(nil) }
    }

    // MARK: Contents

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        guard let parent = item as? FileItem else {
            rootItems = pane.items
            displayedCounts[pane.folder] = rootItems.count
            return rootItems.count
        }
        let count = pane.store.items(in: parent.path)?.count ?? 0
        displayedCounts[parent.path] = count
        return count
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        guard let parent = item as? FileItem else { return rootItems[index] }
        return (pane.store.items(in: parent.path) ?? [])[index]
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool {
        !pane.isSearching && (item as! FileItem).isFolder
    }

    func outlineViewItemDidExpand(_ notification: Notification) {
        guard let item = notification.userInfo?["NSObject"] as? FileItem else { return }
        pane.load(item.path)
    }

    func outlineViewItemDidCollapse(_ notification: Notification) {
        guard let item = notification.userInfo?["NSObject"] as? FileItem else { return }
        displayedCounts.removeValue(forKey: item.path)
    }

    func outlineView(_ outlineView: NSOutlineView, rowViewForItem item: Any) -> NSTableRowView? {
        let rowView = ListRowView.makeListRow(in: outlineView)
        if let file = item as? FileItem {
            rowView.showDetails(for: file, owner: self)
        }
        return rowView
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor column: NSTableColumn?, item: Any) -> NSView? {
        guard let column, Column(rawValue: column.identifier.rawValue) == .name else { return nil }
        let item = item as! FileItem
        let cell = outlineView.makeView(withIdentifier: FileCell.identifier, owner: nil) as? FileCell
            ?? FileCell(showsChevron: false)
        cell.show(item)
        return cell
    }

    func outlineViewColumnDidResize(_ notification: Notification) {
        markVisibleDetailsNeedDisplay()
    }

    func outlineViewColumnDidMove(_ notification: Notification) {
        markVisibleDetailsNeedDisplay()
    }

    func outlineView(_ outlineView: NSOutlineView, typeSelectStringFor column: NSTableColumn?, item: Any) -> String? {
        column?.identifier.rawValue == Column.name.rawValue ? (item as? FileItem)?.displayName : nil
    }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        if !isRestoring { pane.selectionChanged() }
    }

    func outlineView(_ outlineView: NSOutlineView, sortDescriptorsDidChange old: [NSSortDescriptor]) {
        guard !isRestoring, let descriptor = outlineView.sortDescriptors.first,
              let key = descriptor.key.flatMap(UInt32.init).flatMap(Core.Order.Key.init) else { return }
        pane.setOrder(.init(key: key, ascending: descriptor.ascending))
    }

    // MARK: Dragging

    func outlineView(_ outlineView: NSOutlineView, pasteboardWriterForItem item: Any) -> NSPasteboardWriting? {
        (item as! FileItem).url as NSURL
    }

    func outlineView(
        _ outlineView: NSOutlineView, validateDrop info: NSDraggingInfo,
        proposedItem item: Any?, proposedChildIndex index: Int
    ) -> NSDragOperation {
        guard !pane.isSearching || item != nil else { return [] }
        // Only whole folders light up; anything else means the folder on show.
        var target = item as? FileItem
        while let item = target, !item.isFolder { target = outlineView.parent(forItem: item) as? FileItem }
        outlineView.setDropItem(target, dropChildIndex: NSOutlineViewDropOnItemIndex)
        return dropOperation(info, onto: target?.path ?? pane.folder)
    }

    func outlineView(
        _ outlineView: NSOutlineView, acceptDrop info: NSDraggingInfo, item: Any?, childIndex index: Int
    ) -> Bool {
        acceptDrop(info, onto: (item as? FileItem)?.path ?? pane.folder)
    }
}

/// Row view for ListViewController that draws all non-editable detail columns
/// (Date Modified, Size, Kind, Location) in one lightweight overlay subview,
/// cutting per-row cell views and backing layers from 4 down to 1.
private final class ListRowView: FileRowView {
    private static let listRowIdentifier = NSUserInterfaceItemIdentifier("FoundListRow")
    private let detailOverlay = DetailOverlayView()
    private weak var outline: NSOutlineView?

    static func makeListRow(in outline: NSOutlineView) -> ListRowView {
        if let row = outline.makeView(withIdentifier: listRowIdentifier, owner: nil) as? ListRowView {
            row.outline = outline
            return row
        }
        let row = ListRowView()
        row.identifier = listRowIdentifier
        row.outline = outline
        return row
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        addSubview(detailOverlay)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isSelected: Bool {
        didSet { if isSelected != oldValue { detailOverlay.needsDisplay = true } }
    }

    override var isEmphasized: Bool {
        didSet { if isEmphasized != oldValue { detailOverlay.needsDisplay = true } }
    }

    override func layout() {
        super.layout()
        if detailOverlay.frame != bounds { detailOverlay.frame = bounds }
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        detailOverlay.clear()
    }

    func showDetails(for item: FileItem, owner: ListViewController) {
        detailOverlay.outline = outline
        detailOverlay.rowView = self
        detailOverlay.set(
            modified: owner.detailText(for: .modified, item: item),
            size: owner.detailText(for: .size, item: item),
            kind: owner.detailText(for: .kind, item: item),
            location: owner.pane.isSearching ? owner.detailText(for: .location, item: item) : "")
    }

    func invalidateDetails() {
        detailOverlay.needsDisplay = true
    }
}

private final class DetailOverlayView: NSView {
    private static let font = NSFont.monospacedDigitSystemFont(ofSize: NSFont.smallSystemFontSize + 1, weight: .regular)
    private static let textHeight = ceil(font.ascender - font.descender + font.leading)
    private static let attributesNormal: [NSTextAlignment: [NSAttributedString.Key: Any]] = {
        var map: [NSTextAlignment: [NSAttributedString.Key: Any]] = [:]
        for alignment in [NSTextAlignment.left, .right] {
            let p = NSMutableParagraphStyle()
            p.alignment = alignment
            p.lineBreakMode = .byTruncatingTail
            map[alignment] = [.font: font, .foregroundColor: NSColor.secondaryLabelColor, .paragraphStyle: p]
        }
        return map
    }()
    private static let attributesEmphasized: [NSTextAlignment: [NSAttributedString.Key: Any]] = {
        var map: [NSTextAlignment: [NSAttributedString.Key: Any]] = [:]
        for alignment in [NSTextAlignment.left, .right] {
            let p = NSMutableParagraphStyle()
            p.alignment = alignment
            p.lineBreakMode = .byTruncatingTail
            map[alignment] = [.font: font, .foregroundColor: NSColor.alternateSelectedControlTextColor, .paragraphStyle: p]
        }
        return map
    }()

    weak var outline: NSOutlineView?
    weak var rowView: ListRowView?
    private var modified = ""
    private var size = ""
    private var kind = ""
    private var location = ""

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    func clear() {
        modified = ""
        size = ""
        kind = ""
        location = ""
    }

    func set(modified: String, size: String, kind: String, location: String) {
        if self.modified == modified && self.size == size && self.kind == kind && self.location == location {
            return
        }
        self.modified = modified
        self.size = size
        self.kind = kind
        self.location = location
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let outline, let rowView, outline.numberOfRows > 0 else { return }
        let emphasized = rowView.isSelected && rowView.isEmphasized
        let attrsByAlign = emphasized ? DetailOverlayView.attributesEmphasized : DetailOverlayView.attributesNormal
        let y = ((bounds.height - DetailOverlayView.textHeight) / 2).rounded()
        let h = DetailOverlayView.textHeight
        let rowOriginX = rowView.frame.origin.x

        for (colIdx, col) in outline.tableColumns.enumerated() where !col.isHidden {
            guard let kindCol = ListViewController.Column(rawValue: col.identifier.rawValue),
                  kindCol != .name else { continue }
            let text: String = switch kindCol {
            case .modified: modified
            case .size: size
            case .kind: kind
            case .location: location
            case .name: ""
            }
            guard !text.isEmpty else { continue }
            let cellRect = outline.frameOfCell(atColumn: colIdx, row: 0)
            let width = max(0, cellRect.width - 8)
            guard width > 0 else { continue }
            let drawRect = NSRect(x: cellRect.minX - rowOriginX + 4, y: y, width: width, height: h)
            guard drawRect.intersects(dirtyRect) else { continue }
            let alignment: NSTextAlignment = kindCol == .size ? .right : .left
            (text as NSString).draw(
                with: drawRect,
                options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
                attributes: attrsByAlign[alignment]!)
        }
    }
}
