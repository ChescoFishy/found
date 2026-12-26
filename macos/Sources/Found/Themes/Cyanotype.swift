import AppKit

extension Theme {
    static let cyanotype = Theme(
        id: "cyanotype", name: "Cyanotype",
        idea: "A drafting table in blue and white, with folders drawn to scale.",
        light: Colors(
            window: 0xE2EFFF, sidebar: 0xD5E8FF, list: 0xFBFDFF, bar: 0xEFF7FF, card: .clear,
            ink: 0x082E61, inkSoft: 0x3D5D83, inkFaint: 0x648BB8, line: 0xD0E3F8, accent: 0x005BCA,
            selection: 0xB7D9FF, selectionInk: 0x002150, selectionInkSoft: 0x123E75,
            selectionMark: 0x005BD2, selectionIdle: 0xDFEDFA, hover: Shade(0x0072EA, 0.07),
            sidebarIcon: 0x115BB1, sidebarSelection: 0xBDD9FB, sidebarSelectionInk: 0x00275B),
        dark: Colors(
            window: 0x09264C, sidebar: 0x072140, list: 0x0A305D, bar: 0x102F53, card: .clear,
            ink: 0xF1FAFF, inkSoft: 0xB3D9FA, inkFaint: 0x79ACDD, line: 0x234975, accent: 0xA8DEFF,
            selection: 0x1C5993, selectionInk: 0xFFFFFF, selectionInkSoft: 0xE0F4FF,
            selectionMark: 0xD4F1FF, selectionIdle: 0x184370, hover: Shade(0x97DBFF, 0.09),
            sidebarIcon: 0x92D2FF, sidebarSelection: 0x194D80, sidebarSelectionInk: 0xFFFFFF),
        type: Typeface(family: .mono, nameSize: 12.5, folderWeight: .semibold, detailSize: 11.5),
        window: Window(hasCompactToolbar: true, margin: 8, isOutlined: true),
        sidebar: Sidebar(
            icons: .outline, iconSize: 14, rowHeight: 27, size: 12, headerSize: 11,
            mark: .outline(inset: 8, corner: 0, width: 1)),
        list: List(rowHeight: 26, hasLines: true, mark: .outline(inset: 2, corner: 0, width: 1)),
        grid: Grid(
            mark: .cell, nameSize: 12, padding: 52, narrowest: 130, rowGap: 8, margin: 12,
            corner: 0, labelCorner: 0),
        bar: Bar(edge: .bottom, height: 30, size: 10, stepCorner: 0),
        folders: .drawn(drawCyanotypeFolder),
        motion: Pace(quick: 0.10, standard: 0.16, travel: 12))

    /// A front elevation on squared paper. Keep just the silhouette and fold in list rows.
    private static func drawCyanotypeFolder(in square: CGRect, colors: Colors) {
        let small = square.width <= 64
        let ink = colors.accent.color
        let scale = square.width / 64

        // Snap the two-pixel strokes of the smallest bitmap to whole pixels.
        func point(_ x: Int, _ y: Int) -> NSPoint {
            let p = NSPoint(x: CGFloat(x) * scale, y: CGFloat(y) * scale)
            return small ? NSPoint(x: p.x.rounded(), y: p.y.rounded()) : p
        }

        let back = NSBezierPath()
        back.move(to: point(4, 10))
        back.line(to: point(4, 55))
        back.line(to: point(24, 55))
        back.line(to: point(30, 49))
        back.line(to: point(60, 49))
        back.line(to: point(60, 10))
        back.close()
        colors.list.color.setFill()
        back.fill()
        ink.withAlphaComponent(0.23).setFill()
        back.fill()

        let origin = point(4, 10)
        let corner = point(60, 44)
        let face = NSRect(x: origin.x, y: origin.y, width: corner.x - origin.x, height: corner.y - origin.y)
        colors.list.color.setFill()
        face.fill()
        if !small {
            let ruling = NSBezierPath()
            for x in stride(from: 8, through: 56, by: 6) {
                ruling.move(to: point(x, 10))
                ruling.line(to: point(x, 44))
            }
            for y in stride(from: 15, through: 39, by: 6) {
                ruling.move(to: point(4, y))
                ruling.line(to: point(60, y))
            }
            ink.withAlphaComponent(0.19).setStroke()
            ruling.lineWidth = 0.5 * scale
            ruling.stroke()
        }

        back.move(to: point(4, 44))
        back.line(to: point(60, 44))
        ink.setStroke()
        back.lineWidth = small ? 2 : 1.4 * scale
        back.stroke()

        // Dimension line, with a short witness line and slash at either end.
        guard !small else { return }
        let dimension = NSBezierPath()
        dimension.move(to: point(0, 4))
        dimension.line(to: point(64, 4))
        for x in [4, 60] {
            dimension.move(to: point(x, 8))
            dimension.line(to: point(x, 0))
            dimension.move(to: point(x - 2, 2))
            dimension.line(to: point(x + 2, 6))
        }
        dimension.lineWidth = 0.55 * scale
        dimension.stroke()
    }
}
