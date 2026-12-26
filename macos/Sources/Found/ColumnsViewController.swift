import AppKit

/// One column per level, with the path you have followed from left to right.
final class ColumnsViewController: FileViewController, NSTableViewDataSource, NSTableViewDelegate {
    private final class Column {
        let folder: String
        let table = FileTableView()
        let scroll = NSScrollView()
        let divider = NSBox()
        var displayedCount = 0
        init(folder: String) { self.folder = folder }
    }

    private static let width: CGFloat = 230
    private var columns: [Column] = []
    private let strip = NSView()
    private let scroller = NSScrollView()
    /// The column whose selection counts.
    private var active = 0

    override func loadView() {
        scroller.documentView = strip
        scroller.hasHorizontalScroller = true
        scroller.autohidesScrollers = true
        scroller.backgroundColor = .controlBackgroundColor
        view = scroller
        restyle()
    }

    override func restyle() {
        scroller.drawsBackground = Style.look.isSystem
        for column in columns {
            column.table.dress()
            column.divider.dress()
            reload(column.folder)
        }
    }

    override func viewDidLayout() {
        super.viewDidLayout()
        arrange()
    }

    /// Positions are set directly: constraints from in here would reach the
    /// window and resize it.
    private func arrange() {
        let height = scroller.contentView.bounds.height
        let width = ColumnsViewController.width
        for (index, column) in columns.enumerated() {
            let x = CGFloat(index) * width
            column.scroll.frame = NSRect(x: x, y: 0, width: width - 1, height: height)
            column.divider.frame = NSRect(x: x + width - 1, y: 0, width: 1, height: height)
        }
        strip.frame = NSRect(x: 0, y: 0, width: CGFloat(columns.count) * width, height: height)
    }

    override var focusTarget: NSView { columns.indices.contains(active) ? columns[active].table : view }

    override var selection: [FileItem] {
        guard columns.indices.contains(active) else { return [] }
        let indexes = columns[active].table.selectedRowIndexes
        guard !indexes.isEmpty else { return [] }
        let items = self.items(in: columns[active])
        return indexes.compactMap { items.indices.contains($0) ? items[$0] : nil }
    }

    override var selectionCount: Int {
        columns.indices.contains(active) ? columns[active].table.selectedRowIndexes.count : 0
    }

    override var count: Int { columns.indices.contains(active) ? items(in: columns[active]).count : 0 }

    override var targetFolder: String {
        if selectionCount == 1, let first = selection.first, first.isFolder { return first.path }
        return columns.indices.contains(active) ? columns[active].folder : pane.folder
    }

    private func items(in column: Column) -> [FileItem] { pane.store.items(in: column.folder) ?? [] }

    override func forEachVisible(_ body: (FileItem, NSView & FileFace) -> Void) {
        for column in columns {
            let items = self.items(in: column)
            let visible = column.table.rows(in: column.table.visibleRect)
            for row in visible.location..<(visible.location + visible.length) where items.indices.contains(row) {
                guard let cell = column.table.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileCell
                else { continue }
                body(items[row], cell)
            }
        }
    }

    override func reload(_ folder: String) {
        if columns.first?.folder != pane.folder {
            removeColumns(from: 0)
            addColumn(pane.folder)
            active = 0
        }
        guard let index = columns.firstIndex(where: { $0.folder == folder }) else { return }
        let column = columns[index]
        let selected: Set<String>
        if let prev = shown[folder], !column.table.selectedRowIndexes.isEmpty {
            selected = Set(column.table.selectedRowIndexes.compactMap {
                prev.indices.contains($0) ? prev[$0] : nil
            })
        } else {
            selected = []
        }
        let currentItems = items(in: column)
        isRestoring = true
        column.displayedCount = currentItems.count
        column.table.reloadData()
        shown[folder] = currentItems.map(\.path)
        select(selected, in: column)
        isRestoring = false
        trimClosedColumns(after: index)
        pane.selectionChanged()
    }

    override func apply(diff: ListDiff, in folder: String, oldCount: Int) {
        if columns.first?.folder != pane.folder {
            reload(folder)
            return
        }
        guard let index = columns.firstIndex(where: { $0.folder == folder }) else { return }
        let column = columns[index]
        if diff.shouldReloadAll || column.displayedCount != oldCount
            || column.table.numberOfRows != oldCount {
            reload(folder)
            return
        }
        if diff.isEmpty { return }

        let currentItems = items(in: column)
        column.displayedCount = currentItems.count

        if !diff.removals.isEmpty || !diff.tableMoves.isEmpty || !diff.insertions.isEmpty {
            isRestoring = true
            let animated = diff.isSmall
            Motion.changeRows(animated: animated) {
                column.table.beginUpdates()
                if !diff.removals.isEmpty {
                    column.table.removeRows(at: diff.removals, withAnimation: animated ? Motion.rowsOut : [])
                }
                for move in diff.tableMoves {
                    column.table.moveRow(at: move.from, to: move.to)
                }
                if !diff.insertions.isEmpty {
                    column.table.insertRows(at: diff.insertions, withAnimation: animated ? Motion.rowsIn : [])
                }
                column.table.endUpdates()
            }
            isRestoring = false
        }

        if var paths = shown[folder], paths.count == oldCount {
            for idx in diff.removals.reversed() { paths.remove(at: idx) }
            for move in diff.tableMoves {
                let p = paths.remove(at: move.from)
                paths.insert(p, at: move.to)
            }
            for idx in diff.insertions {
                paths.insert(currentItems[idx].path, at: idx)
            }
            shown[folder] = paths
        } else {
            shown[folder] = currentItems.map(\.path)
        }

        if !diff.updates.isEmpty {
            let visible = column.table.rows(in: column.table.visibleRect)
            if visible.length > 0 {
                let visibleRange = visible.location..<(visible.location + visible.length)
                for idx in diff.updates where visibleRange.contains(idx) && currentItems.indices.contains(idx) {
                    if let cell = column.table.view(atColumn: 0, row: idx, makeIfNecessary: false) as? FileCell {
                        cell.show(currentItems[idx])
                    }
                }
            }
        }

        trimClosedColumns(after: index)
        pane.selectionChanged()
    }

    private func trimClosedColumns(after index: Int) {
        // The folder that was open to the right may be gone.
        if index + 1 < columns.count,
           pane.store.index(of: columns[index + 1].folder, in: columns[index].folder) == nil {
            removeColumns(from: index + 1)
            active = min(active, index)
        }
    }

    /// The paths each table is displaying, to find the selection after a full reload.
    private var shown: [String: [String]] = [:]

    override func select(_ paths: Set<String>, reveal: Bool) {
        guard let folder = paths.first?.parentFolder,
              let index = columns.firstIndex(where: { $0.folder == folder }) else { return }
        isRestoring = true
        select(paths, in: columns[index])
        isRestoring = false
        if reveal, let row = columns[index].table.selectedRowIndexes.first {
            columns[index].table.scrollRowToVisible(row)
        }
        active = index
        followSelection()
    }

    private func select(_ paths: Set<String>, in column: Column) {
        if paths.isEmpty {
            if !column.table.selectedRowIndexes.isEmpty { column.table.deselectAll(nil) }
            return
        }
        var rows = IndexSet()
        for path in paths {
            if let idx = pane.store.index(of: path, in: column.folder) {
                rows.insert(idx)
            }
        }
        column.table.selectRowIndexes(rows, byExtendingSelection: false)
    }

    override func scrollToTop(_ path: String) {
        guard let first = columns.first, let row = pane.store.index(of: path, in: first.folder) else { return }
        first.scroll.scrollToTop(first.table.rect(ofRow: row).minY)
    }

    override func nameField(for item: FileItem) -> NameField? {
        guard columns.indices.contains(active),
              let row = pane.store.index(of: item.path, in: columns[active].folder) else { return nil }
        return (columns[active].table.view(atColumn: 0, row: row, makeIfNecessary: true) as? FileCell)?.nameField
    }

    // MARK: Columns

    private func addColumn(_ folder: String) {
        let column = Column(folder: folder)
        let table = column.table
        table.addTableColumn(NSTableColumn(identifier: .init("name")))
        table.headerView = nil
        table.style = .inset
        table.allowsMultipleSelection = true
        table.pane = pane
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.doubleAction = #selector(doubleClick)
        table.registerForDraggedTypes([.fileURL])
        table.setDraggingSourceOperationMask([.copy, .move, .link], forLocal: false)
        table.setDraggingSourceOperationMask([.copy, .move], forLocal: true)
        table.onSideways = { [weak self] right in self?.moveSideways(right: right) }

        column.scroll.documentView = table
        column.scroll.hasVerticalScroller = true
        column.scroll.autohidesScrollers = true
        table.dress()
        column.divider.dress()
        columns.append(column)
        strip.addSubview(column.scroll)
        strip.addSubview(column.divider)
        arrange()
    }

    private func removeColumns(from index: Int) {
        while columns.count > index {
            let column = columns.removeLast()
            shown[column.folder] = nil
            column.scroll.removeFromSuperview()
            column.divider.removeFromSuperview()
        }
        arrange()
    }

    /// Show the contents of the selected folder in the next column.
    private func followSelection() {
        let chosen = selection
        let next = chosen.count == 1 && chosen[0].isFolder ? chosen[0].path : nil
        if columns.count <= active + 1 || columns[active + 1].folder != next {
            removeColumns(from: active + 1)
            if let next {
                addColumn(next)
                pane.load(next)
                strip.scrollToVisible(NSRect(x: strip.frame.width - 1, y: 0, width: 1, height: 1))
                Motion.arrive(columns[active + 1].scroll, from: CGVector(dx: -28, dy: 0))
            }
        }
        pane.selectionChanged()
    }

    private func moveSideways(right: Bool) {
        let target = active + (right ? 1 : -1)
        guard columns.indices.contains(target) else { return }
        let table = columns[target].table
        active = target
        if right, table.selectedRow < 0, table.numberOfRows > 0 {
            table.selectRowIndexes([0], byExtendingSelection: false)
        }
        view.window?.makeFirstResponder(table)
        followSelection()
    }

    @objc private func doubleClick(_ table: NSTableView) {
        if table.clickedRow >= 0 { pane.openSelection(nil) }
    }

    private func column(_ table: NSTableView) -> Column? { columns.first { $0.table === table } }

    // MARK: Contents

    func numberOfRows(in tableView: NSTableView) -> Int {
        guard let column = column(tableView) else { return 0 }
        let count = items(in: column).count
        column.displayedCount = count
        return count
    }

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        FileRowView.make(in: tableView)
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard let column = column(tableView) else { return nil }
        let cell = tableView.makeView(withIdentifier: FileCell.identifier, owner: nil) as? FileCell
            ?? FileCell(showsChevron: true)
        cell.show(items(in: column)[row])
        return cell
    }

    func tableView(_ tableView: NSTableView, typeSelectStringFor tableColumn: NSTableColumn?, row: Int) -> String? {
        column(tableView).map { items(in: $0)[row].displayName }
    }

    func tableViewSelectionDidChange(_ notification: Notification) {
        guard !isRestoring, let index = columns.firstIndex(where: { $0.table === notification.object as? NSTableView })
        else { return }
        active = index
        followSelection()
    }

    // MARK: Dragging

    func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> NSPasteboardWriting? {
        column(tableView).map { items(in: $0)[row].url as NSURL }
    }

    private func dropFolder(_ tableView: NSTableView, row: Int) -> String? {
        guard let column = column(tableView) else { return nil }
        let items = self.items(in: column)
        return items.indices.contains(row) && items[row].isFolder ? items[row].path : column.folder
    }

    func tableView(
        _ tableView: NSTableView, validateDrop info: NSDraggingInfo,
        proposedRow row: Int, proposedDropOperation operation: NSTableView.DropOperation
    ) -> NSDragOperation {
        guard let folder = dropFolder(tableView, row: operation == .on ? row : -1) else { return [] }
        let onRow = operation == .on && folder != column(tableView)?.folder
        tableView.setDropRow(onRow ? row : -1, dropOperation: .on)
        return dropOperation(info, onto: folder)
    }

    func tableView(
        _ tableView: NSTableView, acceptDrop info: NSDraggingInfo,
        row: Int, dropOperation: NSTableView.DropOperation
    ) -> Bool {
        dropFolder(tableView, row: row).map { acceptDrop(info, onto: $0) } ?? false
    }
}
