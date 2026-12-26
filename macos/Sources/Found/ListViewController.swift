import AppKit

/// Rows with details. Folders open in place with their triangle.
final class ListViewController: FileViewController, NSOutlineViewDataSource, NSOutlineViewDelegate {
    private enum Column: String, CaseIterable {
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
        isRestoring = true
        defer { isRestoring = false }
        showOrder()

        let selected = selectionCount > 0 ? Set(selection.map(\.path)) : Set<String>()
        if folder == pane.folder || pane.isSearching {
            displayedCounts = [pane.folder: pane.items.count]
            outline.reloadData()
        } else if let parent = pane.store.item(atPath: folder), outline.row(forItem: parent) >= 0 {
            displayedCounts[folder] = pane.store.items(in: folder)?.count ?? 0
            outline.reloadItem(parent, reloadChildren: true)
        }
        select(selected, reveal: false)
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
        for (colIdx, col) in outline.tableColumns.enumerated() where !col.isHidden {
            guard let kind = Column(rawValue: col.identifier.rawValue),
                  let view = outline.view(atColumn: colIdx, row: row, makeIfNecessary: false) else { continue }
            if kind == .name, let cell = view as? FileCell {
                cell.show(item)
            } else if let cell = view as? NSTableCellView {
                cell.textField?.stringValue = detailText(for: kind, item: item)
            }
        }
    }

    private func detailText(for kind: Column, item: FileItem) -> String {
        switch kind {
        case .modified: isCompact ? Format.shortDate(item.entry.modified) : Format.date(item.entry.modified)
        case .size: Format.size(item.entry.size)
        case .kind: item.kind
        default: location(of: item.path.parentFolder)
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
    private func fitColumns() {
        let width = view.bounds.width
        guard width > 0 else { return }
        setCompact(width < 600)
        for column in outline.tableColumns {
            let isHidden = switch Column(rawValue: column.identifier.rawValue) {
            case .location: !pane.isSearching
            case .kind: width < 600
            case .modified: width < 340
            case .size: width < 300
            default: false
            }
            if column.isHidden != isHidden { column.isHidden = isHidden }
        }
        let others = outline.tableColumns.dropFirst().filter { !$0.isHidden }
            .map { $0.width + outline.intercellSpacing.width }.reduce(0, +)
        // The inset style keeps a margin on both sides.
        outline.tableColumns[0].width = max(140, width - others - 60)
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
        outline.reloadData(forRowIndexes: IndexSet(integersIn: 0..<outline.numberOfRows), columnIndexes: [index])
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

        // O(k) lookup via store/item identity instead of scanning all 10k rows.
        var rows = IndexSet()
        if pane.isSearching {
            for path in paths {
                if let item = pane.searchItem(atPath: path) {
                    let row = outline.row(forItem: item)
                    if row >= 0 { rows.insert(row) }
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
        guard let item = pane.store.item(atPath: path) else { return }
        let row = outline.row(forItem: item)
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

    private func children(of item: Any?) -> [FileItem] {
        guard let item = item as? FileItem else { return pane.items }
        return pane.store.items(in: item.path) ?? []
    }

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        let list = children(of: item)
        let key = (item as? FileItem)?.path ?? pane.folder
        displayedCounts[key] = list.count
        return list.count
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        children(of: item)[index]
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
        FileRowView.make(in: outlineView)
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor column: NSTableColumn?, item: Any) -> NSView? {
        guard let column, let kind = Column(rawValue: column.identifier.rawValue) else { return nil }
        let item = item as! FileItem
        if kind == .name {
            let cell = outlineView.makeView(withIdentifier: FileCell.identifier, owner: nil) as? FileCell
                ?? FileCell(showsChevron: false)
            cell.show(item)
            return cell
        }
        let cell = outlineView.makeView(withIdentifier: column.identifier, owner: nil) as? NSTableCellView
            ?? detailCell(column.identifier, alignment: kind == .size ? .right : .left)
        cell.textField?.stringValue = detailText(for: kind, item: item)
        return cell
    }

    private func detailCell(_ identifier: NSUserInterfaceItemIdentifier, alignment: NSTextAlignment) -> NSTableCellView {
        let cell = NSTableCellView()
        cell.identifier = identifier
        let label = NSTextField(labelWithString: "")
        label.alignment = alignment
        label.textColor = .secondaryLabelColor
        label.lineBreakMode = .byTruncatingTail
        label.allowsExpansionToolTips = true
        label.font = .monospacedDigitSystemFont(ofSize: NSFont.smallSystemFontSize + 1, weight: .regular)
        label.translatesAutoresizingMaskIntoConstraints = false
        cell.addSubview(label)
        cell.textField = label
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 2),
            label.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -2),
            label.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
        ])
        return cell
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
