import AppKit

extension Theme {
    static let twilight = Theme(
        id: "twilight", name: "Twilight",
        idea: "The last light of the day lingers along the horizon.",
        light: Colors(
            window: 0x9CE4EE, windowEnd: 0xFFCD9B, windowMiddle: 0xFFF0F1,
            sidebar: 0xD8ECEB, list: Shade(0xFFFAEF, 0.16),
            ink: 0x102F3B, inkSoft: 0x304B55, inkFaint: 0x47666B,
            line: Shade(0x123644, 0.19), accent: 0x005C66,
            selection: 0x092F40, selectionInk: 0xFFFAEF, selectionInkSoft: 0xCBEAE8,
            selectionMark: 0xFD9952, selectionIdle: Shade(0x124955, 0.16),
            hover: Shade(0x124955, 0.07),
            sidebarIcon: 0x20626A),
        dark: Colors(
            window: 0x003542, windowEnd: 0x762F19, windowMiddle: 0x3B322E,
            sidebar: 0x082933, list: Shade(0x081F28, 0.12),
            ink: 0xFFF4DF, inkSoft: 0xDFD3C1, inkFaint: 0xC0B4A6,
            line: Shade(0xFFE4C5, 0.2), accent: 0xFFBB7D,
            selection: 0xFFD39A, selectionInk: 0x112B33, selectionInkSoft: 0x39403F,
            selectionMark: 0xFA8749, selectionIdle: Shade(0xFFE3BB, 0.13),
            hover: Shade(0xFFE3BB, 0.07),
            sidebarIcon: 0x8FCECC),
        type: Typeface(
            family: .named("Avenir Next"), details: .system,
            nameSize: 14, folderWeight: .medium),
        window: Window(hasCompactToolbar: true),
        sidebar: Sidebar(
            icons: .filled, iconSize: 13, rowHeight: 29, weight: .medium,
            mark: .underline(inset: 8, width: 2)),
        list: List(gap: 1, mark: .underline(inset: 6, width: 2)),
        grid: Grid(
            mark: .plateAndLabel, nameSize: 13, padding: 38, narrowest: 116,
            rowGap: 12, margin: 14, corner: 6, labelCorner: 3),
        bar: Bar(edge: .top, height: 34, size: 12),
        folders: .drawn(drawTwilightFolder),
        motion: Pace(quick: 0.13, standard: 0.26, curve: (0.22, 0.75, 0.27, 1), travel: 22))

    /// The straight lip of the pocket echoes the horizon.
    private static func drawTwilightFolder(_ square: CGRect, _ colors: Colors) {
        let night = colors.window.brightness < 0.5
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        let scale = square.width / 100
        NSGraphicsContext.current?.cgContext.scaleBy(x: scale, y: scale)

        let tab: Shade = night ? 0x36717F : 0x245568
        let pocket: Shade = night ? 0x72A9B2 : 0x448292
        let back = NSBezierPath()
        back.move(to: NSPoint(x: 4, y: 31))
        back.line(to: NSPoint(x: 4, y: 79))
        back.curve(to: NSPoint(x: 13, y: 88), controlPoint1: NSPoint(x: 4, y: 85), controlPoint2: NSPoint(x: 7, y: 88))
        back.line(to: NSPoint(x: 31, y: 88))
        back.curve(to: NSPoint(x: 50, y: 79), controlPoint1: NSPoint(x: 39, y: 88), controlPoint2: NSPoint(x: 42, y: 79))
        back.line(to: NSPoint(x: 87, y: 79))
        back.curve(to: NSPoint(x: 96, y: 70), controlPoint1: NSPoint(x: 93, y: 79), controlPoint2: NSPoint(x: 96, y: 76))
        back.line(to: NSPoint(x: 96, y: 31))
        back.close()
        tab.color.setFill()
        back.fill()

        pocket.color.setFill()
        NSBezierPath(roundedRect: NSRect(x: 3, y: 12, width: 94, height: 55), xRadius: 8, yRadius: 8).fill()
    }
}
