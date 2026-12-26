import AppKit

/// Draws one icon: its picture standing on a common line, and under it up to
/// two lines of name. Laid out by hand, because it is resized while you pinch.
final class IconView: NSView, FileFace, NSCollectionViewElement {
    enum State { case plain, selected, selectedElsewhere, dropTarget }

    private final class FittedName {
        let text: NSAttributedString
        let size: NSSize
        let isSingleLine: Bool
        init(text: NSAttributedString, size: NSSize, isSingleLine: Bool) {
            self.text = text
            self.size = size
            self.isSingleLine = isSingleLine
        }
    }

    private static let top: CGFloat = 8
    private static let gap: CGFloat = 7
    private static let font = NSFont.systemFont(ofSize: 12)
    private static let lineHeight = ceil(font.ascender - font.descender + font.leading)
    /// Everything in a cell that is not the picture.
    static let textHeight = top + gap + lineHeight * 2 + 8

    private static let nameCache: NSCache<NSString, FittedName> = {
        let cache = NSCache<NSString, FittedName>()
        cache.countLimit = 800
        return cache
    }()

    let nameField = NameField()
    private let picture = PictureView()
    private let plate = CALayer()
    private let pill = CALayer()

    var onDoubleClick: (() -> Void)?
    var onResize: (() -> Void)?
    /// Whose preview is on show.
    var shownPath = ""

    private var name = ""
    private var tags: [NSColor] = []
    private var dimsExtension = false
    private var text = NSAttributedString()
    private var textSize = NSSize.zero
    private var textWidth: CGFloat = 0
    private var isSingleLine = false
    private var shownSelectedText = false
    private var shownTextVersion = 0
    private var appliedTextVersion = -1

    var state = State.plain {
        didSet {
            guard state != oldValue else { return }
            if state == .dropTarget { Motion.tap() }
            showName()
            needsDisplay = true
        }
    }
    var isHovered = false { didSet { if isHovered != oldValue { needsDisplay = true } } }

    /// Layout sizes every cell in O(1); skip AppKit's default Auto Layout
    /// `systemLayoutSizeFittingSize:` probe on every visible item.
    func preferredLayoutAttributesFitting(
        _ layoutAttributes: NSCollectionViewLayoutAttributes
    ) -> NSCollectionViewLayoutAttributes {
        layoutAttributes
    }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        plate.cornerRadius = 12
        plate.cornerCurve = .continuous
        pill.cornerRadius = 5
        pill.cornerCurve = .continuous
        for part in [plate, pill] {
            part.actions = ["position": NSNull(), "bounds": NSNull(), "backgroundColor": NSNull()]
            layer?.addSublayer(part)
        }
        nameField.font = IconView.font
        nameField.alignment = .center
        nameField.cell?.usesSingleLineMode = false
        nameField.cell?.wraps = true
        nameField.maximumNumberOfLines = 2
        nameField.lineBreakMode = .byWordWrapping
        // Avoid re-rasterizing glyph backing stores when only position moves during resize.
        nameField.layerContentsRedrawPolicy = .onSetNeedsDisplay
        // The cell's own tooltip has the whole name and more.
        nameField.allowsExpansionToolTips = false
        nameField.onEditing = { [weak self] in
            self?.needsLayout = true
            self?.needsDisplay = true
        }
        for view in [picture, nameField] { addSubview(view) }
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        if event.clickCount == 2 { onDoubleClick?() }
    }

    // MARK: Contents

    var isPage: Bool { picture.isPage }
    var isPreview: Bool { picture.castsShadow }
    var iconView: NSView { picture }
    var iconImage: NSImage? { picture.image }

    func show(_ image: NSImage, cgImage: CGImage? = nil, isPage: Bool, isPreview: Bool = false, fades: Bool = false) {
        picture.castsShadow = isPreview
        picture.isPage = isPage
        picture.setImage(image, cgImage: cgImage)
        needsLayout = true
        if fades { Motion.crossFade(picture, duration: Motion.quick) }
    }

    func show(_ name: String, dimsExtension: Bool) {
        guard name != self.name || dimsExtension != self.dimsExtension else { return }
        self.name = name
        self.dimsExtension = dimsExtension
        textWidth = 0
        isSingleLine = false
        needsLayout = true
    }

    func show(_ tags: [FinderTag]) {
        let colors = TagDotsView.colors(of: tags)
        guard colors != self.tags else { return }
        self.tags = colors
        textWidth = 0
        isSingleLine = false
        needsLayout = true
    }

    func showFading(of item: FileItem) {
        let alpha = item.isFaded ? Style.faded : 1
        if alphaValue != alpha { alphaValue = alpha }
    }

    // MARK: Layout

    override func setFrameSize(_ size: NSSize) {
        let changed = size != frame.size
        super.setFrameSize(size)
        if changed {
            needsLayout = true
            onResize?()
        }
    }

    override func layout() {
        super.layout()
        let side = bounds.height - IconView.textHeight
        let box = NSRect(x: (bounds.width - side) / 2, y: IconView.top, width: side, height: side)
        picture.show(in: box, of: self)

        let nameTop = box.maxY + IconView.gap
        let plateFrame = NSRect(x: box.minX - 7, y: box.minY - 6, width: side + 14, height: side + 10)
        if plate.frame != plateFrame { plate.frame = plateFrame }
        if nameField.isCurrentlyEditing {
            let editFrame = NSRect(x: 2, y: nameTop, width: bounds.width - 4, height: IconView.lineHeight * 2)
            if nameField.frame != editFrame { nameField.frame = editFrame }
            if !pill.isHidden { pill.isHidden = true }
            return
        }
        // Measuring text is the slow part, so small steps in size share a result.
        let width = ((bounds.width - 12) / 8).rounded(.down) * 8
        if width != textWidth {
            if isSingleLine, textWidth > 0, width >= textSize.width {
                textWidth = width
            } else {
                textWidth = width
                fitName(in: width)
            }
        }
        // A label keeps a little room of its own on each side. Single-line labels
        // keep their fitted width so resizing only moves origin without redrawing text.
        let labelWidth = isSingleLine ? textSize.width : width
        let labelFrame = NSRect(
            x: ((bounds.width - labelWidth) / 2).rounded() - 4, y: nameTop,
            width: labelWidth + 8, height: textSize.height)
        if nameField.frame.size != labelFrame.size {
            nameField.frame = labelFrame
        } else if nameField.frame.origin != labelFrame.origin {
            nameField.setFrameOrigin(labelFrame.origin)
        }
        if pill.isHidden { pill.isHidden = false }
        let pillFrame = NSRect(
            x: ((bounds.width - textSize.width) / 2).rounded() - 5, y: nameTop - 1,
            width: textSize.width + 10, height: textSize.height + 2)
        if pill.frame != pillFrame { pill.frame = pillFrame }
    }

    /// Two lines, and if that is not enough, the start and the end of the name:
    /// the end is where dates, numbers and extensions are.
    private func fitName(in width: CGFloat) {
        let cacheKey: NSString? = tags.isEmpty ? "\(Int(width))|\(dimsExtension ? 1 : 0)|\(name)" as NSString : nil
        if let cacheKey, let cached = IconView.nameCache.object(forKey: cacheKey) {
            text = cached.text
            textSize = cached.size
            isSingleLine = cached.isSingleLine
            shownTextVersion += 1
            showName()
            return
        }
        func measure(_ string: String) -> (NSAttributedString, NSSize, fits: Bool) {
            let styled = Style.fileName(
                string, font: IconView.font, alignment: .center, dimsExtension: dimsExtension)
            let text: NSAttributedString
            if tags.isEmpty {
                text = styled
            } else {
                let mutable = NSMutableAttributedString(attributedString: styled)
                let dots = NSTextAttachment()
                dots.image = TagDotsView.image(of: tags)
                let style = mutable.attributes(at: 0, effectiveRange: nil)
                mutable.insert(NSAttributedString(string: "\u{2009}", attributes: style), at: 0)
                mutable.insert(NSAttributedString(attachment: dots), at: 0)
                mutable.addAttributes(style, range: NSRange(location: 0, length: 1))
                text = mutable
            }
            let size = text.boundingRect(
                with: NSSize(width: width, height: .greatestFiniteMagnitude), options: .usesLineFragmentOrigin).size
            return (text, NSSize(width: min(ceil(size.width), width), height: ceil(size.height)),
                    size.height < IconView.lineHeight * 2.5)
        }
        var best = measure(name)
        if !best.fits {
            let tail = name.suffix(12)
            var low = 1, high = name.count - 12
            while low <= high {
                let middle = (low + high) / 2
                let attempt = measure(name.prefix(middle).trimmingCharacters(in: .whitespaces) + "…" + tail)
                if attempt.fits { best = attempt; low = middle + 1 } else { high = middle - 1 }
            }
        }
        text = best.0
        textSize = best.1
        isSingleLine = best.1.height < IconView.lineHeight * 1.5
        if let cacheKey {
            IconView.nameCache.setObject(
                FittedName(text: text, size: textSize, isSingleLine: isSingleLine), forKey: cacheKey)
        }
        shownTextVersion += 1
        showName()
    }

    private func showName() {
        guard !nameField.isCurrentlyEditing else { return }
        let bright = state == .selected || state == .dropTarget
        guard appliedTextVersion != shownTextVersion || shownSelectedText != bright else { return }
        appliedTextVersion = shownTextVersion
        shownSelectedText = bright
        guard bright else { return nameField.show(name, as: text) }
        let highlighted = NSMutableAttributedString(attributedString: text)
        highlighted.addAttribute(
            .foregroundColor, value: NSColor.alternateSelectedControlTextColor,
            range: NSRange(location: 0, length: highlighted.length))
        nameField.show(name, as: highlighted)
    }

    // MARK: Colors

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        let accent = NSColor.controlAccentColor
        let (back, label): (NSColor, NSColor) = switch state {
        case .plain: (isHovered ? Style.hover : .clear, .clear)
        case .selected: (accent.withAlphaComponent(0.18), .selectedContentBackgroundColor)
        case .selectedElsewhere: (Style.pressed, .unemphasizedSelectedContentBackgroundColor)
        case .dropTarget: (accent.withAlphaComponent(0.35), .selectedContentBackgroundColor)
        }
        plate.backgroundColor = back.cgColor
        pill.backgroundColor = label.cgColor
        picture.updateEdge()
    }
}

/// A picture that is only ever scaled by its layer, never drawn again, as its
/// icon grows and shrinks.
private final class PictureView: NSView {
    private let content = StillLayer()

    private(set) var image: NSImage?
    private var cgImage: CGImage?
    private var shadowBounds = NSRect.zero
    var isPage = false {
        didSet {
            guard isPage != oldValue else { return }
            content.cornerRadius = isPage ? 3 : 0
            content.masksToBounds = isPage
            content.borderWidth = isPage ? 0.5 : 0
            if !isPage {
                shadowBounds = .zero
                layer?.shadowPath = nil
            }
        }
    }
    /// White paper on a white window needs one to be seen at all.
    var castsShadow = false {
        didSet { if castsShadow != oldValue { layer?.shadowOpacity = castsShadow ? 0.28 : 0 } }
    }
    /// The size the picture was last made sharp for (used only when no CGImage was supplied).
    private var drawnSide: CGFloat = 0

    func setImage(_ image: NSImage, cgImage: CGImage?) {
        if let cgImage {
            self.image = image
            self.cgImage = cgImage
            drawnSide = 0
            if content.contents as AnyObject? !== cgImage {
                content.contents = cgImage
            }
        } else {
            if self.image !== image || self.cgImage != nil {
                self.image = image
                self.cgImage = nil
                drawnSide = 0
            }
        }
    }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        content.contentsGravity = .resizeAspect
        content.minificationFilter = .trilinear
        layer?.addSublayer(content)
        layer?.shadowRadius = 2.5
        layer?.shadowOffset = CGSize(width: 0, height: 1)
        layer?.shadowOpacity = 0
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Fit inside `box`, standing on its bottom edge like things on a shelf.
    func show(in box: NSRect, of parent: NSView) {
        guard let image, image.size.width > 0, image.size.height > 0 else { return }
        let ratio = min(box.width / image.size.width, box.height / image.size.height)
        let size = NSSize(width: (image.size.width * ratio).rounded(), height: (image.size.height * ratio).rounded())
        let target = NSRect(x: (box.midX - size.width / 2).rounded(), y: box.maxY - size.height, width: size.width, height: size.height)
        if frame != target { frame = target }
        if content.frame != bounds { content.frame = bounds }
        // Without a path the shadow follows the shape, which costs more; few need it.
        if isPage {
            if shadowBounds != bounds {
                shadowBounds = bounds
                layer?.shadowPath = CGPath(rect: bounds, transform: nil)
            }
        }
        // When a pre-rasterized CGImage is supplied, CALayer scales it on the GPU
        // without main-thread _NSImageLayerContents rasterization at CA commit.
        guard cgImage == nil else { return }
        if box.width > drawnSide {
            drawnSide = box.width * 1.25
            content.contents = Motion.picture(image, side: drawnSide, scale: parent.window?.backingScaleFactor ?? 2)
        }
    }

    func updateEdge() { content.borderColor = NSColor.labelColor.withAlphaComponent(0.18).cgColor }
}
