import AppKit

/// One column per level, with the path you have followed from left to right.
final class ColumnsViewController: FileViewController, NSTableViewDataSource, NSTableViewDelegate {
    private final class Column {
        var folder: String
        let table = FileTableView()
        let scroll = NSScrollView()
        let divider = NSBox()
        var items: [FileItem] = []
        var displayedCount = 0
        init(folder: String) { self.folder = folder }
    }

    private static let width: CGFloat = 230
    private var columns: [Column] = []
    /// One recycled column kept hidden in `strip` so forward/back navigation never
    /// tears down and recreates an NSScrollView + NSTableView + 25 rows on every step.
    private var spareColumn: Column?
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
        // The spare one is not worth a repaint: the next is made in this look.
        spareColumn?.scroll.removeFromSuperview()
        spareColumn?.divider.removeFromSuperview()
        spareColumn = nil
        for column in columns {
            column.table.dress()
            column.divider.dress()
            // Rows just out of sight are kept ready too, so show all of them again.
            let selected = column.table.selectedRowIndexes
            isRestoring = true
            column.table.reloadData()
            column.table.selectRowIndexes(selected, byExtendingSelection: false)
            isRestoring = false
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
        let topInset = scroller.contentInsets.top
        let width = ColumnsViewController.width
        for (index, column) in columns.enumerated() {
            let x = CGFloat(index) * width
            let scrollFrame = NSRect(x: x, y: 0, width: width - 1, height: height)
            if column.scroll.frame != scrollFrame { column.scroll.frame = scrollFrame }
            if column.scroll.contentInsets.top != topInset {
                let atTop = column.scroll.contentView.bounds.origin.y <= -column.scroll.contentInsets.top + 0.5
                column.scroll.contentInsets = NSEdgeInsets(top: topInset, left: 0, bottom: 0, right: 0)
                if atTop { column.scroll.scrollToTop(0) }
            }
            let divFrame = NSRect(x: x + width - 1, y: 0, width: 1, height: height)
            if column.divider.frame != divFrame { column.divider.frame = divFrame }
        }
        let stripFrame = NSRect(x: 0, y: 0, width: CGFloat(columns.count) * width, height: height)
        if strip.frame != stripFrame { strip.frame = stripFrame }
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

    private func items(in column: Column) -> [FileItem] { column.items }

    override func forEachVisible(_ body: (FileItem, NSView & FileFace) -> Void) {
        for column in columns {
            let items = column.items
            let visible = column.table.rows(in: column.table.visibleRect)
            for row in visible.location..<(visible.location + visible.length) where items.indices.contains(row) {
                guard let cell = column.table.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileCell
                else { continue }
                body(items[row], cell)
            }
        }
    }

    override func reload(_ folder: String) {
        reloadInternal(folder, arrivalSelection: nil)
    }

    override func reload(_ folder: String, selecting: Set<String>) {
        reloadInternal(folder, arrivalSelection: selecting)
    }

    private func reloadInternal(_ folder: String, arrivalSelection: Set<String>?) {
        var switchedRoot = false
        var preservedChildColumn = false
        if columns.first?.folder != pane.folder {
            switchedRoot = true
            if let existingIdx = columns.firstIndex(where: { $0.folder == pane.folder }) {
                // Promote an already-open column (e.g. opening the selected subfolder) without rebuilding its views.
                let kept = columns[existingIdx]
                let wasFocused = columns.contains { view.window?.firstResponder === $0.table }
                let dropped = columns.enumerated().filter { $0.offset != existingIdx }.map(\.element)
                columns = [kept]
                active = 0
                arrange()
                if kept.scroll.contentView.bounds.origin.y > -kept.scroll.contentInsets.top + 0.5 {
                    kept.scroll.scrollToTop(0)
                }
                strip.scrollToVisible(NSRect(x: 0, y: 0, width: 1, height: 1))
                if wasFocused { view.window?.makeFirstResponder(kept.table) }
                for col in dropped { parkOrDiscard(col) }
            } else if let sel = arrivalSelection, sel.count == 1, let childPath = sel.first,
                      let first = columns.first, first.folder == childPath {
                // Going back/up from a subfolder to its parent: shift the already-rendered child
                // column to slot 1 so its scroll view, table and cells survive untouched.
                let wasFocused = columns.contains { view.window?.firstResponder === $0.table }
                removeColumns(from: 1)
                isRestoring = true
                if !first.table.selectedRowIndexes.isEmpty { first.table.deselectAll(nil) }
                isRestoring = false
                let parentCol = obtainColumn(pane.folder)
                columns.insert(parentCol, at: 0)
                active = 0
                arrange()
                if scroller.contentInsets.top > 0 { parentCol.scroll.scrollToTop(0) }
                strip.scrollToVisible(NSRect(x: 0, y: 0, width: 1, height: 1))
                if wasFocused { view.window?.makeFirstResponder(parentCol.table) }
                preservedChildColumn = true
            } else if let first = columns.first {
                // Reuse column 0 in place so its scroll view, table and visible rows survive navigation.
                removeColumns(from: 1)
                first.folder = pane.folder
                isRestoring = true
                if !first.table.selectedRowIndexes.isEmpty { first.table.deselectAll(nil) }
                isRestoring = false
                active = 0
            } else {
                addColumn(pane.folder)
                active = 0
            }
        }
        guard let index = columns.firstIndex(where: { $0.folder == folder }) else { return }
        let column = columns[index]
        let prevItems = column.items
        let selected: Set<String>
        if let arrivalSelection {
            selected = arrivalSelection
        } else if !switchedRoot, !column.table.selectedRowIndexes.isEmpty {
            selected = Set(column.table.selectedRowIndexes.compactMap {
                prevItems.indices.contains($0) ? prevItems[$0].path : nil
            })
        } else {
            selected = []
        }
        let currentItems = pane.store.items(in: column.folder) ?? []
        isRestoring = true
        column.items = currentItems
        column.displayedCount = currentItems.count
        // Update row count and refresh mounted cells in place so NSTableView never tears down visible rows.
        column.table.noteNumberOfRowsChanged()
        if switchedRoot && !preservedChildColumn { column.scroll.scrollToTop(0) }
        let visible = column.table.rows(in: column.table.visibleRect)
        if visible.length > 0 {
            for row in visible.location..<(visible.location + visible.length) where currentItems.indices.contains(row) {
                if let cell = column.table.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileCell {
                    cell.show(currentItems[row])
                }
            }
        }
        select(selected, in: column)
        isRestoring = false
        if arrivalSelection != nil, let row = column.table.selectedRowIndexes.first {
            column.table.scrollRowToVisible(row)
        }
        if arrivalSelection != nil {
            if preservedChildColumn {
                Motion.arrive(columns[1].scroll, from: CGVector(dx: -28, dy: 0))
                pane.selectionChanged()
            } else {
                followSelection()
            }
        } else {
            trimClosedColumns(after: index)
            pane.selectionChanged()
        }
    }

    override func showLook() {
        for column in columns + [spareColumn].compactMap({ $0 }) {
            if column.table.rowHeight != Preferences.rowHeight { column.table.rowHeight = Preferences.rowHeight }
            column.table.enumerateAvailableRowViews { _, row in
                guard column.items.indices.contains(row) else { return }
                (column.table.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileCell)?.show(column.items[row])
            }
        }
    }

    override func apply(diff: ListDiff, in folder: String, oldCount: Int) {
        if columns.first?.folder != pane.folder {
            reload(folder)
            return
        }
        guard let index = columns.firstIndex(where: { $0.folder == folder }) else { return }
        let column = columns[index]
        if diff.isEmpty && column.displayedCount == oldCount { return }
        if diff.shouldReloadAll || column.displayedCount != oldCount
            || column.table.numberOfRows != oldCount {
            reload(folder)
            return
        }

        let currentItems = pane.store.items(in: column.folder) ?? []
        column.items = currentItems
        column.displayedCount = currentItems.count

        if !diff.removals.isEmpty || !diff.tableMoves.isEmpty || !diff.insertions.isEmpty {
            isRestoring = true
            let animated = diff.isSmall && pane.movesRows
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

    override func select(_ paths: Set<String>, reveal: Bool) {
        if paths.isEmpty {
            let hadSelection = columns.contains { !$0.table.selectedRowIndexes.isEmpty }
            if hadSelection || columns.count > 1 {
                isRestoring = true
                if let first = columns.first, !first.table.selectedRowIndexes.isEmpty {
                    first.table.deselectAll(nil)
                }
                removeColumns(from: 1)
                active = 0
                isRestoring = false
                pane.selectionChanged()
            }
            return
        }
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

    private func makeColumn(_ folder: String) -> Column {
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
        table.onMiddleClick = { [weak self, unowned table] row in self?.pane.openTab(for: self?.item(in: table, at: row)) }

        column.items = pane.store.items(in: folder) ?? []
        column.displayedCount = column.items.count
        column.scroll.documentView = table
        column.scroll.hasVerticalScroller = true
        column.scroll.autohidesScrollers = true
        column.scroll.automaticallyAdjustsContentInsets = false
        let topInset = scroller.contentInsets.top
        column.scroll.contentInsets = NSEdgeInsets(top: topInset, left: 0, bottom: 0, right: 0)
        table.dress()
        column.divider.dress()
        return column
    }

    private func obtainColumn(_ folder: String) -> Column {
        if let reused = spareColumn {
            spareColumn = nil
            reused.folder = folder
            reused.items = pane.store.items(in: folder) ?? []
            reused.displayedCount = reused.items.count
            reused.scroll.isHidden = false
            reused.divider.isHidden = false
            return reused
        }
        let column = makeColumn(folder)
        strip.addSubview(column.scroll)
        strip.addSubview(column.divider)
        return column
    }

    private func parkOrDiscard(_ column: Column) {
        isRestoring = true
        if !column.table.selectedRowIndexes.isEmpty { column.table.deselectAll(nil) }
        isRestoring = false
        column.items = []
        column.displayedCount = 0
        column.folder = ""
        if spareColumn == nil {
            column.scroll.isHidden = true
            column.divider.isHidden = true
            spareColumn = column
        } else {
            column.scroll.removeFromSuperview()
            column.divider.removeFromSuperview()
        }
    }

    private func addColumn(_ folder: String) {
        let column = obtainColumn(folder)
        let topInset = scroller.contentInsets.top
        columns.append(column)
        arrange()
        column.table.noteNumberOfRowsChanged()
        if topInset > 0 { column.scroll.scrollToTop(0) }
        let visible = column.table.rows(in: column.table.visibleRect)
        if visible.length > 0 {
            for row in visible.location..<(visible.location + visible.length) where column.items.indices.contains(row) {
                if let cell = column.table.view(atColumn: 0, row: row, makeIfNecessary: false) as? FileCell {
                    cell.show(column.items[row])
                }
            }
        }
    }

    private func removeColumns(from index: Int) {
        guard columns.count > index else { return }
        while columns.count > index {
            let column = columns.removeLast()
            parkOrDiscard(column)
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
        if table.clickedRow >= 0 { pane.open(item(in: table, at: table.clickedRow)) }
    }

    private func item(in table: NSTableView, at row: Int) -> FileItem? {
        guard let items = column(table)?.items, items.indices.contains(row) else { return nil }
        return items[row]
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
        guard let column = column(tableView), column.items.indices.contains(row) else { return nil }
        let cell = tableView.makeView(withIdentifier: FileCell.identifier, owner: nil) as? FileCell
            ?? FileCell(showsChevron: true)
        cell.show(column.items[row])
        return cell
    }

    func tableView(_ tableView: NSTableView, typeSelectStringFor tableColumn: NSTableColumn?, row: Int) -> String? {
        guard let column = column(tableView), column.items.indices.contains(row) else { return nil }
        return column.items[row].displayName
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
