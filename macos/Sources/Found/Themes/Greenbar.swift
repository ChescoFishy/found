import AppKit

extension Theme {
    /// Continuous computer paper: a pale green band on every other line, narrow
    /// type so that a line holds everything, and nothing between the lines.
    /// What is chosen is marked the way people mark a printout, with a highlighter.
    static let greenbar = Theme(
        id: "greenbar", name: "Greenbar",
        idea: "Continuous computer paper, tightly printed, and a highlighter to mark it with.",
        light: Colors(
            window: 0xF3F8F2, sidebar: 0xDCECDD, list: 0xFCFEFB, bar: 0xDCECDD, stripe: 0xDDEFDE, card: 0xE2F1E3,
            ink: 0x15231B, inkSoft: 0x44584B, inkFaint: 0x7E9786, line: 0xCDE2D1, accent: 0x1B7446,
            selection: 0xFFE544, selectionInk: 0x15231B, selectionInkSoft: 0x4B4A1C, selectionMark: 0x15231B,
            selectionIdle: 0xEFEAAE, hover: Shade(0x1B7446, 0.11),
            sidebarSelection: 0xB5D6BD, sidebarSelectionInk: 0x15231B, folder: 0x3F9464),
        dark: Colors(
            window: 0x141C18, sidebar: 0x1E2C25, list: 0x151D19, bar: 0x1E2C25, stripe: 0x203229, card: 0x1F3027,
            ink: 0xDFEBE2, inkSoft: 0xA6BAAC, inkFaint: 0x6A8274, line: 0x2B3E34, accent: 0x74CB9B,
            selection: 0xD6C552, selectionInk: 0x14180C, selectionInkSoft: 0x46421A, selectionMark: 0xFFF3A6,
            selectionIdle: 0x44452A, hover: Shade(0x8FE0B2, 0.10),
            sidebarSelection: 0x35503F, sidebarSelectionInk: 0xF2F8F3, folder: 0x4E9E71),
        // Narrow, but with digits of one width and a tail on the l. It runs
        // small, hence one point more everywhere.
        type: Typeface(family: .named("PT Sans Narrow"), adjust: 1, folderWeight: .bold),
        window: Window(hasCompactToolbar: true),
        sidebar: Sidebar(
            iconSize: 12.5, iconWeight: .medium, rowHeight: 20, headerWeight: .bold, mark: .edge(width: 4)),
        list: List(rowHeight: 19, iconSize: 16, mark: .edge(width: 4)),
        // Cells as close as a grid allows, so that a row of them is a band too.
        grid: Grid(mark: .cell, padding: 30, narrowest: 92, rowGap: 10, margin: 4, corner: 0, labelCorner: 0),
        bar: Bar(height: 24, step: .slash, stepCorner: 0),
        folders: .drawn(paintBinder),
        motion: Pace(quick: 0.08, standard: 0.14, curve: (0.3, 0.9, 0.4, 1), travel: 12))

    /// A pressboard binder with a printout in it, bands and all, down to the
    /// holes that a printer pulls its paper by.
    private static func paintBinder(_ square: CGRect, _ colors: Colors) {
        let s = square.width
        /// On whole pixels, so that edges stay crisp in a list.
        func box(_ x0: CGFloat, _ y0: CGFloat, _ x1: CGFloat, _ y1: CGFloat) -> CGRect {
            let (a, b, c, d) = ((x0 * s).rounded(), (y0 * s).rounded(), (x1 * s).rounded(), (y1 * s).rounded())
            return CGRect(x: square.minX + a, y: square.minY + b, width: c - a, height: d - b)
        }
        let cover = (colors.folder ?? colors.accent).color
        func lighter(_ amount: CGFloat) -> NSColor { cover.blended(withFraction: amount, of: .white) ?? cover }
        func darker(_ amount: CGFloat) -> NSColor { cover.blended(withFraction: amount, of: .black) ?? cover }
        let isLarge = s >= 100
        // White paper would outshine everything else in the dark.
        let isNight = colors.list.brightness < 0.5
        let paper: NSColor = isNight ? Shade(0xCFDDD2).color : Shade(0xFCFEFB).color
        let board = darker(isNight ? 0.30 : 0.40)
        let round = s * 0.028

        // The back, with a tab.
        let back = box(0.055, 0.13, 0.945, 0.80), tab = box(0.055, 0.60, 0.44, 0.88)
        board.setFill()
        NSBezierPath(roundedRect: back, xRadius: round, yRadius: round).fill()
        let shape = NSBezierPath()
        shape.move(to: CGPoint(x: tab.minX, y: tab.minY))
        shape.appendArc(from: CGPoint(x: tab.minX, y: tab.maxY), to: CGPoint(x: tab.midX, y: tab.maxY), radius: round)
        shape.appendArc(
            from: CGPoint(x: tab.maxX - s * 0.065, y: tab.maxY), to: CGPoint(x: tab.maxX, y: back.maxY), radius: round)
        shape.line(to: CGPoint(x: tab.maxX, y: back.maxY))
        shape.line(to: CGPoint(x: tab.maxX, y: tab.minY))
        shape.fill()

        // The printout.
        let front = box(0.055, 0.13, 0.945, 0.61), page = box(0.105, 0.40, 0.895, 0.765)
        paper.setFill()
        page.fill()
        let seen = CGRect(x: page.minX, y: front.maxY, width: page.width, height: page.maxY - front.maxY)
        if isLarge {
            let line = seen.height / 4
            (cover.blended(withFraction: 0.68, of: paper) ?? paper).setFill()
            for band in [0, 2] {
                let low = (line * CGFloat(band)).rounded(), high = (line * CGFloat(band + 1)).rounded()
                CGRect(x: seen.minX, y: seen.minY + low, width: seen.width, height: high - low).fill()
            }
            board.setFill()
            let hole = s * 0.017
            for row in 0..<4 {
                for x in [seen.minX + s * 0.026, seen.maxX - s * 0.026] {
                    let y = seen.minY + line * (CGFloat(row) + 0.5)
                    NSBezierPath(ovalIn: CGRect(x: x - hole / 2, y: y - hole / 2, width: hole, height: hole)).fill()
                }
            }
        }

        // The cover.
        NSGraphicsContext.saveGraphicsState()
        NSBezierPath(roundedRect: front, xRadius: round, yRadius: round).addClip()
        cover.setFill()
        front.fill()
        if isLarge {
            lighter(0.07).setFill()
            for band in [1, 3] {
                let low = (front.height * CGFloat(band) / 5).rounded(), high = (front.height * CGFloat(band + 1) / 5).rounded()
                CGRect(x: front.minX, y: front.minY + low, width: front.width, height: high - low).fill()
            }
        }
        let edge = max(1, (s * 0.012).rounded())
        lighter(0.38).setFill()
        CGRect(x: front.minX, y: front.maxY - edge, width: front.width, height: edge).fill()
        NSGraphicsContext.restoreGraphicsState()
    }
}
