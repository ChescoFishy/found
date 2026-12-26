import AppKit

extension Theme.RowMark {
    /// How far the filled part stays from the sides.
    fileprivate var inset: CGFloat {
        switch self {
        case .fill(let inset, _), .outline(let inset, _, _), .underline(let inset, _): inset
        case .edge: 0
        }
    }

    fileprivate var corner: CGFloat {
        switch self {
        case .fill(_, let corner), .outline(_, let corner, _): corner
        case .edge, .underline: 0
        }
    }

    /// `joins` says whether the row above and the one below are chosen too:
    /// rows that touch become one shape.
    func draw(
        in bounds: NSRect, gap: CGFloat, fill: NSColor, mark: NSColor?, joins: (above: Bool, below: Bool) = (false, false)
    ) {
        let isLoose = gap > 0
        var shape = bounds.insetBy(dx: inset, dy: gap / 2)
        if !isLoose, corner > 0 {
            NSGraphicsContext.saveGraphicsState()
            bounds.clip()
            // Rows are flipped: above is where y is smaller.
            if joins.above { shape.origin.y -= corner; shape.size.height += corner }
            if joins.below { shape.size.height += corner }
        }
        fill.setFill()
        NSBezierPath(roundedRect: shape, xRadius: corner, yRadius: corner).fill()
        if let mark {
            switch self {
            case .fill: break
            case .edge(let width):
                mark.setFill()
                NSRect(x: shape.minX, y: shape.minY, width: width, height: shape.height).fill()
            case .underline(_, let width):
                mark.setFill()
                NSRect(x: shape.minX, y: shape.maxY - width, width: shape.width, height: width).fill()
            case .outline(_, _, let width):
                mark.setStroke()
                let line = NSBezierPath(
                    roundedRect: shape.insetBy(dx: width / 2, dy: width / 2),
                    xRadius: corner - width / 2, yRadius: corner - width / 2)
                line.lineWidth = width
                line.stroke()
            }
        }
        if !isLoose, corner > 0 { NSGraphicsContext.restoreGraphicsState() }
    }
}

/// A cell whose text changes color when its row is chosen. The system's colors
/// do that by themselves; a theme's have to be told.
protocol InkFollower: NSView {
    var isChosen: Bool { get set }
}

/// A row that draws a theme's marks, or the system's if the theme has none.
class MarkedRowView: NSTableRowView {
    /// Whether text on this row is in the selection's ink.
    var isInked: Bool { isSelected && isEmphasized }
    override var isSelected: Bool { didSet { tellCells() } }
    override var isEmphasized: Bool { didSet { tellCells() } }

    private func tellCells() {
        if !Style.look.isSystem { subviews.forEach(tell) }
    }

    private func tell(_ view: NSView) {
        if let cell = view as? InkFollower {
            cell.isChosen = isInked
        } else if view is NSButton {
            // The triangle of a folder is the system's: white in dark, black in
            // light. On a selection it takes the one that can be seen.
            view.appearance = isInked
                ? NSAppearance(named: Style.look.isSelectionInkBright(in: self) ? .darkAqua : .aqua) : nil
            (view as? NSButton)?.cell?.backgroundStyle = interiorBackgroundStyle
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        tellCells()
    }

    override func didAddSubview(_ view: NSView) {
        super.didAddSubview(view)
        if !Style.look.isSystem { tell(view) }
    }

    override var interiorBackgroundStyle: NSView.BackgroundStyle {
        let look = Style.look
        if look.isSystem { return super.interiorBackgroundStyle }
        return isInked && look.isSelectionInkBright(in: self) ? .emphasized : .normal
    }

    override func drawSelection(in dirtyRect: NSRect) {
        let look = Style.look
        guard !look.isSystem else { return super.drawSelection(in: dirtyRect) }
        look.theme.list.mark.draw(
            in: bounds, gap: look.theme.list.gap, fill: isEmphasized ? look.selection : look.selectionIdle,
            mark: isEmphasized ? look.selectionMark : nil, joins: (isPreviousRowSelected, isNextRowSelected))
    }

    override func drawDraggingDestinationFeedback(in dirtyRect: NSRect) {
        let look = Style.look
        guard !look.isSystem else { return super.drawDraggingDestinationFeedback(in: dirtyRect) }
        look.theme.list.mark.draw(
            in: bounds, gap: look.theme.list.gap, fill: look.accent.withAlphaComponent(0.25), mark: look.accent)
    }
}

/// A place in the sidebar, or a section's title.
final class SidebarRowView: MarkedRowView {
    /// Where you are is marked wherever the keyboard is.
    override var isInked: Bool { isSelected }

    override var interiorBackgroundStyle: NSView.BackgroundStyle { .normal }

    override var isSelected: Bool { didSet { needsDisplay = true } }
    override var isEmphasized: Bool { didSet { needsDisplay = true } }

    override func drawBackground(in dirtyRect: NSRect) {
        guard isSelected else { return }
        let look = Style.look
        let mark = look.theme.sidebar.mark
        mark.draw(in: bounds, gap: 0, fill: look.sidebarSelection, mark: look.selectionMark)
        guard isEmphasized else { return }
        // The keyboard is here: say so with a ring, a heavier one if there is one already.
        var width: CGFloat = 2
        if case .outline(_, _, let own) = mark { width += own }
        Theme.RowMark.outline(inset: mark.inset, corner: mark.corner, width: width)
            .draw(in: bounds, gap: 0, fill: .clear, mark: look.selectionMark)
    }
}

extension NSBox {
    /// A separator in the theme's color.
    func dress() {
        guard !Style.look.isSystem else { return boxType = .separator }
        boxType = .custom
        borderWidth = 0
        fillColor = Style.look.line
    }
}

extension NSTableHeaderCell {
    /// Column titles in the theme's type and ink.
    func dress() {
        let look = Style.look
        let title = stringValue
        guard !look.isSystem else { return stringValue = title }
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = alignment
        paragraph.lineBreakMode = .byTruncatingTail
        attributedStringValue = NSAttributedString(string: title, attributes: [
            .font: look.headerFont, .foregroundColor: look.inkSoft, .paragraphStyle: paragraph,
        ])
    }
}
