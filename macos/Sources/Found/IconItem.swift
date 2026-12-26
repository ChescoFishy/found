import AppKit
import os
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
        let cgImage: CGImage
        /// Pictures and pages get an edge and a shadow; cut-out shapes do not.
        let isPage: Bool
        init(_ image: NSImage, cgImage: CGImage, isPage: Bool) {
            self.image = image
            self.cgImage = cgImage
            self.isPage = isPage
        }
    }

    private final class RasterizedIcon {
        let image: NSImage
        let cgImage: CGImage
        init(_ image: NSImage, cgImage: CGImage) {
            self.image = image
            self.cgImage = cgImage
        }
    }

    private struct PlaceholderKey: Hashable {
        let id: ObjectIdentifier
        let side: Int
        let scale: Int
        /// Which theme's folder this is, and for light or dark; 0 for the system's icons.
        let look: Int
    }

    private static let thumbnails: NSCache<NSString, Thumbnail> = {
        let cache = NSCache<NSString, Thumbnail>()
        cache.countLimit = 400
        cache.totalCostLimit = 64 * 1024 * 1024 // 64 MB cap
        return cache
    }()

    /// Pre-rasterized per-file icons so CALayer displays a CGImage directly
    /// instead of rasterizing `_NSImageLayerContents` on the main thread at commit.
    private static let rasterizedIcons: NSCache<NSString, RasterizedIcon> = {
        let cache = NSCache<NSString, RasterizedIcon>()
        cache.countLimit = 600
        cache.totalCostLimit = 48 * 1024 * 1024
        return cache
    }()

    private static let rasterQueue = DispatchQueue(
        label: "found.icon.raster", qos: .userInitiated, attributes: .concurrent)
    private static let fallbackColorSpace = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
    private static var placeholderCGImages: [PlaceholderKey: CGImage] = [:]
    private static var placeholderWaiters: [PlaceholderKey: [(CGImage) -> Void]] = [:]

    let face = IconView()
    var nameField: NameField { face.nameField }
    private var item: FileItem?
    private var currentPath = ""
    private var onOpen: (() -> Void)?
    private var request: QLThumbnailGenerator.Request?
    /// Monotonic token checked off-main so reused cells skip stale raster work.
    private let generation = OSAllocatedUnfairLock(initialState: 0)
    /// How large the icon is meant to be.
    private var side: CGFloat = 72
    /// The size of preview on show or on its way.
    private var loadedSide: CGFloat = 0

    override func loadView() {
        face.onDoubleClick = { [weak self] in self?.onOpen?() }
        face.onResize = { [weak self] in self?.resized() }
        // A theme's folders are painted for light and for dark.
        face.onAppearance = { [weak self] in
            if Style.look.folder != nil, self?.item?.isFolder == true { self?.loadThumbnail() }
        }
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
        generation.withLock { $0 &+= 1 }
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

    /// Computed on demand when hovered so visible cells don't register per-cell
    /// tooltip tracking areas or run ByteCountFormatter during scroll/resize.
    func currentToolTip() -> String? {
        item.map(toolTip(for:))
    }

    func show(_ item: FileItem, side: CGFloat, onOpen: @escaping () -> Void) {
        let path = item.path
        self.item = item
        self.side = side
        currentPath = path
        self.onOpen = onOpen
        face.show(item.displayName, dimsExtension: item.showsExtension, isFolder: item.isFolder)
        face.showFading(of: item)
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
                if self.face.isHovered {
                    self.collectionView?.toolTip = self.toolTip(for: item)
                }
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
        side = (collectionView as? FileCollectionView)?.pane?.options.iconSize ?? side
        if IconItem.previewSide(for: side) != loadedSide { loadThumbnail() }
    }

    private func loadThumbnail() {
        guard let item else { return }
        if let request { QLThumbnailGenerator.shared.cancel(request) }
        request = nil
        let token = generation.withLock { state -> Int in
            state &+= 1
            return state
        }
        let path = item.path
        let side = IconItem.previewSide(for: side)
        loadedSide = side
        let scale = max(1, (view.window?.backingScaleFactor ?? 2).rounded())
        let colorSpace = view.window?.colorSpace?.cgColorSpace ?? IconItem.fallbackColorSpace
        let mtime = item.entry.modified.timeIntervalSince1970
        let plainKey = "\(path)|\(mtime)|\(Int(side))|\(Int(scale))"
        let isDark = Look.isDark(view.effectiveAppearance)
        let isThemed = Style.look.folder != nil && item.isFolder
        let key = (isThemed ? "\(plainKey)|\(Style.look.version)|\(isDark)" : plainKey) as NSString

        if let ready = IconItem.thumbnails.object(forKey: key) {
            face.show(ready.image, cgImage: ready.cgImage, isPage: ready.isPage, isPreview: true)
            face.shownPath = path
            return
        }

        if let rasterized = IconItem.rasterizedIcons.object(forKey: key) {
            if face.shownPath != path || !face.isPreview {
                face.show(rasterized.image, cgImage: rasterized.cgImage, isPage: false)
                face.shownPath = path
            }
        } else {
            // Growing an icon keeps the smaller CGImage scaled smoothly on GPU
            // until the sharper bitmap lands from the background queue.
            if face.shownPath != path {
                let placeholder = MetadataCache.shared.placeholderIcon(for: item.entry)
                let cg = IconItem.placeholderCGImage(
                    for: placeholder, side: side, scale: scale, colorSpace: colorSpace,
                    look: isThemed ? Style.look.version * 2 + (isDark ? 1 : 0) : 0
                ) { [weak self] sharp in
                    guard let self, self.currentPath == path, !self.face.isPreview,
                          self.face.iconImage === placeholder else { return }
                    self.face.show(placeholder, cgImage: sharp, isPage: false)
                }
                face.show(placeholder, cgImage: cg, isPage: false)
                face.shownPath = path
            }
            if let existing = item.cachedIcon {
                rasterizeFileIcon(
                    existing, path: path, key: key, side: side, scale: scale,
                    colorSpace: colorSpace, token: token)
            } else {
                MetadataCache.shared.loadIcon(for: item) { [weak self] image in
                    guard let self, self.currentPath == path, !self.face.isPreview else { return }
                    self.rasterizeFileIcon(
                        image, path: path, key: key, side: side, scale: scale,
                        colorSpace: colorSpace, token: token)
                }
            }
        }

        guard !item.entry.isDirectory else { return }
        let request = QLThumbnailGenerator.Request(
            fileAt: item.url, size: CGSize(width: side, height: side),
            scale: scale, representationTypes: .thumbnail)
        self.request = request
        QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { [weak self] thumbnail, _ in
            guard let thumbnail else { return }
            let raw = thumbnail.cgImage
            let isPage = IconItem.fillsItsFrame(raw)
            let cg = IconItem.matchColorSpace(raw, to: colorSpace)
            let ready = Thumbnail(thumbnail.nsImage, cgImage: cg, isPage: isPage)
            let pixels = Int(side * scale)
            let cost = max(4096, pixels * pixels * 4)
            DispatchQueue.main.async {
                IconItem.thumbnails.setObject(ready, forKey: key, cost: cost)
                guard let self, self.request === request else { return }
                self.face.show(ready.image, cgImage: ready.cgImage, isPage: ready.isPage, isPreview: true, fades: true)
                self.face.shownPath = path
            }
        }
    }

    private func rasterizeFileIcon(
        _ image: NSImage, path: String, key: NSString, side: CGFloat, scale: CGFloat,
        colorSpace: CGColorSpace, token: Int
    ) {
        if let cached = IconItem.rasterizedIcons.object(forKey: key) {
            guard currentPath == path, !face.isPreview else { return }
            face.show(cached.image, cgImage: cached.cgImage, isPage: false)
            face.shownPath = path
            return
        }
        let isDark = Look.isDark(view.effectiveAppearance)
        IconItem.rasterQueue.async { [weak self] in
            guard let self, self.generation.withLock({ $0 == token }) else { return }
            guard let cg = IconItem.rasterize(
                image.settled(isDark: isDark), side: side, scale: scale, colorSpace: colorSpace) else { return }
            let cost = max(4096, cg.width * cg.height * 4)
            let boxed = RasterizedIcon(image, cgImage: cg)
            DispatchQueue.main.async {
                IconItem.rasterizedIcons.setObject(boxed, forKey: key, cost: cost)
                guard self.currentPath == path, !self.face.isPreview,
                      self.generation.withLock({ $0 == token }) else { return }
                self.face.show(image, cgImage: cg, isPage: false)
                self.face.shownPath = path
            }
        }
    }

    /// Returns a cached CGImage for a shared type/folder placeholder icon.
    /// If another resolution bucket is already cached, returns it immediately
    /// and rasterizes the sharper bucket off-main.
    private static func placeholderCGImage(
        for picture: NSImage, side: CGFloat, scale: CGFloat, colorSpace: CGColorSpace, look: Int,
        onSharp: @escaping (CGImage) -> Void
    ) -> CGImage? {
        let id = ObjectIdentifier(picture)
        let image = picture.settled(isDark: look % 2 == 1)
        let key = PlaceholderKey(id: id, side: Int(side), scale: Int(scale), look: look)
        if let exact = placeholderCGImages[key] { return exact }
        for fallbackSide in [128, 64, 200] where fallbackSide != Int(side) {
            if let existing = placeholderCGImages[PlaceholderKey(
                id: id, side: fallbackSide, scale: Int(scale), look: look)] {
                let isFirst = placeholderWaiters[key] == nil
                placeholderWaiters[key, default: []].append(onSharp)
                if isFirst {
                    rasterQueue.async {
                        let sharp = rasterize(image, side: side, scale: scale, colorSpace: colorSpace)
                        DispatchQueue.main.async {
                            let waiters = placeholderWaiters.removeValue(forKey: key) ?? []
                            if let sharp {
                                placeholderCGImages[key] = sharp
                                waiters.forEach { $0(sharp) }
                            }
                        }
                    }
                }
                return existing
            }
        }
        // First time this file-type placeholder is ever seen: rasterize once and share across all items.
        if let cg = rasterize(image, side: side, scale: scale, colorSpace: colorSpace) {
            placeholderCGImages[key] = cg
            return cg
        }
        return nil
    }

    private static func rasterize(
        _ image: NSImage, side: CGFloat, scale: CGFloat, colorSpace: CGColorSpace
    ) -> CGImage? {
        let src = image.size
        guard src.width > 0, src.height > 0 else { return nil }
        let ratio = side / max(src.width, src.height)
        let pts = NSSize(
            width: max(1, (src.width * ratio).rounded()),
            height: max(1, (src.height * ratio).rounded()))
        var rect = NSRect(origin: .zero, size: pts)
        let hints: [NSImageRep.HintKey: Any] = [.ctm: AffineTransform(scale: scale)]
        if let cg = image.cgImage(forProposedRect: &rect, context: nil, hints: hints),
           cg.width >= Int(pts.width * scale * 0.75) {
            return matchColorSpace(cg, to: colorSpace)
        }
        let pw = max(1, Int((pts.width * scale).rounded()))
        let ph = max(1, Int((pts.height * scale).rounded()))
        guard let ctx = CGContext(
            data: nil, width: pw, height: ph, bitsPerComponent: 8, bytesPerRow: 0,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return nil }
        ctx.interpolationQuality = .high
        ctx.scaleBy(x: scale, y: scale)
        let nsCtx = NSGraphicsContext(cgContext: ctx, flipped: false)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = nsCtx
        image.draw(in: NSRect(origin: .zero, size: pts), from: .zero, operation: .copy, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        return ctx.makeImage()
    }

    /// Converts a CGImage to the window's color space off-main so Core Animation
    /// never runs `vImageConvert_AnyToAny` on the main thread during commit.
    private static func matchColorSpace(_ cg: CGImage, to colorSpace: CGColorSpace) -> CGImage {
        if let src = cg.colorSpace, src == colorSpace || (src.name != nil && src.name == colorSpace.name) {
            return cg
        }
        let pw = cg.width
        let ph = cg.height
        guard pw > 0, ph > 0,
              let ctx = CGContext(
                data: nil, width: pw, height: ph, bitsPerComponent: 8, bytesPerRow: 0,
                space: colorSpace,
                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)
        else { return cg }
        ctx.interpolationQuality = .none
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: pw, height: ph))
        return ctx.makeImage() ?? cg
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
