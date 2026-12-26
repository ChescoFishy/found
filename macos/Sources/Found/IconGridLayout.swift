import AppKit

/// Icons in even rows, spread across the width. Every position is worked out
/// from its index, so 10,000 icons cost the same to lay out as ten, and the
/// size can follow a finger.
final class IconGridLayout: NSCollectionViewLayout {
    static let inset: CGFloat = 14
    private static let rowGap: CGFloat = 6

    var itemSize = NSSize(width: 100, height: 120) {
        didSet { if itemSize != oldValue { invalidateLayout() } }
    }
    private(set) var columns = 1
    private var slot: CGFloat = 100
    private var count = 0
    private var laidOutWidth: CGFloat = 0
    private var inserted: Set<IndexPath> = []
    private var removed: Set<IndexPath> = []

    /// The collection is as wide as its contents, so asking it for its own width
    /// would keep it from ever getting narrower, and make the window grow instead.
    private var visibleWidth: CGFloat {
        collectionView?.enclosingScrollView?.contentView.bounds.width ?? collectionView?.bounds.width ?? 0
    }

    override func prepare() {
        super.prepare()
        guard let collectionView else { return }
        count = collectionView.numberOfSections > 0 ? collectionView.numberOfItems(inSection: 0) : 0
        laidOutWidth = visibleWidth
        let width = max(visibleWidth - IconGridLayout.inset * 2, itemSize.width)
        columns = max(1, Int(width / (itemSize.width + 4)))
        slot = width / CGFloat(columns)
    }

    func frame(at index: Int) -> NSRect {
        NSRect(
            x: (IconGridLayout.inset + (CGFloat(index % columns) + 0.5) * slot - itemSize.width / 2).rounded(),
            y: IconGridLayout.inset + CGFloat(index / columns) * (itemSize.height + IconGridLayout.rowGap),
            width: itemSize.width, height: itemSize.height)
    }

    override var collectionViewContentSize: NSSize {
        let rows = (count + columns - 1) / columns
        return NSSize(
            width: visibleWidth,
            height: IconGridLayout.inset * 2 + CGFloat(rows) * (itemSize.height + IconGridLayout.rowGap))
    }

    override func layoutAttributesForElements(in rect: NSRect) -> [NSCollectionViewLayoutAttributes] {
        guard count > 0 else { return [] }
        let height = itemSize.height + IconGridLayout.rowGap
        let first = max(0, Int((rect.minY - IconGridLayout.inset) / height)) * columns
        let end = min(count, (max(0, Int((rect.maxY - IconGridLayout.inset) / height)) + 1) * columns)
        guard first < end else { return [] }
        var out: [NSCollectionViewLayoutAttributes] = []
        out.reserveCapacity(end - first)
        for index in first..<end {
            let attributes = NSCollectionViewLayoutAttributes(forItemWith: IndexPath(item: index, section: 0))
            attributes.frame = frame(at: index)
            out.append(attributes)
        }
        return out
    }

    override func layoutAttributesForItem(at indexPath: IndexPath) -> NSCollectionViewLayoutAttributes? {
        let attributes = NSCollectionViewLayoutAttributes(forItemWith: indexPath)
        attributes.frame = frame(at: indexPath.item)
        return attributes
    }

    /// The collection doesn't hear about its scroll view changing width: it
    /// would keep the old columns, and leave out icons past its old edge.
    var fitsWidth: Bool { collectionView?.preparedContentRect.width == visibleWidth }

    func followWidth() {
        guard let collectionView else { return }
        invalidateLayout()
        collectionView.prepareContent(in: collectionView.visibleRect)
    }

    override func shouldInvalidateLayout(forBoundsChange newBounds: NSRect) -> Bool {
        visibleWidth != laidOutWidth
    }

    // MARK: Arriving and leaving

    override func prepare(forCollectionViewUpdates updates: [NSCollectionViewUpdateItem]) {
        super.prepare(forCollectionViewUpdates: updates)
        for update in updates {
            if update.updateAction == .insert, let path = update.indexPathAfterUpdate { inserted.insert(path) }
            if update.updateAction == .delete, let path = update.indexPathBeforeUpdate { removed.insert(path) }
        }
    }

    override func finalizeCollectionViewUpdates() {
        super.finalizeCollectionViewUpdates()
        inserted = []
        removed = []
    }

    override func initialLayoutAttributesForAppearingItem(at path: IndexPath) -> NSCollectionViewLayoutAttributes? {
        guard inserted.contains(path) else { return super.initialLayoutAttributesForAppearingItem(at: path) }
        return faded(path)
    }

    override func finalLayoutAttributesForDisappearingItem(at path: IndexPath) -> NSCollectionViewLayoutAttributes? {
        guard removed.contains(path) else { return super.finalLayoutAttributesForDisappearingItem(at: path) }
        return faded(path)
    }

    private func faded(_ path: IndexPath) -> NSCollectionViewLayoutAttributes? {
        let attributes = layoutAttributesForItem(at: path)
        attributes?.alpha = 0
        return attributes
    }
}
