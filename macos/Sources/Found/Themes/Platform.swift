import AppKit

extension Theme {
    /// Vitreous enamel, as on a station: bottle green plates with a keyline,
    /// signal yellow for what matters, white sheets for what is to be read.
    static let platform = Theme(
        id: "platform", name: "Platform",
        idea: "Enamel station signs: big plain names, and the way there along the top.",
        light: Colors(
            window: 0xFFDB6B, sidebar: 0x0C6144, list: 0xFFFFFF, bar: 0xFFFFFF,
            ink: 0x10231B, inkSoft: 0x4B584F, inkFaint: 0x7F8C84, line: Shade(0x0C4A34, 0.28), accent: 0x0C6B4A,
            selection: 0x0C6144, selectionInk: 0xFFFFFF, selectionInkSoft: 0xD3E8DC, selectionMark: 0xFFC72C,
            selectionIdle: 0xDCE8E0, hover: Shade(0x0C6144, 0.11),
            sidebarInk: 0xFFFFFF, sidebarInkSoft: 0xBFE0CF, sidebarIcon: 0xFFFFFF,
            sidebarSelection: 0x07412D, sidebarSelectionInk: 0xFFFFFF, folder: 0x14855E),
        dark: Colors(
            window: 0x083D2A, sidebar: 0x0A533A, list: 0x0F1412, bar: 0x0F1412,
            ink: 0xF1F3EC, inkSoft: 0xA6B3AB, inkFaint: 0x74837A, line: Shade(0xCFE8DA, 0.18), accent: 0x52D3A0,
            selection: 0x14704D, selectionInk: 0xFFFFFF, selectionInkSoft: 0xD6EDE1, selectionMark: 0xFFC72C,
            selectionIdle: 0x25302B, hover: Shade(0xD8F0E4, 0.09),
            sidebarInk: 0xFFFFFF, sidebarInkSoft: 0xB4D6C5, sidebarIcon: 0xFFC72C,
            sidebarSelection: 0x072E20, sidebarSelectionInk: 0xFFFFFF, folder: 0x22986C),
        type: Typeface(
            family: .named("DIN Alternate"), details: .system, adjust: 0,
            nameSize: 14, nameWeight: .bold, detailSize: 12),
        window: Window(margin: 10, corner: 8),
        sidebar: Sidebar(
            icons: .tile(corner: 5), iconSize: 16, iconWeight: .semibold, rowHeight: 31, size: 14, weight: .bold,
            headerSize: 12, headerWeight: .bold, mark: .outline(inset: 8, corner: 7, width: 2)),
        list: List(rowHeight: 28, gap: 2, iconSize: 20, mark: .outline(inset: 6, corner: 6, width: 2)),
        grid: Grid(
            mark: .plateAndLabel, nameSize: 14, padding: 44, narrowest: 128, rowGap: 8, margin: 14, corner: 8, labelCorner: 4),
        bar: Bar(
            edge: .top, height: 32, margin: 10, corner: 8, hasLine: false, size: 11.5, hasPlates: true, stepCorner: 4),
        folders: .drawn(enamelFolder),
        motion: Pace(quick: 0.1, standard: 0.18, curve: (0.2, 0.9, 0.3, 1), travel: 48))

    private static func enamelFolder(in square: CGRect, _ colors: Colors) {
        let u = square.width / 100
        func box(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat) -> CGRect {
            CGRect(x: square.minX + x * u, y: square.minY + y * u, width: width * u, height: height * u)
        }
        func plate(_ rect: CGRect, _ corner: CGFloat) -> NSBezierPath {
            NSBezierPath(roundedRect: rect, xRadius: corner * u, yRadius: corner * u)
        }
        let green = (colors.folder ?? colors.accent).color
        let yellow = (colors.selectionMark ?? colors.accent).color

        // The plate behind, with the tab.
        yellow.setFill()
        plate(box(5, 60, 38, 26), 6).fill()
        plate(box(5, 50, 90, 28), 6).fill()

        // The plate in front, a little brighter where the light falls on it.
        let front = plate(box(5, 13, 90, 57), 6)
        NSGradient(
            starting: green.blended(withFraction: 0.1, of: .black) ?? green,
            ending: green.blended(withFraction: 0.08, of: .white) ?? green)?.draw(in: front, angle: 90)

        // The line runs from one folder to the next, with a tick for every
        // station and a ring for the one you are at. Ticks need some room.
        let isSmall = square.width < 70
        let (line, middle): (CGFloat, CGFloat) = isSmall ? (8, 34) : (6, 33)
        yellow.setFill()
        box(5, middle - line / 2, 90, line).fill()
        if !isSmall {
            for x in [20, 42, 86] as [CGFloat] { box(x - 2.5, middle, 5, 10).fill() }
        }
        NSBezierPath(ovalIn: box(64 - 9.5, middle - 9.5, 19, 19)).fill()
        NSColor.white.setFill()
        NSBezierPath(ovalIn: box(64 - 5.5, middle - 5.5, 11, 11)).fill()
    }
}
