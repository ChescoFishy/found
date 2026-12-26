import AppKit

extension Theme {
    static let twilight = Theme(
        id: "twilight", name: "Twilight",
        idea: "The last light of the day lingers along the horizon.",
        light: Colors(
            window: 0xA4DEDF, windowEnd: 0xFFCD9B,
            sidebar: 0xD8ECEB, list: Shade(0xFFFAEF, 0.16),
            ink: 0x102F3B, inkSoft: 0x304B55, inkFaint: 0x47666B,
            line: Shade(0x123644, 0.19), accent: 0x005C66,
            selection: 0x092F40, selectionInk: 0xFFFAEF, selectionInkSoft: 0xCBEAE8,
            selectionMark: 0xFD9952, selectionIdle: Shade(0x124955, 0.16),
            hover: Shade(0x124955, 0.07),
            sidebarIcon: 0x20626A),
        dark: Colors(
            window: 0x003542, windowEnd: 0x762F19,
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

    /// The pocket cuts across the sun like a horizon.
    private static func drawTwilightFolder(_ square: CGRect, _ colors: Colors) {
        let night = colors.window.brightness < 0.5
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        let scale = square.width / 100
        NSGraphicsContext.current?.cgContext.scaleBy(x: scale, y: scale)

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

        let sky: Shade = night ? 0x32889B : 0x125569
        let glow: Shade = night ? 0xF48864 : 0xF5AE76
        let sunset: Shade = night ? 0xFC542E : 0xFA783D
        NSGraphicsContext.saveGraphicsState()
        back.addClip()
        NSGradient(colorsAndLocations: (sky.color, 0), (glow.color, 0.68), (sunset.color, 1))?.draw(
            from: NSPoint(x: 50, y: 80), to: NSPoint(x: 50, y: 53),
            options: [.drawsBeforeStartingLocation, .drawsAfterEndingLocation])
        Shade(0xFFF3BA).color.setFill()
        NSBezierPath(ovalIn: NSRect(x: 55, y: 40, width: 28, height: 28)).fill()
        NSGraphicsContext.restoreGraphicsState()

        let pocket = NSBezierPath(roundedRect: NSRect(x: 3, y: 12, width: 94, height: 41), xRadius: 7, yRadius: 7)
        let rim: Shade = night ? 0x55B3BA : 0x217E88
        let base: Shade = night ? 0x18536A : 0x09415A
        NSGradient(starting: rim.color, ending: base.color)?.draw(in: pocket, angle: -90)
        Shade(0xFFE6A1).color.setFill()
        NSRect(x: 60, y: 48, width: 18, height: 1.5).fill()
        NSRect(x: 64, y: 44, width: 10, height: 1).fill()
    }
}
