import AppKit

/// Every theme as a small window in its own colors, type and folders. Clicking
/// one puts it on, as View > Theme does.
final class ThemePicker: NSStackView {
    private static let perRow = 4
    private let cards = Theme.all.map(ThemeCard.init)
    private let idea = NSTextField(labelWithString: "")

    init() {
        super.init(frame: .zero)
        orientation = .vertical
        spacing = 14
        let rows = stride(from: 0, to: cards.count, by: ThemePicker.perRow).map {
            Array(cards[$0..<min($0 + ThemePicker.perRow, cards.count)]) as [NSView]
        }
        let grid = NSGridView(views: rows)
        (grid.rowSpacing, grid.columnSpacing) = (12, 10)
        idea.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        idea.textColor = .secondaryLabelColor
        for card in cards {
            card.target = self
            card.action = #selector(pick)
        }
        addArrangedSubview(grid)
        addArrangedSubview(idea)
        setAccessibilityRole(.radioGroup)
        setAccessibilityLabel(L("Theme"))
        showChosen()
        NotificationCenter.default.addObserver(self, selector: #selector(showChosen), name: Style.changed, object: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func pick(_ card: ThemeCard) {
        Style.use(card.theme)
        // Also when it was on already: a click must not switch it off.
        showChosen()
    }

    @objc private func showChosen() {
        for card in cards { card.state = card.theme.id == Style.look.theme.id ? .on : .off }
        idea.stringValue = L(Style.look.theme.idea)
    }
}

private final class ThemeCard: NSButton {
    private static let picture = NSSize(width: 118, height: 82)
    private static let corner: CGFloat = 8
    /// Room around the picture for the ring.
    private static let edge: CGFloat = 4

    let theme: Theme
    private lazy var preview = ThemePreview.image(of: theme, size: ThemeCard.picture)

    init(_ theme: Theme) {
        self.theme = theme
        super.init(frame: .zero)
        title = theme.name
        toolTip = L(theme.idea)
        isBordered = false
        setButtonType(.pushOnPushOff)
        setAccessibilityRole(.radioButton)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var state: NSControl.StateValue { didSet { needsDisplay = true } }

    override var intrinsicContentSize: NSSize {
        NSSize(width: ThemeCard.picture.width + ThemeCard.edge * 2, height: ThemeCard.picture.height + ThemeCard.edge * 2 + 17)
    }

    private var frameOfPicture: NSRect {
        NSRect(origin: NSPoint(x: ThemeCard.edge, y: ThemeCard.edge), size: ThemeCard.picture)
    }

    private func outline(outset: CGFloat) -> NSBezierPath {
        let corner = ThemeCard.corner + outset
        return NSBezierPath(
            roundedRect: frameOfPicture.insetBy(dx: -outset, dy: -outset), xRadius: corner, yRadius: corner)
    }

    override func draw(_ dirtyRect: NSRect) {
        let isChosen = state == .on
        NSGraphicsContext.saveGraphicsState()
        outline(outset: 0).addClip()
        preview.draw(
            in: frameOfPicture, from: .zero, operation: .sourceOver, fraction: isHighlighted ? 0.8 : 1,
            respectFlipped: true, hints: nil)
        NSGraphicsContext.restoreGraphicsState()

        let ring = outline(outset: isChosen ? 2.5 : 0)
        ring.lineWidth = isChosen ? 2.5 : 1
        (isChosen ? NSColor.controlAccentColor : .separatorColor).setStroke()
        ring.stroke()

        let name = NSAttributedString(string: title, attributes: [
            .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize, weight: isChosen ? .semibold : .regular),
            .foregroundColor: NSColor.labelColor,
        ])
        let size = name.size()
        name.draw(at: NSPoint(x: (bounds.width - size.width) / 2, y: bounds.maxY - size.height))
    }

    override var focusRingMaskBounds: NSRect { bounds }
    override func drawFocusRingMask() { outline(outset: 3).fill() }
}

/// A window of a theme in miniature: places, two folders, two rows and the
/// path, drawn at their real size with the theme's own marks and then shrunk.
private enum ThemePreview {
    private static let width: CGFloat = 200

    static func image(of theme: Theme, size: NSSize) -> NSImage {
        // The folders are painted here, at the one size they are needed.
        let look = Look(theme, paintsFolders: false)
        return NSImage(size: size, flipped: true) { rect in
            let scale = rect.width / width
            let shrink = NSAffineTransform()
            shrink.scale(by: scale)
            shrink.concat()
            draw(look, in: NSRect(x: 0, y: 0, width: width, height: rect.height / scale))
            return true
        }
    }

    private static func draw(_ look: Look, in window: NSRect) {
        let theme = look.theme
        if theme.window.isGlass {
            // Something for the glass to be in front of: a shore, out of focus.
            NSGradient(colors: [Shade(0x5FA3AE), 0x9DBCC4, 0xD9C3A5].map(\.color))?.draw(in: window, angle: 50)
        }
        if let end = look.windowEnd {
            let stops = [look.window, look.windowMiddle, end].compactMap { $0 }
            NSGradient(colors: stops)?.draw(in: window, angle: 90)
        } else {
            look.window.setFill()
            window.fill(using: .sourceOver)
        }

        let (side, files) = window.divided(atDistance: 58, from: .minXEdge)
        drawPlaces(look, in: side)

        // Space around things counts for more in a small picture.
        let margin = theme.window.margin * 0.6
        var (strip, sheet) = files.divided(
            atDistance: theme.bar.height * 0.8 + theme.bar.margin * 0.6, from: theme.bar.edge == .top ? .minYEdge : .maxYEdge)
        strip = strip.insetBy(dx: theme.bar.margin * 0.6, dy: theme.bar.margin * 0.3)
        sheet = sheet.insetBy(dx: margin, dy: margin)
        drawFiles(look, in: sheet)
        drawPath(look, in: strip)
        look.line.setFill()
        NSRect(x: side.maxX - 1, y: 0, width: 1, height: window.height).fill(using: .sourceOver)
    }

    private static func drawPlaces(_ look: Look, in side: NSRect) {
        look.sidebar?.setFill()
        if look.sidebar != nil { side.fill(using: .sourceOver) }
        let height: CGFloat = 19
        for index in 0..<5 {
            let row = NSRect(x: side.minX + 5, y: 12 + CGFloat(index) * (height + 2), width: side.width - 10, height: height)
            let isChosen = index == 1
            if isChosen {
                look.sidebarSelection.setFill()
                let corner = min(look.theme.sidebar.mark.corner, height / 2)
                NSBezierPath(roundedRect: row, xRadius: corner, yRadius: corner).fill()
            }
            let ink = isChosen ? look.sidebarSelectionInk : look.sidebarInk
            (isChosen ? ink : look.sidebarIcon ?? look.accent).setFill()
            NSBezierPath(roundedRect: NSRect(x: row.minX + 5, y: row.midY - 4, width: 8, height: 8), xRadius: 2, yRadius: 2).fill()
            ink.withAlphaComponent(0.75).setFill()
            let length = [22, 18, 24, 16, 20][index]
            NSRect(x: row.minX + 17, y: row.midY - 1.5, width: CGFloat(length), height: 3).fill(using: .sourceOver)
        }
    }

    private static func drawFiles(_ look: Look, in sheet: NSRect) {
        let list = look.theme.list
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        NSBezierPath(roundedRect: sheet, xRadius: look.theme.window.corner, yRadius: look.theme.window.corner).addClip()
        look.list.setFill()
        sheet.fill(using: .sourceOver)

        let folder = folder(of: look)
        let step = (sheet.width - 16) / 2
        for index in 0..<2 {
            let cell = NSRect(x: sheet.minX + 8 + step * CGFloat(index), y: sheet.minY + 7, width: step, height: 52).insetBy(dx: 3, dy: 0)
            if let card = look.card {
                card.setFill()
                let corner = min(look.theme.grid.corner, 14)
                NSBezierPath(roundedRect: cell, xRadius: corner, yRadius: corner).fill()
            }
            show(folder, in: NSRect(x: cell.midX - 22, y: cell.midY - 22, width: 44, height: 44))
        }

        for (index, name) in [L("Pictures"), L("Documents")].enumerated() {
            let height = list.rowHeight + list.gap
            let row = NSRect(x: sheet.minX, y: sheet.minY + 63 + CGFloat(index) * height, width: sheet.width, height: height)
            let isChosen = index == 0
            // Half a name says nothing.
            if row.maxY > sheet.maxY + 3 { break }
            if index == 1, let stripe = look.stripe {
                stripe.setFill()
                row.fill(using: .sourceOver)
            }
            if isChosen { list.mark.draw(in: row, gap: list.gap, fill: look.selection, mark: look.selectionMark) }
            let icon = list.iconSize
            show(folder, in: NSRect(x: row.minX + 16, y: row.midY - icon / 2, width: icon, height: icon))
            write(name, in: look.folderFont, isChosen ? look.selectionInk : look.ink, at: row.minX + 22 + icon, middle: row.midY)
        }
    }

    private static func drawPath(_ look: Look, in strip: NSRect) {
        let bar = look.theme.bar
        let shape = NSBezierPath(roundedRect: strip, xRadius: min(bar.corner, strip.height / 2), yRadius: min(bar.corner, strip.height / 2))
        if let fill = look.bar {
            fill.setFill()
            shape.fill()
        }
        if bar.hasLine {
            look.line.setFill()
            NSRect(x: strip.minX, y: bar.edge == .top ? strip.maxY - 1 : strip.minY, width: strip.width, height: 1).fill(using: .sourceOver)
        }
        look.inkSoft.setFill()
        NSRect(x: strip.minX + 14, y: strip.midY - 1.5, width: 22, height: 3).fill(using: .sourceOver)
        if let mark = look.stepMark {
            show(mark, in: NSRect(
                x: strip.minX + 42, y: strip.midY - mark.size.height / 2, width: mark.size.width, height: mark.size.height))
        }
        write(L("Pictures"), in: look.stepFontStrong, look.ink, at: strip.minX + 54, middle: strip.midY)
    }

    private static func write(_ text: String, in font: NSFont, _ ink: NSColor, at x: CGFloat, middle y: CGFloat) {
        let text = NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: ink])
        text.draw(at: NSPoint(x: x, y: y - text.size().height / 2))
    }

    /// Everything here is flipped; pictures are not.
    private static func show(_ picture: NSImage, in rect: NSRect) {
        picture.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: true, hints: nil)
    }

    private static func folder(of look: Look) -> NSImage {
        let system = NSWorkspace.shared.icon(for: .folder)
        guard let light = look.theme.light, let dark = look.theme.dark else { return system }
        switch look.theme.folders {
        case .system: return system
        case .tinted: return FolderArt.tinted(system, light, dark)
        case .drawn(let draw):
            return NSImage(size: NSSize(width: 44, height: 44), flipped: false) { square in
                draw(square, Look.isDark(.currentDrawing()) ? dark : light)
                return true
            }
        }
    }
}
