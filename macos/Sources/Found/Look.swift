import AppKit

/// A theme worked out into the colors, fonts and pictures that views use, once,
/// so that a row being drawn only has to read them.
final class Look {
    let theme: Theme
    /// Told apart by number, so a cell can see at a glance that it is out of date.
    let version: Int
    /// The system's own colors, drawn by the system.
    let isSystem: Bool

    let window: NSColor, windowMiddle: NSColor?, windowEnd: NSColor?, sidebar: NSColor?, list: NSColor, bar: NSColor?
    let stripe: NSColor?, card: NSColor?
    let ink: NSColor, inkSoft: NSColor, inkFaint: NSColor, line: NSColor, accent: NSColor
    let selection: NSColor, selectionInk: NSColor, selectionInkSoft: NSColor, selectionMark: NSColor
    let selectionIdle: NSColor, hover: NSColor, pressed: NSColor
    /// Behind the text of a floating panel.
    let panel: NSColor
    let sidebarInk: NSColor, sidebarInkSoft: NSColor, sidebarIcon: NSColor?
    let sidebarSelection: NSColor, sidebarSelectionInk: NSColor
    /// What takes the place of the system's folder, if anything does.
    let folder: NSImage?
    let lockedFolder: NSImage?

    let nameFont: NSFont, folderFont: NSFont, gridFont: NSFont, gridFolderFont: NSFont
    let headerFont: NSFont, detailFont: NSFont, barFont: NSFont, stepFont: NSFont, stepFontStrong: NSFont
    let sidebarFont: NSFont, sidebarHeaderFont: NSFont

    let gridLineHeight: CGFloat
    let settle: CAMediaTimingFunction

    private static var versions = 0

    /// Folders take a moment to paint, so whoever has no use for them can say so.
    init(_ theme: Theme, paintsFolders: Bool = true) {
        self.theme = theme
        Look.versions += 1
        version = Look.versions

        let curve = theme.motion.curve
        settle = CAMediaTimingFunction(controlPoints: curve.0, curve.1, curve.2, curve.3)

        let type = theme.type
        func font(_ size: CGFloat, _ weight: NSFont.Weight, details: Bool = false, digits: Bool = false) -> NSFont {
            Look.font(details ? type.details ?? type.family : type.family, size + type.adjust, weight, digits: digits)
        }
        nameFont = font(type.nameSize, type.nameWeight)
        folderFont = font(type.nameSize, type.folderWeight ?? type.nameWeight)
        gridFont = font(theme.grid.nameSize, type.nameWeight)
        gridFolderFont = font(theme.grid.nameSize, type.folderWeight ?? type.nameWeight)
        gridLineHeight = ceil(gridFont.ascender - gridFont.descender + gridFont.leading)
        headerFont = font(type.detailSize - 1, .medium)
        detailFont = font(type.detailSize, .regular, details: true, digits: true)
        barFont = font(theme.bar.size, .regular, details: true, digits: true)
        stepFont = font(theme.bar.size, .regular, details: true)
        stepFontStrong = font(theme.bar.size, .semibold, details: true)
        sidebarFont = font(theme.sidebar.size, theme.sidebar.weight)
        sidebarHeaderFont = font(theme.sidebar.headerSize, theme.sidebar.headerWeight)

        guard let light = theme.light, let dark = theme.dark else {
            isSystem = true
            (window, windowMiddle, windowEnd, sidebar, bar, stripe, card) = (.windowBackgroundColor, nil, nil, nil, nil, nil, nil)
            list = .controlBackgroundColor
            (ink, inkSoft, inkFaint, line) = (.labelColor, .secondaryLabelColor, .tertiaryLabelColor, .separatorColor)
            accent = .controlAccentColor
            (selection, selectionInk) = (.selectedContentBackgroundColor, .alternateSelectedControlTextColor)
            (selectionInkSoft, selectionMark) = (.alternateSelectedControlTextColor, .controlAccentColor)
            selectionIdle = .unemphasizedSelectedContentBackgroundColor
            hover = NSColor.labelColor.withAlphaComponent(0.055)
            pressed = NSColor.labelColor.withAlphaComponent(0.11)
            panel = .clear
            (sidebarInk, sidebarInkSoft, sidebarIcon) = (.labelColor, .secondaryLabelColor, nil)
            (sidebarSelection, sidebarSelectionInk) = (selection, selectionInk)
            (folder, lockedFolder) = (nil, nil)
            return
        }
        isSystem = false

        /// `contrast` takes its place while Increase Contrast is on.
        func color(_ path: KeyPath<Theme.Colors, Shade>, contrast: KeyPath<Theme.Colors, Shade>? = nil) -> NSColor {
            let strong = contrast ?? path
            return Look.color(light[keyPath: path], dark[keyPath: path], light[keyPath: strong], dark[keyPath: strong])
        }
        func optional(_ path: KeyPath<Theme.Colors, Shade?>, or other: KeyPath<Theme.Colors, Shade>) -> NSColor {
            let (a, b) = (light[keyPath: path] ?? light[keyPath: other], dark[keyPath: path] ?? dark[keyPath: other])
            return Look.color(a, b, a, b)
        }
        func has(_ path: KeyPath<Theme.Colors, Shade?>) -> Bool {
            light[keyPath: path] != nil || dark[keyPath: path] != nil
        }
        window = color(\.window)
        panel = Look.color(light.list.over(light.window, 0.85), dark.list.over(dark.window, 0.85))
        windowMiddle = has(\.windowMiddle) ? optional(\.windowMiddle, or: \.window) : nil
        windowEnd = has(\.windowEnd) ? optional(\.windowEnd, or: \.window) : nil
        sidebar = color(\.sidebar)
        list = color(\.list)
        bar = color(\.bar)
        stripe = has(\.stripe) ? Look.color(light.stripe ?? .clear, dark.stripe ?? .clear) : nil
        card = has(\.card) ? Look.color(light.card ?? .clear, dark.card ?? .clear) : nil
        ink = color(\.ink)
        inkSoft = color(\.inkSoft, contrast: \.ink)
        inkFaint = color(\.inkFaint, contrast: \.inkSoft)
        line = color(\.line, contrast: \.inkSoft)
        accent = color(\.accent)
        selection = color(\.selection)
        selectionInk = color(\.selectionInk)
        selectionInkSoft = color(\.selectionInkSoft, contrast: \.selectionInk)
        selectionMark = optional(\.selectionMark, or: \.accent)
        selectionIdle = color(\.selectionIdle)
        hover = color(\.hover)
        // Pressing is hovering, twice.
        pressed = Look.color(light.hover.doubled, dark.hover.doubled)
        sidebarInk = optional(\.sidebarInk, or: \.ink)
        sidebarInkSoft = optional(\.sidebarInkSoft, or: \.inkSoft)
        sidebarIcon = optional(\.sidebarIcon, or: \.accent)
        sidebarSelection = optional(\.sidebarSelection, or: \.selection)
        sidebarSelectionInk = optional(\.sidebarSelectionInk, or: \.selectionInk)
        folder = paintsFolders ? FolderArt.image(for: theme, light, dark, isLocked: false) : nil
        lockedFolder = paintsFolders ? FolderArt.image(for: theme, light, dark, isLocked: true) : nil
    }

    // MARK: Colors

    private static func color(_ light: Shade, _ dark: Shade) -> NSColor { color(light, dark, light, dark) }

    private static func color(_ light: Shade, _ dark: Shade, _ lightStrong: Shade, _ darkStrong: Shade) -> NSColor {
        let all = [light, dark, lightStrong, darkStrong].map(\.color)
        return NSColor(name: nil) { appearance in
            switch appearance.bestMatch(from: appearances) {
            case .darkAqua: all[1]
            case .accessibilityHighContrastAqua: all[2]
            case .accessibilityHighContrastDarkAqua: all[3]
            default: all[0]
            }
        }
    }

    fileprivate static let appearances: [NSAppearance.Name] = [
        .aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua,
    ]

    /// A color of its own for hidden and cut files, right in light and in dark.
    fileprivate static func faded(_ color: NSColor, isSystem: Bool) -> NSColor {
        if isSystem { return color.withAlphaComponent(Style.faded) }
        return NSColor(name: nil) { appearance in
            var faded = color
            appearance.performAsCurrentDrawingAppearance {
                let now = color.usingColorSpace(.sRGB) ?? color
                faded = now.withAlphaComponent(now.alphaComponent * Style.faded)
            }
            return faded
        }
    }

    static func isDark(_ appearance: NSAppearance) -> Bool { appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }

    /// Whether the system should draw its marks (the triangle of an open folder,
    /// say) in white on the selection.
    func isSelectionInkBright(in view: NSView) -> Bool {
        guard let light = theme.light, let dark = theme.dark else { return true }
        return (Look.isDark(view.effectiveAppearance) ? dark : light).selectionInk.brightness > 0.6
    }

    /// Someone else's color on a surface of the theme: as it is where it can be
    /// seen, and otherwise as little nearer to the ink as it takes.
    func legible(_ color: NSColor, on surface: NSColor, toward ink: NSColor, ratio: CGFloat) -> NSColor {
        NSColor(name: nil) { appearance in
            var result = color
            appearance.performAsCurrentDrawingAppearance {
                guard let start = color.usingColorSpace(.sRGB), let end = ink.usingColorSpace(.sRGB),
                      let under = surface.usingColorSpace(.sRGB) else { return }
                result = start
                for step in 1...10 where Look.contrast(result, under) < ratio {
                    result = start.blended(withFraction: CGFloat(step) / 10, of: end) ?? end
                }
            }
            return result
        }
    }

    private static func contrast(_ a: NSColor, _ b: NSColor) -> CGFloat {
        func light(_ color: NSColor) -> CGFloat {
            func linear(_ v: CGFloat) -> CGFloat { v <= 0.03928 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
            return 0.2126 * linear(color.redComponent) + 0.7152 * linear(color.greenComponent) + 0.0722 * linear(color.blueComponent)
        }
        let (x, y) = (light(a), light(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }

    // MARK: Symbols

    /// What stands between two steps of the path.
    private(set) lazy var stepMark: NSImage? = switch theme.bar.step {
    case .chevron:
        NSImage(systemSymbolName: "chevron.right", accessibilityDescription: nil)?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 7.5, weight: .medium)
                .applying(.init(paletteColors: [inkSoft])))
    case .slash:
        NSImage(size: NSSize(width: 6, height: 12), flipped: false) { [inkFaint] rect in
            let line = NSBezierPath()
            line.move(to: NSPoint(x: rect.minX + 1, y: rect.minY + 1))
            line.line(to: NSPoint(x: rect.maxX - 1, y: rect.maxY - 1))
            line.lineWidth = 1
            inkFaint.setStroke()
            line.stroke()
            return true
        }
    }

    /// The picture of a place in the sidebar. Tiles carry their own colors, the
    /// others are tinted by the view that shows them.
    func placeImage(_ name: String, _ size: Style.SidebarSize, _ color: NSColor?) -> NSImage? {
        let style = theme.sidebar
        var key = name + size.rawValue
        if case .tile = style.icons { key += color?.description ?? "" }
        if let ready = placeImages[key] { return ready }
        let points = max(9, (style.iconSize > 0 ? style.iconSize : style.size) + size.step * 1.5)
        func symbol(_ name: String, _ size: CGFloat) -> NSImage? {
            NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: size, weight: style.iconWeight))
        }
        // A symbol picked on a newer macOS may not exist here.
        func filled(_ size: CGFloat) -> NSImage? {
            symbol(name + ".fill", size) ?? symbol(name, size) ?? symbol("folder.fill", size)
        }
        let image: NSImage?
        switch style.icons {
        case .outline: image = symbol(name, points) ?? symbol("folder", points)
        case .filled: image = filled(points)
        case .tile(let corner):
            guard let glyph = filled(points * 0.62) else { return nil }
            let side = points + 5
            let cut = NSImage(size: glyph.size, flipped: false) { [sidebar] rect in
                glyph.draw(in: rect)
                sidebar?.withAlphaComponent(1).setFill()
                rect.fill(using: .sourceAtop)
                return true
            }
            let tile = color.map { legible($0, on: sidebar ?? window, toward: sidebarInk, ratio: 2.5) } ?? sidebarIcon
            image = NSImage(size: NSSize(width: side, height: side), flipped: false) { rect in
                tile?.setFill()
                NSBezierPath(roundedRect: rect, xRadius: corner, yRadius: corner).fill()
                cut.draw(in: NSRect(
                    x: rect.midX - glyph.size.width / 2, y: rect.midY - glyph.size.height / 2,
                    width: glyph.size.width, height: glyph.size.height))
                return true
            }
        }
        placeImages[key] = image
        return image
    }
    private var placeImages: [String: NSImage] = [:]

    // MARK: Type

    /// Any other size, for panels.
    func font(_ size: CGFloat, _ weight: NSFont.Weight = .regular, digits: Bool = false) -> NSFont {
        let key = "\(size) \(weight.rawValue) \(digits)"
        if let ready = fonts[key] { return ready }
        let font = Look.font(
            digits ? theme.type.details ?? theme.type.family : theme.type.family,
            size + theme.type.adjust, weight, digits: digits)
        fonts[key] = font
        return font
    }
    private var fonts: [String: NSFont] = [:]

    // MARK: Sidebar

    /// The theme's own at medium, and a step down or up from there.
    func sidebarFont(_ size: Style.SidebarSize) -> NSFont {
        size == .medium ? sidebarFont : font(max(10, theme.sidebar.size + size.step), theme.sidebar.weight)
    }

    func sidebarRowHeight(_ size: Style.SidebarSize) -> CGFloat {
        let own = theme.sidebar.rowHeight
        guard !isSystem, own > 0 else { return size.rowHeight }
        let font = sidebarFont(size)
        return max(own + size.rowHeight - Style.SidebarSize.medium.rowHeight, ceil(font.ascender - font.descender) + 3)
    }
    private(set) lazy var rowType = RowType(self)

    /// How much more room a name takes than in the system's own type, for a
    /// name of common length. Columns make way for it a little earlier.
    private(set) lazy var extraNameWidth: CGFloat = {
        func width(_ font: NSFont) -> CGFloat {
            ("Holiday photos 2024.jpg" as NSString).size(withAttributes: [.font: font]).width
        }
        return max(0, width(nameFont) - width(.systemFont(ofSize: 13))).rounded()
    }()

    /// Any less, and icons or letters of two rows would touch.
    private(set) lazy var lowestRow = ceil(max(
        theme.list.iconSize, nameFont.ascender - nameFont.descender, folderFont.ascender - folderFont.descender)) + 2

    private static func font(
        _ family: Theme.Typeface.Family, _ size: CGFloat, _ weight: NSFont.Weight, digits: Bool
    ) -> NSFont {
        // Digits of one width, so that columns of numbers line up.
        let system = digits ? NSFont.monospacedDigitSystemFont(ofSize: size, weight: weight) : .systemFont(ofSize: size, weight: weight)
        func design(_ design: NSFontDescriptor.SystemDesign) -> NSFont {
            system.fontDescriptor.withDesign(design).flatMap { NSFont(descriptor: $0, size: size) } ?? system
        }
        switch family {
        case .system: return system
        case .rounded: return design(.rounded)
        case .serif: return design(.serif)
        case .mono: return .monospacedSystemFont(ofSize: size, weight: weight)
        case .width(let width):
            let font = NSFont.systemFont(ofSize: size, weight: weight, width: width)
            guard digits else { return font }
            let even = font.fontDescriptor.addingAttributes([.featureSettings: [[
                NSFontDescriptor.FeatureKey.typeIdentifier: kNumberSpacingType,
                .selectorIdentifier: kMonospacedNumbersSelector,
            ]]])
            return NSFont(descriptor: even, size: size) ?? font
        case .named(let name):
            let traits = [NSFontDescriptor.TraitKey.weight: weight.rawValue]
            let descriptor = NSFontDescriptor(fontAttributes: [.family: name, .traits: traits])
            guard let font = NSFont(descriptor: descriptor, size: size), font.familyName == name else { return system }
            return font
        }
    }
}

/// What a drawn row needs to write with, worked out once per theme.
final class RowType {
    typealias Attributes = [NSAttributedString.Key: Any]

    let nameHeight: CGFloat
    let detailHeight: CGFloat
    /// Of the field that takes the place of the name while it is edited.
    let fieldHeight: CGFloat
    private var names: [(Attributes, NSColor)] = []
    private var details: [Attributes] = []

    init(_ look: Look) {
        func height(_ font: NSFont) -> CGFloat { ceil(font.ascender - font.descender + font.leading) }
        nameHeight = max(height(look.nameFont), height(look.folderFont))
        detailHeight = height(look.detailFont)
        let sample = NSTextField(labelWithString: "Ag")
        sample.font = look.nameFont
        fieldHeight = ceil(sample.intrinsicContentSize.height)

        func paragraph(_ alignment: NSTextAlignment, _ mode: NSLineBreakMode) -> NSParagraphStyle {
            let style = NSMutableParagraphStyle()
            style.alignment = alignment
            style.lineBreakMode = mode
            return style
        }
        let left = paragraph(.left, .byTruncatingMiddle)
        let onSelection = look.isSystem ? look.selectionInk.withAlphaComponent(0.75) : look.selectionInkSoft
        for index in 0..<8 {
            let (isFolder, isChosen, isFaded) = (index & 1 != 0, index & 2 != 0, index & 4 != 0)
            let (ink, soft) = isChosen ? (look.selectionInk, onSelection) : (look.ink, look.inkSoft)
            // The system's colors can be faded as they are.
            let fadedSoft = look.isSystem && isChosen
                ? look.selectionInk.withAlphaComponent(0.75 * Style.faded) : Look.faded(soft, isSystem: look.isSystem)
            names.append(([
                .font: isFolder ? look.folderFont : look.nameFont, .paragraphStyle: left,
                .foregroundColor: isFaded ? Look.faded(ink, isSystem: look.isSystem) : ink,
            ], isFaded ? fadedSoft : soft))
        }
        for index in 0..<4 {
            details.append([
                .font: look.detailFont, .paragraphStyle: paragraph(index & 1 != 0 ? .right : .left, .byTruncatingTail),
                .foregroundColor: index & 2 != 0 ? look.selectionInkSoft : look.inkSoft,
            ])
        }
        chevronInks = (look.inkFaint, onSelection)
    }

    /// The name, and the color its extension steps back to.
    func name(isFolder: Bool, isChosen: Bool, isFaded: Bool) -> (Attributes, NSColor) {
        names[(isFolder ? 1 : 0) + (isChosen ? 2 : 0) + (isFaded ? 4 : 0)]
    }

    func detail(isRight: Bool, isChosen: Bool) -> Attributes { details[(isRight ? 1 : 0) + (isChosen ? 2 : 0)] }

    // MARK: The mark that a folder opens into the next column

    static let chevronSize = chevronImage?.size ?? NSSize(width: 6, height: 11)
    private static let chevronImage = NSImage(systemSymbolName: "chevron.right", accessibilityDescription: nil)?
        .withSymbolConfiguration(.init(pointSize: 9, weight: .semibold))
    private let chevronInks: (plain: NSColor, chosen: NSColor)
    private var chevrons: [String: CGImage] = [:]

    func chevron(isChosen: Bool, in view: NSView) -> CGImage? {
        let scale = max(1, (view.window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2).rounded())
        let appearance = view.effectiveAppearance
        let key = "\(appearance.bestMatch(from: Look.appearances)?.rawValue ?? "") \(isChosen) \(scale)"
        if let ready = chevrons[key] { return ready }
        let (width, height) = (ceil(RowType.chevronSize.width), ceil(RowType.chevronSize.height))
        guard let base = RowType.chevronImage, let context = CGContext(
            data: nil, width: Int(width * scale), height: Int(height * scale), bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        ) else { return nil }
        context.scaleBy(x: scale, y: scale)
        appearance.performAsCurrentDrawingAppearance {
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
            let rect = NSRect(x: 0, y: 0, width: width, height: height)
            base.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1)
            (isChosen ? chevronInks.chosen : chevronInks.plain).setFill()
            rect.fill(using: .sourceIn)
            NSGraphicsContext.restoreGraphicsState()
        }
        guard let image = context.makeImage() else { return nil }
        chevrons[key] = image
        return image
    }
}

extension Theme {
    /// A small picture of the theme, for menus: its sidebar, its files and its selection.
    var swatch: NSImage {
        NSImage(size: NSSize(width: 26, height: 16), flipped: false) { [light, dark] rect in
            let colors = Look.isDark(.currentDrawing()) ? dark : light
            let shape = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 4, yRadius: 4)
            NSGraphicsContext.saveGraphicsState()
            shape.addClip()
            (colors.map { $0.window.color } ?? .windowBackgroundColor).setFill()
            rect.fill()
            (colors.map { $0.list.color } ?? .controlBackgroundColor).setFill()
            rect.fill(using: .sourceOver)
            (colors.map { $0.sidebar.color } ?? .underPageBackgroundColor).setFill()
            NSRect(x: 0, y: 0, width: 9, height: 16).fill(using: .sourceOver)
            (colors.map { $0.selection.color } ?? .selectedContentBackgroundColor).setFill()
            NSRect(x: 9, y: 6, width: 17, height: 5).fill(using: .sourceOver)
            NSGraphicsContext.restoreGraphicsState()
            NSColor.labelColor.withAlphaComponent(0.25).setStroke()
            shape.stroke()
            return true
        }
    }
}

private extension Shade {
    /// This color laid over another, as one color.
    func over(_ below: Shade, _ alpha: CGFloat) -> Shade {
        func mix(_ shift: UInt32) -> UInt32 {
            let (top, bottom) = (CGFloat(rgb >> shift & 255), CGFloat(below.rgb >> shift & 255))
            return UInt32((bottom + (top - bottom) * self.alpha).rounded()) << shift
        }
        return Shade(mix(16) | mix(8) | mix(0), alpha)
    }

    var doubled: Shade { Shade(rgb, alpha < 1 ? min(alpha * 2, 1) : 1) }
}

/// A view that is only a color: flat or fading downwards, with round corners
/// and an outline if the theme asks for them. Drawn by its layer.
final class Surface: NSView {
    var fill: NSColor? { didSet { needsDisplay = true } }
    var fillMiddle: NSColor? { didSet { needsDisplay = true } }
    var fillEnd: NSColor? { didSet { needsDisplay = true } }
    var outline: NSColor? { didSet { needsDisplay = true } }
    var corner: CGFloat = 0 { didSet { needsDisplay = true } }
    private var fade: CAGradientLayer?

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
    }

    required init?(coder: NSCoder) { fatalError() }

    override var wantsUpdateLayer: Bool { true }

    override func updateLayer() {
        guard let layer else { return }
        layer.backgroundColor = fill?.cgColor
        layer.cornerRadius = corner
        layer.cornerCurve = .continuous
        layer.borderWidth = outline == nil ? 0 : 1
        layer.borderColor = outline?.cgColor
        guard let fill, let fillEnd else {
            fade?.removeFromSuperlayer()
            fade = nil
            return
        }
        let fade = fade ?? CAGradientLayer()
        self.fade = fade
        fade.actions = ["bounds": NSNull(), "position": NSNull(), "colors": NSNull()]
        fade.colors = [fillEnd, fillMiddle, fill].compactMap { $0?.cgColor }
        fade.frame = bounds
        if fade.superlayer == nil { layer.insertSublayer(fade, at: 0) }
    }

    override func layout() {
        super.layout()
        fade?.frame = bounds
    }
}
