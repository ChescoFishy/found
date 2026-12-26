import AppKit

/// Draws one icon: its picture standing on a common line, and under it up to
/// two lines of name. Laid out by hand, because it is resized while you pinch.
final class IconView: NSView, FileFace {
    enum State { case plain, selected, selectedElsewhere, dropTarget }

    private static let top: CGFloat = 8
    private static let gap: CGFloat = 7
    private static var lineHeight: CGFloat { Style.look.gridLineHeight }
    /// Everything in a cell that is not the picture.
    static var textHeight: CGFloat { top + gap + lineHeight * 2 + 8 }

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
    private var isFolder = false
    private var styled = 0
    private var text = NSAttributedString()
    private var textSize = NSSize.zero
    private var textWidth: CGFloat = 0

    var state = State.plain {
        didSet {
            guard state != oldValue else { return }
            if state == .dropTarget { Motion.tap() }
            showName()
            needsDisplay = true
        }
    }
    var isHovered = false { didSet { if isHovered != oldValue { needsDisplay = true } } }

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        plate.cornerCurve = .continuous
        pill.cornerCurve = .continuous
        for part in [plate, pill] {
            part.actions = ["position": NSNull(), "bounds": NSNull(), "backgroundColor": NSNull()]
            layer?.addSublayer(part)
        }
        nameField.alignment = .center
        nameField.cell?.usesSingleLineMode = false
        nameField.cell?.wraps = true
        nameField.maximumNumberOfLines = 2
        nameField.lineBreakMode = .byWordWrapping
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
    var iconView: NSView { picture }
    var iconImage: NSImage? { picture.image }

    func show(_ image: NSImage, isPage: Bool, isPreview: Bool = false, fades: Bool = false) {
        picture.castsShadow = isPreview
        picture.isPage = isPage
        picture.image = image
        needsLayout = true
        if fades { Motion.crossFade(picture, duration: Motion.quick) }
    }

    private func restyle() {
        styled = Style.look.version
        let grid = Style.look.theme.grid
        plate.cornerRadius = grid.corner
        pill.cornerRadius = grid.labelCorner
        nameField.font = Style.look.gridFont
        name = ""
        needsDisplay = true
    }

    func show(_ name: String, dimsExtension: Bool, isFolder: Bool) {
        if styled != Style.look.version { restyle() }
        guard name != self.name || dimsExtension != self.dimsExtension || isFolder != self.isFolder else { return }
        self.name = name
        self.dimsExtension = dimsExtension
        self.isFolder = isFolder
        textWidth = 0
        needsLayout = true
    }

    func show(_ tags: [FinderTag]) {
        let colors = TagDotsView.colors(of: tags)
        guard colors != self.tags else { return }
        self.tags = colors
        textWidth = 0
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

    /// The plate is the whole cell: it holds the name too.
    private var isCell: Bool {
        if case .cell = Style.look.theme.grid.mark { return true }
        return false
    }

    override func layout() {
        super.layout()
        let side = bounds.height - IconView.textHeight
        let box = NSRect(x: (bounds.width - side) / 2, y: IconView.top, width: side, height: side)
        picture.show(in: box, of: self)

        let nameTop = box.maxY + IconView.gap
        plate.frame = isCell ? bounds : NSRect(x: box.minX - 7, y: box.minY - 6, width: side + 14, height: side + 10)
        if nameField.isCurrentlyEditing {
            nameField.frame = NSRect(x: 2, y: nameTop, width: bounds.width - 4, height: IconView.lineHeight * 2)
            pill.isHidden = true
            return
        }
        // Measuring text is the slow part, so small steps in size share a result.
        let width = ((bounds.width - 12) / 8).rounded(.down) * 8
        if width != textWidth {
            textWidth = width
            fitName(in: width)
        }
        // A label keeps a little room of its own on each side.
        nameField.frame = NSRect(
            x: ((bounds.width - width) / 2).rounded() - 4, y: nameTop, width: width + 8, height: textSize.height)
        pill.isHidden = false
        pill.frame = NSRect(
            x: ((bounds.width - textSize.width) / 2).rounded() - 5, y: nameTop - 1,
            width: textSize.width + 10, height: textSize.height + 2)
    }

    /// Two lines, and if that is not enough, the start and the end of the name:
    /// the end is where dates, numbers and extensions are.
    private func fitName(in width: CGFloat) {
        func measure(_ string: String) -> (NSAttributedString, NSSize, fits: Bool) {
            let look = Style.look
            let text = NSMutableAttributedString(attributedString: Style.fileName(
                string, font: isFolder ? look.gridFolderFont : look.gridFont, alignment: .center, dimsExtension: dimsExtension))
            if !tags.isEmpty {
                let dots = NSTextAttachment()
                dots.image = TagDotsView.image(of: tags)
                let style = text.attributes(at: 0, effectiveRange: nil)
                text.insert(NSAttributedString(string: "\u{2009}", attributes: style), at: 0)
                text.insert(NSAttributedString(attachment: dots), at: 0)
                text.addAttributes(style, range: NSRange(location: 0, length: 1))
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
        showName()
    }

    private func showName() {
        guard !nameField.isCurrentlyEditing else { return }
        guard state == .selected || state == .dropTarget else { return nameField.show(name, as: text) }
        let bright = NSMutableAttributedString(attributedString: text)
        bright.addAttribute(
            .foregroundColor, value: Style.look.selectionInk,
            range: NSRange(location: 0, length: bright.length))
        nameField.show(name, as: bright)
    }

    // MARK: Colors

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        let look = Style.look
        let accent = look.accent
        var (back, label): (NSColor, NSColor) = switch state {
        case .plain: (isHovered ? Style.hover : look.card ?? .clear, .clear)
        case .selected: (accent.withAlphaComponent(0.18), look.selection)
        case .selectedElsewhere: (Style.pressed, look.selectionIdle)
        case .dropTarget: (accent.withAlphaComponent(0.35), look.selection)
        }
        var ring: (width: CGFloat, color: NSColor) = (look.card == nil ? 0 : 1, look.line)
        switch look.theme.grid.mark {
        case .plateAndLabel: break
        case .cell:
            if state != .plain { (back, label) = (label, .clear) }
            if state == .selected || state == .dropTarget { ring = (ring.width, look.selectionMark) }
        case .ring(let width):
            if state != .plain { back = look.card ?? .clear }
            if state == .selected || state == .dropTarget { ring = (width, look.selectionMark) }
            if state == .selectedElsewhere { ring = (width, look.selectionIdle) }
        }
        plate.borderWidth = ring.width
        plate.borderColor = ring.color.cgColor
        plate.backgroundColor = back.cgColor
        pill.backgroundColor = label.cgColor
        picture.updateEdge()
    }
}

/// A picture that is only ever scaled by its layer, never drawn again, as its
/// icon grows and shrinks.
private final class PictureView: NSView {
    private let content = StillLayer()

    var image: NSImage? { didSet { if image !== oldValue { drawnSide = 0 } } }
    var isPage = false {
        didSet {
            guard isPage != oldValue else { return }
            content.cornerRadius = isPage ? 3 : 0
            content.masksToBounds = isPage
            content.borderWidth = isPage ? 0.5 : 0
        }
    }
    /// White paper on a white window needs one to be seen at all.
    var castsShadow = false {
        didSet { if castsShadow != oldValue { layer?.shadowOpacity = castsShadow ? 0.28 : 0 } }
    }
    /// The size the picture was last made sharp for.
    private var drawnSide: CGFloat = 0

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
        frame = NSRect(x: (box.midX - size.width / 2).rounded(), y: box.maxY - size.height, width: size.width, height: size.height)
        content.frame = bounds
        // Without a path the shadow follows the shape, which costs more; few need it.
        layer?.shadowPath = isPage ? CGPath(rect: bounds, transform: nil) : nil
        // Icons hold every size; pick again only once this one looks soft.
        if box.width > drawnSide {
            drawnSide = box.width * 1.25
            content.contents = Motion.picture(image, side: drawnSide, scale: parent.window?.backingScaleFactor ?? 2)
        }
    }

    func updateEdge() { content.borderColor = NSColor.labelColor.withAlphaComponent(0.18).cgColor }
}
