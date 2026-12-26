import AppKit
import QuickLookThumbnailing

/// The panel on the right: a preview and the facts about what is selected.
/// Pure AppKit with lazy view creation so neither launch nor toggling the panel
/// ever pays SwiftUI ViewGraph/AttributeGraph startup or layout cost.
final class InspectorController: NSViewController {
    private struct Fact {
        let id: String
        let value: String
    }

    private var scrollView: NSScrollView?
    private var docView: InspectorContentView?
    private var emptyView: InspectorEmptyView?

    private var latest: [FileItem] = []
    private var measuring: Core.Job?
    private var shownFingerprint = ""
    private var shownPath = ""
    private var isBuilt = false

    private var titleText = ""
    private var kindText = ""
    private var sizeText = ""
    private var previewImages: [NSImage] = []
    private var isPagePreview = false
    private var facts: [Fact] = []
    private var tags: [FinderTag] = []

    override func loadView() {
        view = surface
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(tagsDidChange(_:)), name: FinderTags.didChange, object: nil)
    }

    deinit { NotificationCenter.default.removeObserver(self) }

    private let surface = Surface()
    private func dress() { surface.fill = Style.look.isSystem ? nil : Style.look.window }

    @objc private func restyle() {
        dress()
        emptyView?.restyle()
        docView?.restyle()
        // Folders look different now. A closed panel finds out when it opens.
        shownFingerprint = ""
        if isOpen { apply(latest) }
    }

    /// Nothing is read, measured or built while the panel is closed.
    var isOpen = false {
        didSet {
            guard isOpen != oldValue else { return }
            if isOpen {
                mountIfNeeded()
                apply(latest)
            } else {
                // Stop any in-flight folder measurement while closed, but keep
                // rendered views intact so reopening with the same selection is instant.
                measuring = nil
            }
        }
    }

    func show(_ items: [FileItem]) {
        latest = items
        if isOpen { apply(items) }
    }

    private func mountIfNeeded() {
        guard !isBuilt else { return }
        isBuilt = true

        let empty = InspectorEmptyView()
        empty.frame = view.bounds
        empty.autoresizingMask = [.width, .height]
        view.addSubview(empty)
        emptyView = empty

        let content = InspectorContentView()
        let scroll = NSScrollView()
        scroll.documentView = content
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        scroll.frame = view.bounds
        scroll.autoresizingMask = [.width, .height]
        scroll.isHidden = true
        view.addSubview(scroll)
        docView = content
        scrollView = scroll
    }

    @objc private func tagsDidChange(_ notification: Notification) {
        guard isOpen, !shownPath.isEmpty,
              let paths = notification.userInfo?[FinderTags.pathsUserInfoKey] as? Set<String>,
              paths.contains(shownPath) else { return }
        if let updated = (notification.userInfo?["tags"] as? [String: [FinderTag]])?[shownPath] {
            tags = updated
            renderTags()
        } else {
            let path = shownPath
            DispatchQueue.global(qos: .utility).async { [weak self] in
                let loaded = FinderTags.readSync(at: path)
                DispatchQueue.main.async {
                    guard let self, self.isOpen, self.shownPath == path else { return }
                    self.tags = loaded
                    self.renderTags()
                }
            }
        }
    }

    /// Every item counts: two selections can share their ends and differ in between.
    private static func fingerprint(_ items: [FileItem]) -> String {
        guard !items.isEmpty else { return "" }
        var hasher = Hasher()
        for item in items {
            hasher.combine(item.path)
            hasher.combine(item.entry.modified)
            hasher.combine(item.entry.size)
        }
        return "\(items.count)|\(items[0].path)|\(hasher.finalize())"
    }

    private func apply(_ items: [FileItem]) {
        let key = InspectorController.fingerprint(items)
        // If we closed while a folder measurement was still in flight, re-measure on reopen.
        if key == shownFingerprint && !(sizeText == L("Calculating…") && measuring == nil) {
            return
        }
        shownFingerprint = key
        measuring = nil
        previewImages = items.prefix(3).map(\.icon)
        isPagePreview = false
        kindText = ""
        facts = []
        tags = []
        sizeText = ""
        shownPath = items.count == 1 ? items[0].path : ""

        guard !items.isEmpty else {
            titleText = ""
            renderAll()
            return
        }
        measure(items)
        guard items.count == 1 else {
            titleText = L("%d items", items.count)
            renderAll()
            return
        }

        let item = items[0]
        titleText = item.displayName
        if let readyTags = FinderTags.shared.cached(for: item) {
            tags = readyTags
        } else {
            FinderTags.shared.load(for: item) { [weak self] loaded in
                guard let self, self.shownFingerprint == key else { return }
                self.tags = loaded
                self.renderTags()
            }
        }
        kindText = item.kind
        facts = [
            Fact(id: L("Location"), value: (item.path.parentFolder as NSString).abbreviatingWithTildeInPath),
            Fact(id: L("Created"), value: Format.date(item.entry.created)),
            Fact(id: L("Modified"), value: Format.date(item.entry.modified)),
        ]
        renderAll()

        if item.cachedIcon == nil {
            MetadataCache.shared.loadIcon(for: item) { [weak self] icon in
                guard let self, self.shownFingerprint == key, !self.isPagePreview else { return }
                self.previewImages = [icon]
                self.renderPreview()
            }
        }

        // Read symlink target / POSIX permissions off the main thread.
        let path = item.path
        let isSymlink = item.entry.isSymlink
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var extra: [Fact] = []
            if isSymlink, let original = try? FileManager.default.destinationOfSymbolicLink(atPath: path) {
                extra.append(Fact(id: L("Original"), value: original))
            }
            if let attributes = try? FileManager.default.attributesOfItem(atPath: path) {
                let owner = attributes[.ownerAccountName] as? String ?? "?"
                let mode = (attributes[.posixPermissions] as? Int ?? 0)
                extra.append(Fact(id: L("Permissions"), value: "\(owner) · \(InspectorController.describe(mode))"))
            }
            guard !extra.isEmpty else { return }
            DispatchQueue.main.async {
                guard let self, self.shownFingerprint == key else { return }
                self.facts.append(contentsOf: extra)
                self.renderFacts()
            }
        }

        let request = QLThumbnailGenerator.Request(
            fileAt: item.url, size: CGSize(width: 240, height: 240), scale: 2, representationTypes: .thumbnail)
        QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { [weak self] thumbnail, _ in
            guard let image = thumbnail?.nsImage else { return }
            DispatchQueue.main.async {
                guard let self, self.shownFingerprint == key else { return }
                self.isPagePreview = true
                self.previewImages = [image]
                self.renderPreview()
            }
        }
    }

    private func measure(_ items: [FileItem]) {
        let files = items.filter { !$0.entry.isDirectory }.compactMap(\.entry.size).reduce(0, +)
        let folders = items.filter(\.entry.isDirectory).map(\.path)
        guard !folders.isEmpty else {
            sizeText = Format.size(files)
            return
        }
        sizeText = L("Calculating…")
        let job = Core.measure(folders)
        measuring = job
        job.observe { [weak self] in
            guard let self, self.measuring === job, job.progress.finished else { return }
            self.measuring = nil
            self.sizeText = Format.size(files + folders.compactMap(Core.measuredSize).reduce(0, +))
            self.renderSummary()
        }
    }

    private var summaryText: String {
        [kindText, sizeText].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func renderAll() {
        let isEmpty = titleText.isEmpty
        emptyView?.isHidden = !isEmpty
        scrollView?.isHidden = isEmpty
        guard !isEmpty, let docView else { return }
        docView.setPreview(previewImages, isPage: isPagePreview)
        docView.setTitle(titleText)
        docView.setSummary(summaryText)
        docView.setTags(tags)
        docView.setFacts(facts.map { ($0.id, $0.value) })
    }

    private func renderPreview() {
        docView?.setPreview(previewImages, isPage: isPagePreview)
    }

    private func renderSummary() {
        docView?.setSummary(summaryText)
    }

    private func renderTags() {
        docView?.setTags(tags)
    }

    private func renderFacts() {
        docView?.setFacts(facts.map { ($0.id, $0.value) })
    }

    /// 0o755 → "rwxr-xr-x"
    private static func describe(_ mode: Int) -> String {
        String(zip("rwxrwxrwx", (0..<9).reversed()).map { letter, bit in mode & (1 << bit) != 0 ? letter : "-" })
    }
}

/// Centered placeholder shown when nothing is selected.
private final class InspectorEmptyView: NSView {
    private let icon = NSImageView()
    private let label = NSTextField(labelWithString: L("Nothing selected"))

    override init(frame: NSRect) {
        super.init(frame: frame)
        icon.image = NSImage(systemSymbolName: "info.circle", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 30, weight: .light))
        label.alignment = .center
        addSubview(icon)
        addSubview(label)
        restyle()
    }

    func restyle() {
        icon.contentTintColor = Style.look.inkFaint
        label.font = Style.look.font(12)
        label.textColor = Style.look.inkSoft
        needsLayout = true
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        let iconSize = icon.fittingSize
        let labelSize = label.fittingSize
        let spacing: CGFloat = 10
        let totalH = iconSize.height + spacing + labelSize.height
        let topY = floor((bounds.height - totalH) / 2)
        icon.frame = NSRect(
            x: floor((bounds.width - iconSize.width) / 2), y: topY,
            width: iconSize.width, height: iconSize.height)
        label.frame = NSRect(
            x: 12, y: topY + iconSize.height + spacing,
            width: max(0, bounds.width - 24), height: labelSize.height)
    }
}

/// Flipped document view with direct frame layout matching the inspector design.
private final class InspectorContentView: NSView {
    private let preview = PreviewPileView()
    private let titleLabel = NSTextField(wrappingLabelWithString: "")
    private let summaryLabel = NSTextField(labelWithString: "")
    private let tagsContainer = InspectorTagsView()
    private let divider = NSBox()
    private var factRows: [InspectorFactRow] = []
    private var activeFactCount = 0

    override init(frame: NSRect) {
        super.init(frame: frame)
        preview.setAccessibilityElement(false)

        titleLabel.alignment = .center
        titleLabel.maximumNumberOfLines = 3
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.isSelectable = true

        summaryLabel.alignment = .center

        divider.isHidden = true
        tagsContainer.isHidden = true

        addSubview(preview)
        addSubview(titleLabel)
        addSubview(summaryLabel)
        addSubview(tagsContainer)
        addSubview(divider)
        restyle()
    }

    func restyle() {
        let look = Style.look
        titleLabel.font = look.font(15, .semibold)
        titleLabel.textColor = look.ink
        summaryLabel.font = look.font(12, digits: true)
        summaryLabel.textColor = look.inkSoft
        divider.dress()
        tagsContainer.restyle()
        factRows.forEach { $0.restyle() }
        relayout()
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func viewDidMoveToSuperview() {
        super.viewDidMoveToSuperview()
        if let clip = superview as? NSClipView {
            clip.postsFrameChangedNotifications = true
            NotificationCenter.default.addObserver(
                self, selector: #selector(clipResized), name: NSView.frameDidChangeNotification, object: clip)
            relayout()
        }
    }

    deinit { NotificationCenter.default.removeObserver(self) }

    @objc private func clipResized() { relayout() }

    func setPreview(_ images: [NSImage], isPage: Bool) {
        preview.show(images, isPage: isPage)
        relayout()
    }

    func setTitle(_ text: String) {
        if titleLabel.stringValue != text {
            titleLabel.stringValue = text
            relayout()
        }
    }

    func setSummary(_ text: String) {
        if summaryLabel.stringValue != text {
            summaryLabel.stringValue = text
            relayout()
        }
    }

    func setTags(_ tags: [FinderTag]) {
        tagsContainer.show(tags)
        tagsContainer.isHidden = tags.isEmpty
        relayout()
    }

    func setFacts(_ items: [(String, String)]) {
        activeFactCount = items.count
        while factRows.count < items.count {
            let row = InspectorFactRow()
            addSubview(row)
            factRows.append(row)
        }
        for i in 0..<factRows.count {
            if i < items.count {
                factRows[i].isHidden = false
                factRows[i].show(label: items[i].0, value: items[i].1)
            } else {
                factRows[i].isHidden = true
            }
        }
        divider.isHidden = items.isEmpty
        relayout()
    }

    override func layout() {
        super.layout()
        layoutAtWidth(bounds.width)
    }

    private func relayout() {
        let clipWidth = (superview as? NSClipView)?.bounds.width ?? bounds.width
        guard clipWidth > 0 else { return }
        let height = layoutAtWidth(clipWidth)
        // What lies under the toolbar is not room: counting it would always leave something to scroll.
        let room = (superview as? NSClipView).map { $0.bounds.height - $0.contentInsets.top - $0.contentInsets.bottom }
        let targetH = max(height, room ?? 0)
        if abs(frame.width - clipWidth) > 0.5 || abs(frame.height - targetH) > 0.5 {
            frame = NSRect(x: 0, y: 0, width: clipWidth, height: targetH)
        }
    }

    @discardableResult
    private func layoutAtWidth(_ totalWidth: CGFloat) -> CGFloat {
        let padH: CGFloat = 18
        let padV: CGFloat = 14
        let contentW = max(40, totalWidth - padH * 2)
        var y = padV

        let previewH = preview.preferredHeight(forWidth: contentW)
        preview.frame = NSRect(x: padH, y: y, width: contentW, height: previewH)
        preview.layoutCards()
        y += previewH + 14

        let titleH = InspectorContentView.measureHeight(titleLabel, width: contentW, maxLines: 3)
        titleLabel.frame = NSRect(x: padH, y: y, width: contentW, height: titleH)
        y += titleH + 3

        let summaryH = summaryLabel.stringValue.isEmpty ? 0 : ceil(summaryLabel.fittingSize.height)
        summaryLabel.frame = NSRect(x: padH, y: y, width: contentW, height: summaryH)
        y += summaryH

        if !tagsContainer.isHidden {
            y += 10
            let tagsH = tagsContainer.layoutInWidth(contentW)
            tagsContainer.frame = NSRect(x: padH, y: y, width: contentW, height: tagsH)
            y += tagsH
        }

        if activeFactCount > 0 {
            y += 16
            divider.frame = NSRect(x: padH, y: y, width: contentW, height: 1)
            y += 1 + 16
            for i in 0..<activeFactCount {
                let row = factRows[i]
                let rowH = row.layoutInWidth(contentW)
                row.frame = NSRect(x: padH, y: y, width: contentW, height: rowH)
                y += rowH + (i + 1 < activeFactCount ? 11 : 0)
            }
        }
        return y + padV
    }

    fileprivate static func measureHeight(_ field: NSTextField, width: CGFloat, maxLines: Int) -> CGFloat {
        guard !field.stringValue.isEmpty, let cell = field.cell else { return 0 }
        let single = ceil(cell.cellSize(forBounds: NSRect(x: 0, y: 0, width: 10000, height: 1000)).height)
        let full = ceil(cell.cellSize(forBounds: NSRect(x: 0, y: 0, width: width, height: 10000)).height)
        return min(full, single * CGFloat(maxLines))
    }
}

/// One picture for one file; for several, up to three in a loose pile.
private final class PreviewPileView: NSView {
    private var images: [NSImage] = []
    private var isPage = false
    private let cardHolders: [StillLayer] = (0..<3).map { _ in StillLayer() }
    private let imageLayers: [StillLayer] = (0..<3).map { _ in StillLayer() }

    private static let rotations: [CGFloat] = [0, -7, 8]
    private static let offsetsX: [CGFloat] = [0, -26, 28]
    private static let offsetsY: [CGFloat] = [0, -6, -4]

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = false
        // Back-to-front so index 0 sits on top.
        for i in (0..<3).reversed() {
            let holder = cardHolders[i]
            holder.masksToBounds = false
            holder.shadowColor = NSColor.black.cgColor
            holder.shadowRadius = 5
            holder.shadowOffset = CGSize(width: 0, height: 2)
            holder.isHidden = true

            let imgLayer = imageLayers[i]
            imgLayer.contentsGravity = .resizeAspect
            holder.addSublayer(imgLayer)
            layer?.addSublayer(holder)
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    /// A theme's folders are painted for light and for dark.
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        layoutCards()
    }

    func show(_ images: [NSImage], isPage: Bool) {
        self.images = Array(images.prefix(3))
        self.isPage = isPage
        layoutCards()
    }

    func preferredHeight(forWidth width: CGFloat) -> CGFloat {
        if images.count > 1 { return 184 }
        guard let img = images.first else { return 0 }
        let size = img.size
        guard size.width > 0, size.height > 0 else { return 190 }
        let maxW = max(1, width - 8)
        let maxH: CGFloat = 182
        let scale = min(maxW / size.width, maxH / size.height)
        return min(190, ceil(size.height * scale) + 8)
    }

    func layoutCards() {
        guard bounds.width > 0, bounds.height > 0 else { return }
        let multi = images.count > 1
        let pad: CGFloat = multi ? 34 : 4
        let boxW = max(1, bounds.width - pad * 2)
        let boxH = max(1, bounds.height - pad * 2)
        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2
        let shadowOpacity: Float = isPage ? 0.3 : 0.15

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for i in 0..<3 {
            let holder = cardHolders[i]
            let imgLayer = imageLayers[i]
            guard i < images.count else {
                holder.isHidden = true
                imgLayer.contents = nil
                continue
            }
            let image = images[i]
            let natural = image.size
            let fit: CGSize
            if natural.width > 0, natural.height > 0 {
                let s = min(boxW / natural.width, boxH / natural.height)
                fit = CGSize(width: floor(natural.width * s), height: floor(natural.height * s))
            } else {
                let side = min(boxW, boxH)
                fit = CGSize(width: side, height: side)
            }
            holder.isHidden = false
            holder.shadowOpacity = shadowOpacity
            holder.bounds = CGRect(origin: .zero, size: fit)
            holder.position = CGPoint(
                x: bounds.midX + PreviewPileView.offsetsX[i],
                y: bounds.midY + PreviewPileView.offsetsY[i])
            let deg = PreviewPileView.rotations[i]
            holder.transform = deg == 0
                ? CATransform3DIdentity
                : CATransform3DMakeRotation(deg * .pi / 180, 0, 0, 1)

            imgLayer.frame = holder.bounds
            imgLayer.cornerRadius = isPage ? 5 : 0
            imgLayer.masksToBounds = isPage
            imgLayer.contentsScale = scale
            imgLayer.contents = Motion.picture(image, side: max(fit.width, fit.height), scale: scale)
        }
        CATransaction.commit()
    }
}

/// Centered row of tag capsule pills.
private final class InspectorTagsView: NSView {
    private var pills: [NSView] = []
    private var tags: [FinderTag] = []

    override var isFlipped: Bool { true }

    /// Layers keep the color they were given; light and dark need their own.
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        restyle()
    }

    func restyle() {
        guard !tags.isEmpty else { return }
        effectiveAppearance.performAsCurrentDrawingAppearance { show(tags) }
        _ = layoutInWidth(bounds.width)
    }

    func show(_ tags: [FinderTag]) {
        self.tags = tags
        pills.forEach { $0.removeFromSuperview() }
        pills.removeAll()
        for tag in tags {
            let pill = makePill(tag)
            addSubview(pill)
            pills.append(pill)
        }
        setAccessibilityElement(!tags.isEmpty)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel(L("Tags"))
        setAccessibilityValue(tags.map(\.name).joined(separator: ", "))
    }

    private func makePill(_ tag: FinderTag) -> NSView {
        let pill = NSView()
        pill.wantsLayer = true
        let look = Style.look
        pill.layer?.backgroundColor = (look.isSystem
            ? NSColor.quaternaryLabelColor.withAlphaComponent(0.35) : look.hover).cgColor
        var x: CGFloat = 8
        let label = NSTextField(labelWithString: tag.name)
        label.font = look.font(11)
        label.textColor = look.ink
        label.lineBreakMode = .byTruncatingTail
        let labelSize = label.fittingSize
        let h = ceil(labelSize.height) + 6
        if let color = tag.color {
            let dot = NSView(frame: NSRect(x: x, y: floor((h - 8) / 2), width: 8, height: 8))
            dot.wantsLayer = true
            dot.layer?.backgroundColor = color.cgColor
            dot.layer?.cornerRadius = 4
            pill.addSubview(dot)
            x += 8 + 5
        }
        label.frame = NSRect(x: x, y: floor((h - labelSize.height) / 2), width: ceil(labelSize.width), height: ceil(labelSize.height))
        pill.addSubview(label)
        let w = x + ceil(labelSize.width) + 8
        pill.frame = NSRect(x: 0, y: 0, width: w, height: h)
        pill.layer?.cornerRadius = h / 2
        return pill
    }

    func layoutInWidth(_ width: CGFloat) -> CGFloat {
        guard !pills.isEmpty else { return 0 }
        let spacing: CGFloat = 6
        let totalW = pills.map(\.frame.width).reduce(0, +) + spacing * CGFloat(pills.count - 1)
        var x = max(0, floor((width - totalW) / 2))
        var maxH: CGFloat = 0
        for pill in pills {
            let w = min(pill.frame.width, max(0, width - x))
            pill.frame = NSRect(x: x, y: 0, width: w, height: pill.frame.height)
            x += w + spacing
            maxH = max(maxH, pill.frame.height)
        }
        return maxH
    }
}

/// One label/value fact row in the inspector.
private final class InspectorFactRow: NSView {
    private let nameLabel = NSTextField(labelWithString: "")
    private let valueLabel = NSTextField(wrappingLabelWithString: "")

    override init(frame: NSRect) {
        super.init(frame: frame)
        valueLabel.maximumNumberOfLines = 4
        // Paths have no spaces to break at.
        valueLabel.lineBreakMode = .byCharWrapping
        valueLabel.cell?.truncatesLastVisibleLine = true
        valueLabel.isSelectable = true
        addSubview(nameLabel)
        addSubview(valueLabel)
        restyle()
    }

    func restyle() {
        nameLabel.font = Style.look.font(11)
        nameLabel.textColor = Style.look.inkSoft
        valueLabel.font = Style.look.font(12, digits: true)
        valueLabel.textColor = Style.look.ink
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    func show(label: String, value: String) {
        nameLabel.stringValue = label
        valueLabel.stringValue = value
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
        setAccessibilityLabel(label)
        setAccessibilityValue(value)
    }

    func layoutInWidth(_ width: CGFloat) -> CGFloat {
        let nameH = ceil(nameLabel.fittingSize.height)
        nameLabel.frame = NSRect(x: 0, y: 0, width: width, height: nameH)
        let valH = InspectorContentView.measureHeight(valueLabel, width: width, maxLines: 4)
        valueLabel.frame = NSRect(x: 0, y: nameH + 2, width: width, height: valH)
        return nameH + 2 + valH
    }
}
