import AppKit
import SwiftUI

/// A theme worked out into the colors, fonts and pictures that views use, once,
/// so that a row being drawn only has to read them.
final class Look {
    let theme: Theme
    /// Told apart by number, so a cell can see at a glance that it is out of date.
    let version: Int
    /// The system's own colors, drawn by the system.
    let isSystem: Bool

    let window: NSColor, windowEnd: NSColor?, sidebar: NSColor?, list: NSColor, bar: NSColor?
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

    init(_ theme: Theme) {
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
            (window, windowEnd, sidebar, bar, stripe, card) = (.windowBackgroundColor, nil, nil, nil, nil, nil)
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
        folder = FolderArt.image(for: theme, light, dark, isLocked: false)
        lockedFolder = FolderArt.image(for: theme, light, dark, isLocked: true)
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

    private static let appearances: [NSAppearance.Name] = [
        .aqua, .darkAqua, .accessibilityHighContrastAqua, .accessibilityHighContrastDarkAqua,
    ]

    static func isDark(_ appearance: NSAppearance) -> Bool { appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }

    /// Whether the system should draw its marks (the triangle of an open folder,
    /// say) in white on the selection.
    func isSelectionInkBright(in view: NSView) -> Bool {
        guard let light = theme.light, let dark = theme.dark else { return true }
        return (Look.isDark(view.effectiveAppearance) ? dark : light).selectionInk.brightness > 0.6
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
    func placeImage(_ name: String) -> NSImage? {
        if let ready = placeImages[name] { return ready }
        let style = theme.sidebar
        let size = style.iconSize > 0 ? style.iconSize : style.size
        func symbol(_ name: String, _ size: CGFloat) -> NSImage? {
            NSImage(systemSymbolName: name, accessibilityDescription: nil)?
                .withSymbolConfiguration(.init(pointSize: size, weight: style.iconWeight))
        }
        let filled = symbol(name + ".fill", size) ?? symbol(name, size)
        let image: NSImage?
        switch style.icons {
        case .outline: image = symbol(name, size)
        case .filled: image = filled
        case .tile(let corner):
            guard let glyph = symbol(name + ".fill", size * 0.62) ?? symbol(name, size * 0.62) else { return nil }
            let side = size + 5
            let cut = NSImage(size: glyph.size, flipped: false) { [sidebar] rect in
                glyph.draw(in: rect)
                sidebar?.withAlphaComponent(1).setFill()
                rect.fill(using: .sourceAtop)
                return true
            }
            image = NSImage(size: NSSize(width: side, height: side), flipped: false) { [sidebarIcon] rect in
                sidebarIcon?.setFill()
                NSBezierPath(roundedRect: rect, xRadius: corner, yRadius: corner).fill()
                cut.draw(in: NSRect(
                    x: rect.midX - glyph.size.width / 2, y: rect.midY - glyph.size.height / 2,
                    width: glyph.size.width, height: glyph.size.height))
                return true
            }
        }
        placeImages[name] = image
        return image
    }
    private var placeImages: [String: NSImage] = [:]

    // MARK: Type

    func font(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> NSFont {
        Look.font(theme.type.family, size + theme.type.adjust, weight, digits: false)
    }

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
        case .width(let width): return .systemFont(ofSize: size, weight: weight, width: width)
        case .named(let name):
            let traits = [NSFontDescriptor.TraitKey.weight: weight.rawValue]
            let descriptor = NSFontDescriptor(fontAttributes: [.family: name, .traits: traits])
            guard let font = NSFont(descriptor: descriptor, size: size), font.familyName == name else { return system }
            return font
        }
    }

    // MARK: SwiftUI

    var softStyle: AnyShapeStyle { isSystem ? AnyShapeStyle(.secondary) : AnyShapeStyle(Color(nsColor: inkSoft)) }
    var inkStyle: AnyShapeStyle { isSystem ? AnyShapeStyle(.primary) : AnyShapeStyle(Color(nsColor: ink)) }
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
        fade.colors = [fillEnd.cgColor, fill.cgColor]
        fade.frame = bounds
        if fade.superlayer == nil { layer.insertSublayer(fade, at: 0) }
    }

    override func layout() {
        super.layout()
        fade?.frame = bounds
    }
}
