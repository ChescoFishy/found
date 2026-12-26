import AppKit

/// A grid of icons, with previews of what is inside each file.
final class IconsViewController: FileViewController, NSCollectionViewDataSource, NSCollectionViewDelegate {
    private let collection = FileCollectionView()
    private let layout = IconGridLayout()
    private var displayedCount = 0
    private var shownFolder = ""
    private let glow = DropGlow()
    private var topInset: CGFloat = 0

    override func loadView() {
        layout.itemSize = IconItem.size(for: pane.options.iconSize)
        collection.collectionViewLayout = layout
        collection.isSelectable = true
        collection.allowsMultipleSelection = true
        collection.allowsEmptySelection = true
        collection.dataSource = self
        collection.delegate = self
        collection.pane = pane
        collection.register(IconItem.self, forItemWithIdentifier: IconItem.identifier)
        collection.registerForDraggedTypes([.fileURL])
        collection.setDraggingSourceOperationMask([.copy, .move, .link], forLocal: false)
        collection.setDraggingSourceOperationMask([.copy, .move], forLocal: true)
        let scroll = NSScrollView()
        scroll.documentView = collection
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.addSubview(glow)
        view = scroll
        dress()
        collection.onMagnify = { [weak self] in self?.magnify($0) }
    }

    private func dress() {
        let isSystem = Style.look.isSystem
        collection.backgroundColors = [isSystem ? .controlBackgroundColor : .clear]
        (view as? NSScrollView)?.drawsBackground = isSystem
    }

    override func restyle() {
        dress()
        layout.itemSize = IconItem.size(for: pane.options.iconSize)
        reload(pane.folder)
        fitWithoutScroller()
    }

    /// A scroll bar takes width, which can be just what makes it necessary:
    /// try without the one the last theme needed.
    private func fitWithoutScroller() {
        let scroll = view as? NSScrollView
        scroll?.hasVerticalScroller = false
        layout.invalidateLayout()
        view.layoutSubtreeIfNeeded()
        scroll?.hasVerticalScroller = true
    }

    // MARK: Icon size

    /// The exact size while a pinch lasts; what is saved is rounded.
    private var pinchedSize: CGFloat = 0
    /// Where the fingers are, in the collection. That spot stays put.
    private var pinchPoint: NSPoint?

    private func magnify(_ event: NSEvent) {
        if event.phase == .began { pinchedSize = pane.options.iconSize }
        let limits = ViewOptions.iconSizes
        let size = min(max(pinchedSize * (1 + event.magnification), limits.lowerBound), limits.upperBound)
        // One tap in the trackpad on reaching either end, not one per event.
        if size != pinchedSize, size == limits.lowerBound || size == limits.upperBound { Motion.tap(.levelChange) }
        pinchedSize = size
        pinchPoint = collection.convert(event.locationInWindow, from: nil)
        pane.changeOptions { $0.iconSize = size.rounded() }
        pinchPoint = nil
    }

    /// Follow the icon size, keeping what you are looking at in place. While a
    /// slider or a pinch moves this runs for every step, so it lays out only
    /// the icons on screen; when they change rows, they glide to the new one.
    override func showOptions() {
        let size = IconItem.size(for: pane.options.iconSize)
        guard size != layout.itemSize else { return }
        let isBigStep = abs(size.width - layout.itemSize.width) > 12
        rearrange(glides: isBigStep) { layout.itemSize = size }
    }

    override func showLook() { reload(pane.folder) }

    /// Change the grid without losing the place: what you are looking at stays
    /// where it is, and icons that change rows glide to the new one.
    private func rearrange(glides: Bool, _ change: () -> Void) {
        guard let clip = (view as? NSScrollView)?.contentView else { return }
        let columns = layout.columns
        let oldItemHeight = layout.itemSize.height
        let visible = collection.visibleItems().compactMap { item in
            collection.indexPath(for: item).map { (item.view, $0.item, layout.frame(at: $0.item)) }
        }
        let top = clip.bounds.minY
        let minTop = -clip.contentInsets.top
        // At the top (nothing above row 0 scrolled off) there is nothing to lose: stay there.
        let isAtTop = pinchPoint == nil && top <= minTop + layout.inset
        let wasNearTop = top - minTop < layout.inset + oldItemHeight
        let anchor = isAtTop ? nil : anchorIndex(in: clip.documentVisibleRect)
        let height = anchor.map { layout.frame(at: $0).midY - top }

        change()
        collection.layoutSubtreeIfNeeded()
        if isAtTop {
            // Snap cleanly to the top margin so row 0 is never left partly hidden.
            let topOrigin = NSPoint(x: clip.bounds.origin.x, y: minTop)
            if topOrigin != clip.bounds.origin {
                clip.scroll(to: topOrigin)
                (view as? NSScrollView)?.reflectScrolledClipView(clip)
            }
        } else if let anchor, let height {
            var bounds = clip.bounds
            let target = layout.frame(at: anchor)
            bounds.origin.y = target.midY - height
            var origin = clip.constrainBoundsRect(bounds).origin
            let visibleHeight = clip.bounds.height - clip.contentInsets.top - clip.contentInsets.bottom
            // Don't leave the top row partly hidden when starting near the top
            // if scrolling cleanly to the top still keeps the anchor in view.
            if origin.y > minTop,
               target.maxY <= visibleHeight,
               wasNearTop || origin.y - minTop < layout.inset + layout.itemSize.height {
                origin.y = minTop
            }
            if origin != clip.bounds.origin {
                clip.scroll(to: origin)
                (view as? NSScrollView)?.reflectScrolledClipView(clip)
            }
        }

        guard layout.columns != columns || glides else { return }
        let scrolled = clip.bounds.minY - top
        for (view, index, before) in visible {
            let now = layout.frame(at: index)
            Motion.glide(view, by: CGVector(dx: before.midX - now.midX, dy: before.midY - now.midY + scrolled))
        }
    }

    private func anchorIndex(in visible: NSRect) -> Int? {
        let point = pinchPoint ?? NSPoint(x: visible.midX, y: visible.midY)
        if pinchPoint == nil, let chosen = collection.selectionIndexPaths.map(\.item).min(),
           layout.frame(at: chosen).intersects(visible) { return chosen }
        return collection.visibleItems().compactMap { collection.indexPath(for: $0)?.item }.min {
            layout.frame(at: $0).distance(to: point) < layout.frame(at: $1).distance(to: point)
        }
    }

    override var glidesToNewWidth: Bool { true }

    override func forEachVisible(_ body: (FileItem, NSView & FileFace) -> Void) {
        let items = pane.items
        for path in collection.indexPathsForVisibleItems().sorted() where items.indices.contains(path.item) {
            if let item = collection.item(at: path) as? IconItem { body(items[path.item], item.face) }
        }
    }

    /// Tied to the scroll view by autoresizing, it would hold the window to its width.
    override func viewDidLayout() {
        super.viewDidLayout()
        glow.frame = view.bounds
        if !layout.fitsWidth { rearrange(glides: false) { layout.followWidth() } }
        // While the toolbar and the tabs change height, a scroll bar can come
        // up that is not needed in the end.
        guard let scroll = view as? NSScrollView, scroll.contentInsets.top != topInset else { return }
        topInset = scroll.contentInsets.top
        guard scroll.verticalScroller?.isHidden == false else { return }
        DispatchQueue.main.async { [weak self] in self?.fitWithoutScroller() }
    }

    /// Tables outline themselves when they are the target; a collection does not.
    override func dropTargetChanged() { glow.isShown = dropTarget == pane.folder }

    override var focusTarget: NSView { collection }

    override var selection: [FileItem] {
        let items = pane.items
        guard !collection.selectionIndexPaths.isEmpty else { return [] }
        return collection.selectionIndexPaths.map(\.item).sorted().compactMap {
            items.indices.contains($0) ? items[$0] : nil
        }
    }

    override var selectionCount: Int { collection.selectionIndexPaths.count }

    override func reload(_ folder: String) {
        guard folder == pane.folder else { return }
        let switchingFolder = !shownFolder.isEmpty && shownFolder != folder
        let selected: Set<String>
        if shownFolder == folder, !collection.selectionIndexPaths.isEmpty {
            let items = pane.items
            selected = Set(collection.selectionIndexPaths.compactMap {
                items.indices.contains($0.item) ? items[$0.item].path : nil
            })
        } else {
            selected = []
        }
        shownFolder = folder
        displayedCount = pane.items.count
        collection.reloadData()
        if switchingFolder {
            // `PaneController.arrive` immediately calls `select(_:reveal:)` next;
            // skip the redundant empty `selectionChanged()` / `PathTrail.rebuild()`.
            if !collection.selectionIndexPaths.isEmpty {
                collection.selectionIndexPaths = []
            }
        } else {
            select(selected, reveal: false)
        }
    }

    override func apply(diff: ListDiff, in folder: String, oldCount: Int) {
        guard folder == pane.folder else { return }
        if diff.shouldReloadAll || shownFolder != folder || displayedCount != oldCount
            || collection.numberOfItems(inSection: 0) != oldCount {
            reload(folder)
            return
        }
        if diff.isEmpty { return }

        // Capture current scroll origin so batch updates preserve scroll position.
        let clipView = (view as? NSScrollView)?.contentView
        let savedOrigin = clipView?.bounds.origin

        let deletedPaths = Set(diff.removals.map { IndexPath(item: $0, section: 0) })
        let insertedPaths = Set(diff.insertions.map { IndexPath(item: $0, section: 0) })
        let moves = diff.collectionMoves.map {
            (IndexPath(item: $0.from, section: 0), IndexPath(item: $0.to, section: 0))
        }
        displayedCount = pane.items.count

        if !deletedPaths.isEmpty || !insertedPaths.isEmpty || !moves.isEmpty {
            let applyChanges = {
                if !deletedPaths.isEmpty { self.collection.deleteItems(at: deletedPaths) }
                for (from, to) in moves { self.collection.moveItem(at: from, to: to) }
                if !insertedPaths.isEmpty { self.collection.insertItems(at: insertedPaths) }
            }
            let animated = diff.isSmall
            Motion.changeRows(animated: animated) {
                (animated ? collection.animator() : collection)
                    .performBatchUpdates(applyChanges, completionHandler: nil)
            }
            if animated {
                insertedPaths.compactMap { collection.item(at: $0)?.view }.forEach { Motion.arrive($0, scale: 0.8) }
            }
        }

        // Update only visible cells whose metadata changed without tearing them down.
        if !diff.updates.isEmpty {
            let items = pane.items
            for idx in diff.updates where items.indices.contains(idx) {
                let ip = IndexPath(item: idx, section: 0)
                if let cell = collection.item(at: ip) as? IconItem {
                    let item = items[idx]
                    cell.show(item, side: pane.options.iconSize) { [weak pane] in pane?.open(item) }
                }
            }
        }

        if let savedOrigin, let clipView {
            clipView.scroll(to: savedOrigin)
            (view as? NSScrollView)?.reflectScrolledClipView(clipView)
        }
        pane.selectionChanged()
    }

    override func select(_ paths: Set<String>, reveal: Bool) {
        if paths.isEmpty {
            if !collection.selectionIndexPaths.isEmpty {
                collection.selectionIndexPaths = []
            }
            pane.selectionChanged()
            return
        }
        // O(k) lookup using FolderStore's path->index map.
        var indexes = Set<IndexPath>()
        indexes.reserveCapacity(paths.count)
        for path in paths {
            if let idx = pane.store.index(of: path, in: pane.folder) {
                indexes.insert(IndexPath(item: idx, section: 0))
            }
        }
        collection.selectionIndexPaths = indexes
        if reveal, let first = indexes.min() {
            let clip = (view as? NSScrollView)?.contentView
            let alreadyVisible = clip.map {
                layout.fitsWidth && $0.documentVisibleRect.contains(layout.frame(at: first.item))
            } ?? false
            if !alreadyVisible {
                collection.layoutSubtreeIfNeeded()
                collection.scrollToItems(at: [first], scrollPosition: .nearestHorizontalEdge)
            }
        }
        pane.selectionChanged()
    }

    override func scrollToTop(_ path: String) {
        guard let index = pane.store.index(of: path, in: pane.folder) else { return }
        (view as? NSScrollView)?.scrollToTop(layout.frame(at: index).minY - layout.inset)
    }

    override func nameField(for item: FileItem) -> NameField? {
        guard let index = pane.store.index(of: item.path, in: pane.folder) else { return nil }
        let path = IndexPath(item: index, section: 0)
        collection.scrollToItems(at: [path], scrollPosition: .nearestHorizontalEdge)
        collection.layoutSubtreeIfNeeded()
        return (collection.item(at: path) as? IconItem)?.nameField
    }

    func collectionView(_ collectionView: NSCollectionView, numberOfItemsInSection section: Int) -> Int {
        displayedCount = pane.items.count
        return displayedCount
    }

    func collectionView(
        _ collectionView: NSCollectionView, itemForRepresentedObjectAt indexPath: IndexPath
    ) -> NSCollectionViewItem {
        let cell = collectionView.makeItem(withIdentifier: IconItem.identifier, for: indexPath) as! IconItem
        let item = pane.items[indexPath.item]
        cell.show(item, side: pane.options.iconSize) { [weak pane] in pane?.open(item) }
        return cell
    }

    func collectionView(_ collectionView: NSCollectionView, didSelectItemsAt indexPaths: Set<IndexPath>) {
        pane.selectionChanged()
    }

    func collectionView(_ collectionView: NSCollectionView, didDeselectItemsAt indexPaths: Set<IndexPath>) {
        pane.selectionChanged()
    }

    // MARK: Dragging

    func collectionView(
        _ collectionView: NSCollectionView, pasteboardWriterForItemAt indexPath: IndexPath
    ) -> NSPasteboardWriting? {
        pane.items[indexPath.item].url as NSURL
    }

    private func dropFolder(_ indexPath: IndexPath, _ operation: NSCollectionView.DropOperation) -> String? {
        guard operation == .on, pane.items.indices.contains(indexPath.item) else { return nil }
        let item = pane.items[indexPath.item]
        return item.isFolder ? item.path : nil
    }

    func collectionView(
        _ collectionView: NSCollectionView, validateDrop info: NSDraggingInfo,
        proposedIndexPath: AutoreleasingUnsafeMutablePointer<NSIndexPath>,
        dropOperation: UnsafeMutablePointer<NSCollectionView.DropOperation>
    ) -> NSDragOperation {
        if let folder = dropFolder(proposedIndexPath.pointee as IndexPath, dropOperation.pointee) {
            return self.dropOperation(info, onto: folder)
        }
        // Between icons means the folder on show; "before the end" draws no gap.
        proposedIndexPath.pointee = NSIndexPath(forItem: pane.items.count, inSection: 0)
        dropOperation.pointee = .before
        return self.dropOperation(info, onto: pane.folder)
    }

    func collectionView(
        _ collectionView: NSCollectionView, acceptDrop info: NSDraggingInfo,
        indexPath: IndexPath, dropOperation: NSCollectionView.DropOperation
    ) -> Bool {
        acceptDrop(info, onto: dropFolder(indexPath, dropOperation) ?? pane.folder)
    }
}

final class FileCollectionView: NSCollectionView {
    weak var pane: PaneController?
    var onMagnify: ((NSEvent) -> Void)?
    private var typed = ""
    private var lastTyped = Date.distantPast
    private weak var lit: IconItem?

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    override func magnify(with event: NSEvent) { onMagnify?(event) }

    // MARK: Pointer

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        NotificationCenter.default.removeObserver(self)
        guard let window else { return }
        if trackingAreas.isEmpty {
            addTrackingArea(NSTrackingArea(
                rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                owner: self))
        }
        for change in [NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification] {
            NotificationCenter.default.addObserver(
                self, selector: #selector(focusChanged), name: change, object: window)
        }
        if let clip = enclosingScrollView?.contentView {
            clip.postsBoundsChangedNotifications = true
            NotificationCenter.default.addObserver(
                self, selector: #selector(clearHover), name: NSView.boundsDidChangeNotification, object: clip)
        }
    }

    override func mouseMoved(with event: NSEvent) {
        super.mouseMoved(with: event)
        let path = indexPathForItem(at: convert(event.locationInWindow, from: nil))
        light(path.flatMap { item(at: $0) as? IconItem })
    }

    override func otherMouseUp(with event: NSEvent) {
        guard event.buttonNumber == 2 else { return super.otherMouseUp(with: event) }
        guard let pane, let index = indexPathForItem(at: convert(event.locationInWindow, from: nil))?.item,
              pane.items.indices.contains(index) else { return }
        pane.openTab(for: pane.items[index])
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        light(nil)
    }

    @objc private func clearHover() {
        if lit != nil { light(nil) }
    }

    private func light(_ item: IconItem?) {
        guard item !== lit else { return }
        lit?.face.isHovered = false
        item?.face.isHovered = true
        lit = item
        toolTip = item?.currentToolTip()
    }

    override func draggingExited(_ sender: NSDraggingInfo?) {
        super.draggingExited(sender)
        (delegate as? FileViewController)?.dragEnded()
    }

    // MARK: Focus

    /// The selection is in the accent color only where the keyboard acts.
    var hasFocus: Bool { window?.isKeyWindow == true && window?.firstResponder === self }

    override func becomeFirstResponder() -> Bool {
        defer { DispatchQueue.main.async { [weak self] in self?.focusChanged() } }
        return super.becomeFirstResponder()
    }

    override func resignFirstResponder() -> Bool {
        defer { DispatchQueue.main.async { [weak self] in self?.focusChanged() } }
        return super.resignFirstResponder()
    }

    @objc private func focusChanged() {
        visibleItems().forEach { ($0 as? IconItem)?.showSelection() }
    }

    // MARK: Keyboard

    override func keyDown(with event: NSEvent) {
        if pane?.handleKey(event) == true || selectByTyping(event) { return }
        super.keyDown(with: event)
    }

    // Collections only find their way with arrow keys in Apple's own layouts.
    override func moveLeft(_ sender: Any?) { step(-1) }
    override func moveRight(_ sender: Any?) { step(1) }
    override func moveUp(_ sender: Any?) { step(-columns) }
    override func moveDown(_ sender: Any?) { step(columns) }
    override func moveLeftAndModifySelection(_ sender: Any?) { step(-1, extending: true) }
    override func moveRightAndModifySelection(_ sender: Any?) { step(1, extending: true) }
    override func moveUpAndModifySelection(_ sender: Any?) { step(-columns, extending: true) }
    override func moveDownAndModifySelection(_ sender: Any?) { step(columns, extending: true) }

    private var columns: Int { (collectionViewLayout as? IconGridLayout)?.columns ?? 1 }
    /// The two ends of a selection made with the keyboard: where it started
    /// and where it got to.
    private var anchor = 0
    private var cursor = 0

    private func step(_ distance: Int, extending: Bool = false) {
        let count = numberOfItems(inSection: 0)
        guard count > 0 else { return }
        let chosen = selectionIndexPaths.map(\.item)
        if let first = chosen.min(), let last = chosen.max() {
            // Selected some other way since: go on from the end being moved.
            if !chosen.contains(cursor) || !chosen.contains(anchor) || abs(cursor - anchor) != last - first {
                (anchor, cursor) = distance > 0 ? (first, last) : (last, first)
            }
            let next = cursor + distance
            if (0..<count).contains(next) {
                cursor = next
            } else if distance > 1, cursor / distance < (count - 1) / distance {
                cursor = count - 1 // The last row is shorter: go to its end.
            }
        } else {
            cursor = distance > 0 ? 0 : count - 1
            anchor = cursor
        }
        if !extending { anchor = cursor }
        selectionIndexPaths = Set((min(anchor, cursor)...max(anchor, cursor)).map { IndexPath(item: $0, section: 0) })
        scrollToItems(at: [IndexPath(item: cursor, section: 0)], scrollPosition: .nearestHorizontalEdge)
        pane?.selectionChanged()
    }

    /// Tables jump to a name as you type it; collections have to be taught.
    private func selectByTyping(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.isDisjoint(with: [.command, .control, .option]),
              event.specialKey == nil, let text = event.characters, !text.isEmpty,
              let pane, text.rangeOfCharacter(from: .controlCharacters) == nil else { return false }
        if Date().timeIntervalSince(lastTyped) > 1 { typed = "" }
        lastTyped = Date()
        typed += text
        if let match = pane.items.first(where: {
            $0.displayName.range(of: typed, options: [.caseInsensitive, .diacriticInsensitive, .anchored]) != nil
        }) { pane.select([match.path]) }
        return true
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        window?.makeFirstResponder(self)
        if let index = indexPathForItem(at: convert(event.locationInWindow, from: nil)) {
            if !selectionIndexPaths.contains(index) { selectionIndexPaths = [index] }
        } else {
            deselectAll(nil)
        }
        pane?.selectionChanged()
        return pane?.contextMenu()
    }
}

/// The outline around a whole pane that files are about to be dropped into.
private final class DropGlow: NSView {
    var isShown = false {
        didSet {
            guard isShown != oldValue else { return }
            Motion.crossFade(self, duration: Motion.quick)
            needsDisplay = true
        }
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard isShown else { return }
        let outline = NSBezierPath(
            roundedRect: safeAreaRect.insetBy(dx: 5, dy: 5), xRadius: Style.corner, yRadius: Style.corner)
        Style.look.accent.withAlphaComponent(0.07).setFill()
        outline.fill()
        Style.look.accent.setStroke()
        outline.lineWidth = 2
        outline.stroke()
    }
}
