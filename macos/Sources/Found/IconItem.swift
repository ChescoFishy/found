import AppKit
import QuickLookThumbnailing

/// One icon in the grid: loads what it shows and hands it to its `IconView`.
final class IconItem: NSCollectionViewItem {
    static let identifier = NSUserInterfaceItemIdentifier("IconItem")

    static func size(for side: CGFloat) -> NSSize {
        let grid = Style.look.theme.grid
        return NSSize(width: max(side + grid.padding, grid.narrowest), height: side + IconView.textHeight)
    }

    private final class Thumbnail {
        let image: NSImage
        /// Pictures and pages get an edge and a shadow; cut-out shapes do not.
        let isPage: Bool
        init(_ image: NSImage, isPage: Bool) {
            self.image = image
            self.isPage = isPage
        }
    }

    private static let thumbnails: NSCache<NSString, Thumbnail> = {
        let cache = NSCache<NSString, Thumbnail>()
        cache.countLimit = 400
        cache.totalCostLimit = 64 * 1024 * 1024 // 64 MB cap
        return cache
    }()

    let face = IconView()
    var nameField: NameField { face.nameField }
    private var item: FileItem?
    private var currentPath = ""
    private var onOpen: (() -> Void)?
    private var request: QLThumbnailGenerator.Request?
    /// The size of preview on show or on its way.
    private var loadedSide: CGFloat = 0

    override func loadView() {
        face.onDoubleClick = { [weak self] in self?.onOpen?() }
        face.onResize = { [weak self] in self?.resized() }
        view = face
        NotificationCenter.default.addObserver(
            self, selector: #selector(tagsDidChange(_:)), name: FinderTags.didChange, object: nil)
    }

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        if let request { QLThumbnailGenerator.shared.cancel(request) }
        request = nil
        currentPath = ""
        item = nil
        face.isHovered = false
        face.layer?.removeAllAnimations()
    }

    override var isSelected: Bool { didSet { showSelection() } }
    override var highlightState: NSCollectionViewItem.HighlightState { didSet { showSelection() } }

    func showSelection() {
        let isSelected = highlightState == .forSelection || (isSelected && highlightState != .forDeselection)
        face.state = highlightState == .asDropTarget ? .dropTarget
            : !isSelected ? .plain
            : (collectionView as? FileCollectionView)?.hasFocus == true ? .selected : .selectedElsewhere
    }

    func show(_ item: FileItem, onOpen: @escaping () -> Void) {
        let path = item.path
        self.item = item
        currentPath = path
        self.onOpen = onOpen
        face.show(item.displayName, dimsExtension: !item.entry.isDirectory, isFolder: item.isFolder)
        face.showFading(of: item)
        view.toolTip = toolTip(for: item)
        if let readyTags = FinderTags.shared.cached(for: item) {
            face.show(readyTags)
        } else {
            face.show([])
            FinderTags.shared.load(for: item) { [weak self] tags in
                guard let self, self.currentPath == path else { return }
                self.face.show(tags)
            }
        }
        loadThumbnail()
        showSelection()

        if !item.displayNameResolved {
            MetadataCache.shared.loadDisplayName(for: item) { [weak self] localized in
                guard let self, self.currentPath == path else { return }
                self.face.show(localized, dimsExtension: false, isFolder: item.isFolder)
                self.view.toolTip = self.toolTip(for: item)
            }
        }
    }

    private func toolTip(for item: FileItem) -> String {
        item.displayName + "\n" + item.kind + (item.entry.size.map { " · " + Format.size($0) } ?? "")
    }

    @objc private func tagsDidChange(_ notification: Notification) {
        guard let paths = notification.userInfo?[FinderTags.pathsUserInfoKey] as? Set<String>,
              paths.contains(currentPath), let item else { return }
        if let updated = (notification.userInfo?["tags"] as? [String: [FinderTag]])?[currentPath] {
            item.loadedTags = updated
            face.show(updated)
        } else {
            item.loadedTags = nil
            let path = currentPath
            FinderTags.shared.load(for: item) { [weak self] tags in
                guard let self, self.currentPath == path else { return }
                self.face.show(tags)
            }
        }
    }

    // MARK: Picture

    /// Previews come in a few sizes and are scaled to fit, so resizing icons
    /// asks for a new one at most twice.
    private static func previewSide(for side: CGFloat) -> CGFloat { side <= 64 ? 64 : side <= 128 ? 128 : 200 }

    private func resized() {
        if IconItem.previewSide(for: Preferences.iconSize) != loadedSide { loadThumbnail() }
    }

    private func loadThumbnail() {
        guard let item else { return }
        if let request { QLThumbnailGenerator.shared.cancel(request) }
        request = nil
        let path = item.path
        let side = IconItem.previewSide(for: Preferences.iconSize)
        loadedSide = side
        let scale = view.window?.backingScaleFactor ?? 2
        let key = "\(path)|\(item.entry.modified.timeIntervalSince1970)|\(Int(side))" as NSString
        if let ready = IconItem.thumbnails.object(forKey: key) {
            face.show(ready.image, isPage: ready.isPage, isPreview: true)
            face.shownPath = path
            return
        }
        // Growing an icon keeps the smaller preview until the sharper one is in.
        if face.shownPath != path || !face.isPage {
            face.show(item.icon, isPage: false)
            face.shownPath = path
        }
        if item.cachedIcon == nil {
            MetadataCache.shared.loadIcon(for: item) { [weak self] image in
                guard let self, self.currentPath == path, !self.face.isPage else { return }
                self.face.show(image, isPage: false)
            }
        }
        guard !item.entry.isDirectory else { return }
        let request = QLThumbnailGenerator.Request(
            fileAt: item.url, size: CGSize(width: side, height: side),
            scale: scale, representationTypes: .thumbnail)
        self.request = request
        QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { [weak self] thumbnail, _ in
            guard let thumbnail else { return }
            let ready = Thumbnail(thumbnail.nsImage, isPage: IconItem.fillsItsFrame(thumbnail.cgImage))
            let pixels = Int(side * scale)
            let cost = max(4096, pixels * pixels * 4)
            DispatchQueue.main.async {
                IconItem.thumbnails.setObject(ready, forKey: key, cost: cost)
                guard let self, self.request === request else { return }
                self.face.show(ready.image, isPage: ready.isPage, isPreview: true, fades: true)
                self.face.shownPath = path
            }
        }
    }

    /// Is the picture solid out to its corners? Looks at a 4×4 copy of it.
    private static func fillsItsFrame(_ image: CGImage) -> Bool {
        var pixels = [UInt8](repeating: 0, count: 16)
        return pixels.withUnsafeMutableBytes { buffer in
            guard let context = CGContext(
                data: buffer.baseAddress, width: 4, height: 4, bitsPerComponent: 8, bytesPerRow: 4,
                space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue)
            else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: 4, height: 4))
            return [0, 3, 12, 15].allSatisfy { buffer[$0] > 240 }
        }
    }

    // MARK: Dragging

    override var draggingImageComponents: [NSDraggingImageComponent] {
        let component = NSDraggingImageComponent(key: .icon)
        component.contents = face.iconImage
        component.frame = view.convert(face.iconView.bounds, from: face.iconView)
        return [component]
    }
}
