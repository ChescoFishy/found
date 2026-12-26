import AppKit

/// A file name that can be edited in place.
final class NameField: NSTextField, NSTextFieldDelegate {
    private var original = NSAttributedString()
    private var finish: ((String?) -> Void)?
    private var fullName = ""
    /// Told when editing starts and ends, for cells that make room for it.
    var onEditing: (() -> Void)?

    convenience init() {
        self.init(labelWithString: "")
        lineBreakMode = .byTruncatingMiddle
        cell?.usesSingleLineMode = true
        // The whole name appears in place when there was no room for it.
        allowsExpansionToolTips = true
        delegate = self
    }

    var isCurrentlyEditing: Bool { finish != nil }

    /// Show a name that is not being edited right now.
    func show(_ name: String, of item: FileItem) {
        guard !isCurrentlyEditing else { return }
        show(name, as: Style.fileName(name, font: font!, alignment: .left, dimsExtension: item.showsExtension))
    }

    /// The same, for a cell that lays the name out itself and may shorten it.
    func show(_ name: String, as text: NSAttributedString) {
        fullName = name
        attributedStringValue = text
    }

    /// VoiceOver reads all of the name, however much of it fits.
    override func accessibilityValue() -> String? {
        isCurrentlyEditing ? super.accessibilityValue() : fullName
    }

    /// Calls `finish` with the new name, or nil if it was cancelled.
    func edit(name: String, finish: @escaping (String?) -> Void) {
        original = attributedStringValue
        self.finish = finish
        stringValue = name
        isEditable = true
        isSelectable = true
        drawsBackground = true
        backgroundColor = .textBackgroundColor
        textColor = .textColor
        onEditing?()
        window?.makeFirstResponder(self)
        // Typing should replace the name but keep the extension.
        let stem = (name as NSString).deletingPathExtension
        currentEditor()?.selectedRange = NSRange(location: 0, length: (stem as NSString).length)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(cancelOperation(_:)) else { return false }
        end(nil)
        return true
    }

    func controlTextDidEndEditing(_ notification: Notification) { end(stringValue) }

    private func end(_ name: String?) {
        guard let finish else { return }
        self.finish = nil
        abortEditing()
        isEditable = false
        isSelectable = false
        drawsBackground = false
        attributedStringValue = original
        onEditing?()
        finish(name)
    }
}

/// Icon, name, Finder tag dots and optional chevron, used in list rows and columns.
/// Draws text, tag dots and chevron directly instead of embedding NSTextField,
/// NSStackView or NSImageView in every row; a NameField is created lazily only
/// while the user renames a row in place.
final class FileCell: NSTableCellView, FileFace, InkFollower {
    static let identifier = NSUserInterfaceItemIdentifier("FileCell")
    private static let spacing: CGFloat = 7

    private let icon = IconLayerView()
    private let showsChevron: Bool
    private var editor: NameField?
    private var currentPath = ""
    private weak var currentItem: FileItem?
    private var displayName = ""
    private var dimsExtension = false
    private var isFolder = false
    private var isFaded = false
    private var tagColors: [NSColor] = []
    /// The look this cell was last shown in.
    private var styled = 0
    private var iconSize: CGFloat { Style.look.theme.list.iconSize }
    private var type: RowType { Style.look.rowType }

    init(showsChevron: Bool) {
        self.showsChevron = showsChevron
        super.init(frame: .zero)
        identifier = FileCell.identifier
        addSubview(icon)
        NotificationCenter.default.addObserver(
            self, selector: #selector(tagsDidChange(_:)), name: FinderTags.didChange, object: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    deinit {
        NotificationCenter.default.removeObserver(self)
    }

    var isChosen = false { didSet { if isChosen != oldValue { needsDisplay = true } } }
    /// Whether the name is drawn in the selection's ink.
    private var isInked: Bool { Style.look.isSystem ? backgroundStyle == .emphasized : isChosen }

    /// Created on demand only when the user starts renaming this row.
    var nameField: NameField {
        if let editor {
            editor.font = Style.look.nameFont
            return editor
        }
        let field = NameField()
        field.font = Style.look.nameFont
        field.isHidden = true
        field.onEditing = { [weak self] in
            guard let self else { return }
            let editing = self.editor?.isCurrentlyEditing == true
            self.editor?.isHidden = !editing
            self.needsDisplay = true
        }
        addSubview(field)
        editor = field
        textField = field
        layoutEditor()
        return field
    }

    override var backgroundStyle: NSView.BackgroundStyle {
        didSet {
            if backgroundStyle != oldValue { needsDisplay = true }
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        // A theme's folders are painted for light and for dark.
        if Style.look.folder != nil, let item = currentItem { applyIcon(for: item) }
        needsDisplay = true
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        if let item = currentItem { applyIcon(for: item) }
        needsDisplay = true
    }

    override func layout() {
        super.layout()
        icon.frame = NSRect(
            x: 2, y: ((bounds.height - iconSize) / 2).rounded(), width: iconSize, height: iconSize)
        if editor != nil { layoutEditor() }
    }

    private func trailingEdgeForName() -> CGFloat {
        var right = bounds.width - 4
        if showsChevron {
            right -= ceil(RowType.chevronSize.width) + FileCell.spacing
        }
        if !tagColors.isEmpty {
            let dotWidth = ceil(8 + CGFloat(tagColors.count - 1) * 6 + 2)
            right -= dotWidth + FileCell.spacing
        }
        return right
    }

    private func layoutEditor() {
        guard let editor else { return }
        let nameX = 2 + iconSize + FileCell.spacing
        let right = trailingEdgeForName()
        let h = type.fieldHeight
        editor.frame = NSRect(
            x: nameX, y: ((bounds.height - h) / 2).rounded(),
            width: max(0, right - nameX), height: h)
    }

    override func draw(_ dirtyRect: NSRect) {
        let height = bounds.height
        let type = self.type
        var right = bounds.width - 4

        if showsChevron {
            let cw = ceil(RowType.chevronSize.width)
            let ch = ceil(RowType.chevronSize.height)
            if isFolder, let ctx = NSGraphicsContext.current?.cgContext,
               let cg = type.chevron(isChosen: isInked, in: self) {
                let rect = CGRect(x: right - cw, y: ((height - ch) / 2).rounded(), width: cw, height: ch)
                ctx.draw(cg, in: rect)
            }
            right -= cw + FileCell.spacing
        }

        if !tagColors.isEmpty {
            let dotSize: CGFloat = 8
            let step: CGFloat = 6
            let totalWidth = ceil(dotSize + CGFloat(tagColors.count - 1) * step + 2)
            let startX = right - totalWidth + 1
            let y = ((height - dotSize) / 2).rounded()
            for (i, color) in tagColors.enumerated() {
                let path = NSBezierPath(ovalIn: NSRect(x: startX + CGFloat(i) * step, y: y, width: dotSize, height: dotSize))
                color.setFill()
                path.fill()
                Style.look.list.setStroke()
                path.lineWidth = 0.75
                path.stroke()
            }
            right -= totalWidth + FileCell.spacing
        }

        guard editor?.isCurrentlyEditing != true, !displayName.isEmpty else { return }
        let textX = 2 + iconSize + FileCell.spacing + 2
        let textW = max(0, right - textX - 2)
        guard textW > 0 else { return }

        let (baseAttrs, extColor) = type.name(isFolder: isFolder, isChosen: isInked, isFaded: isFaded)
        let extLength = dimsExtension ? displayName.fileExtension.utf16.count : 0
        let totalLength = (displayName as NSString).length
        let textRect = NSRect(
            x: textX, y: ((height - type.nameHeight) / 2).rounded(),
            width: textW, height: type.nameHeight)

        if extLength > 0 && extLength + 1 < totalLength {
            let attributed = NSMutableAttributedString(string: displayName, attributes: baseAttrs)
            attributed.addAttribute(
                .foregroundColor, value: extColor,
                range: NSRange(location: totalLength - extLength - 1, length: extLength + 1))
            attributed.draw(with: textRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        } else {
            (displayName as NSString).draw(
                with: textRect,
                options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine],
                attributes: baseAttrs)
        }
    }

    func show(_ item: FileItem) {
        if styled != Style.look.version {
            styled = Style.look.version
            needsLayout = true
            needsDisplay = true
        }
        let path = item.path
        let nextName = item.displayName
        let nextDims = item.showsExtension
        let nextFolder = item.isFolder
        let nextFaded = item.isFaded
        let textChanged = nextName != displayName || nextDims != dimsExtension
            || nextFolder != isFolder || nextFaded != isFaded

        currentPath = path
        currentItem = item
        displayName = nextName
        dimsExtension = nextDims
        isFolder = nextFolder
        isFaded = nextFaded
        applyIcon(for: item)
        let iconAlpha: CGFloat = nextFaded ? Style.faded : 1
        if icon.alphaValue != iconAlpha { icon.alphaValue = iconAlpha }
        if textChanged { needsDisplay = true }

        if let readyTags = FinderTags.shared.cached(for: item) {
            applyTags(readyTags)
        } else {
            applyTags([])
            FinderTags.shared.load(for: item) { [weak self] tags in
                guard let self, self.currentPath == path else { return }
                self.applyTags(tags)
            }
        }

        if !item.displayNameResolved {
            MetadataCache.shared.loadDisplayName(for: item) { [weak self] localized in
                guard let self, self.currentPath == path else { return }
                if self.displayName != localized {
                    self.displayName = localized
                    self.needsDisplay = true
                }
            }
        }
    }

    private func applyIcon(for item: FileItem) {
        let path = item.path
        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2
        let isDark = Look.isDark(effectiveAppearance)
        if let ready = MetadataCache.shared.cachedSmallCGImage(for: item, scale: scale, isDark: isDark) {
            icon.setImage(ready, scale: scale)
        } else {
            icon.setImage(MetadataCache.shared.smallPlaceholderCGImage(for: item.entry, scale: scale, isDark: isDark), scale: scale)
            MetadataCache.shared.loadSmallIcon(for: item, scale: scale, isDark: isDark) { [weak self] cg in
                guard let self, self.currentPath == path else { return }
                self.icon.setImage(cg, scale: scale)
            }
        }
    }

    private func applyTags(_ tags: [FinderTag]) {
        let next = TagDotsView.colors(of: tags)
        if next != tagColors {
            tagColors = next
            if editor != nil { layoutEditor() }
            needsDisplay = true
        }
    }

    var iconView: NSView { icon }
    var iconImage: NSImage? {
        guard let item = currentItem else { return nil }
        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2
        return MetadataCache.shared.smallNSImage(for: item, scale: scale, isDark: Look.isDark(effectiveAppearance))
    }

    func showFading(of item: FileItem) {
        let nextFaded = item.isFaded
        let alpha: CGFloat = nextFaded ? Style.faded : 1
        if icon.alphaValue != alpha { icon.alphaValue = alpha }
        if nextFaded != isFaded {
            isFaded = nextFaded
            needsDisplay = true
        }
    }

    /// The other columns of the list are painted, so VoiceOver finds nothing in
    /// them. It reads them after the name instead. Made only when it asks.
    var details: ((FileItem) -> [String])?

    override func accessibilityLabel() -> String? {
        guard let item = currentItem, let details else { return displayName }
        return ([displayName] + details(item)).joined(separator: ", ")
    }

    override func accessibilityValue() -> Any? {
        editor?.isCurrentlyEditing == true ? nil : displayName
    }

    override var draggingImageComponents: [NSDraggingImageComponent] {
        var components: [NSDraggingImageComponent] = []
        if let image = iconImage {
            let component = NSDraggingImageComponent(key: .icon)
            component.contents = image
            component.frame = icon.frame
            components.append(component)
        }
        if !displayName.isEmpty {
            let right = trailingEdgeForName()
            let textX = 2 + iconSize + FileCell.spacing + 2
            let textW = max(0, right - textX - 2)
            if textW > 0 {
                let rect = NSRect(
                    x: textX, y: ((bounds.height - type.nameHeight) / 2).rounded(),
                    width: textW, height: type.nameHeight)
                let labelImage = NSImage(size: rect.size, flipped: false) { drawRect in
                    Style.fileName(
                        self.displayName, font: self.isFolder ? Style.look.folderFont : Style.look.nameFont, alignment: .left, dimsExtension: self.dimsExtension
                    ).draw(with: drawRect, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
                    return true
                }
                let component = NSDraggingImageComponent(key: .label)
                component.contents = labelImage
                component.frame = rect
                components.append(component)
            }
        }
        return components
    }

    @objc private func tagsDidChange(_ notification: Notification) {
        guard let paths = notification.userInfo?[FinderTags.pathsUserInfoKey] as? Set<String>,
              paths.contains(currentPath), let item = currentItem else { return }
        if let updated = (notification.userInfo?["tags"] as? [String: [FinderTag]])?[currentPath] {
            item.loadedTags = updated
            applyTags(updated)
        } else {
            item.loadedTags = nil
            let path = currentPath
            FinderTags.shared.load(for: item) { [weak self] tags in
                guard let self, self.currentPath == path else { return }
                self.applyTags(tags)
            }
        }
    }
}

/// Lightweight layer-backed icon view: sets a pre-rasterized CGImage directly on a StillLayer,
/// avoiding NSImageView's main-thread IconServices placeholder/updateLayer/dealloc overhead.
private final class IconLayerView: NSView {
    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        setAccessibilityElement(false)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func makeBackingLayer() -> CALayer {
        let layer = StillLayer()
        layer.contentsGravity = .resizeAspect
        return layer
    }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func setImage(_ cgImage: CGImage?, scale: CGFloat) {
        layer?.contentsScale = scale
        layer?.contents = cgImage
    }
}
