import AppKit

extension Theme {
    /// A photographer's contact sheet. Everything is a true gray, so that the
    /// pictures are the only color, and the one thing that is not gray is the
    /// wax pencil: red on the light table, yellow on the black of the print.
    static let contact = Theme(
        id: "contact", name: "Contact",
        idea: "A contact sheet on a light table; a wax pencil circles the frame you choose.",
        light: Colors(
            window: 0xC6C6C6, sidebar: 0xC6C6C6, list: 0xD6D6D6, bar: .clear,
            ink: 0x161616, inkSoft: 0x4A4A4A, inkFaint: 0x7C7C7C, line: 0xB2B2B2, accent: 0xD02A1A,
            selection: 0xF6F6F6, selectionInk: 0x161616, selectionInkSoft: 0x555555, selectionMark: 0xD02A1A,
            selectionIdle: 0xB9B9B9, hover: Shade(0x000000, 0.05),
            // The sidebar only ever darkens in light mode, so this shows as 0xB0B0B0.
            sidebarIcon: 0x3A3A3A, sidebarSelection: 0xE9E9E9, sidebarSelectionInk: 0x161616,
            folder: 0x949494),
        dark: Colors(
            window: 0x232323, sidebar: 0x232323, list: 0x131313, bar: .clear,
            ink: 0xE8E8E8, inkSoft: 0xA0A0A0, inkFaint: 0x737373, line: 0x363636, accent: 0xF2BE2C,
            selection: 0x353535, selectionInk: 0xFFFFFF, selectionInkSoft: 0xBDBDBD, selectionMark: 0xF2BE2C,
            selectionIdle: 0x343434, hover: Shade(0xFFFFFF, 0.06),
            sidebarIcon: 0xBDBDBD, sidebarSelection: 0x3D3D3D, sidebarSelectionInk: 0xFFFFFF,
            folder: 0x6A6A6A),
        type: Typeface(
            family: .named("Helvetica Neue"), details: .named("DIN Alternate"),
            nameSize: 13, folderWeight: .medium, detailSize: 11),
        sidebar: Sidebar(
            iconSize: 14, rowHeight: 28, headerSize: 11, headerWeight: .medium,
            mark: .fill(inset: 10, corner: 10)),
        list: List(rowHeight: 34, iconSize: 26, mark: .outline(inset: 10, corner: 12, width: 2.5)),
        grid: Grid(
            mark: .ring(width: 3), nameSize: 11, padding: 72, narrowest: 128, rowGap: 12, margin: 16,
            corner: 13, labelCorner: 3),
        bar: Bar(height: 34, hasLine: false, size: 11),
        folders: .drawn(paintSleeve),
        motion: Pace(quick: 0.10, standard: 0.18, curve: (0.3, 0.9, 0.3, 1), travel: 24))

    /// A gray card folder with a strip of negatives tucked into it, a little askew.
    private static func paintSleeve(_ square: CGRect, _ colors: Colors) {
        let isDark = colors.window.brightness < 0.5
        let unit = square.width
        func rect(_ x: CGFloat, _ y: CGFloat, _ width: CGFloat, _ height: CGFloat) -> CGRect {
            CGRect(x: square.minX + x * unit, y: square.minY + y * unit, width: width * unit, height: height * unit)
        }
        func gray(_ white: CGFloat) -> NSColor { NSColor(srgbRed: white, green: white, blue: white, alpha: 1) }
        func fill(_ box: CGRect, _ corner: CGFloat, _ white: CGFloat) {
            gray(white).setFill()
            NSBezierPath(roundedRect: box, xRadius: corner * unit, yRadius: corner * unit).fill()
        }

        // The back, with its tab.
        let back = isDark ? 0.27 : 0.42
        fill(rect(0.05, 0.14, 0.90, 0.64), 0.045, back)
        fill(rect(0.05, 0.60, 0.36, 0.25), 0.045, back)

        // The strip: two frames, and the holes it is pulled by.
        NSGraphicsContext.saveGraphicsState()
        let tilt = NSAffineTransform()
        tilt.translateX(by: square.minX + 0.68 * unit, yBy: square.minY + 0.60 * unit)
        tilt.rotate(byDegrees: -5)
        tilt.translateX(by: -square.minX - 0.68 * unit, yBy: -square.minY - 0.60 * unit)
        tilt.concat()
        fill(rect(0.47, 0.40, 0.42, 0.49), 0.012, isDark ? 0.03 : 0.10)
        for (index, sky) in [0.86, 0.72].enumerated() {
            let left = 0.495 + CGFloat(index) * 0.195
            fill(rect(left, 0.50, 0.175, 0.305), 0.008, isDark ? sky - 0.14 : sky)
            guard unit >= 100 else { continue }
            fill(rect(left, 0.50, 0.175, 0.215 - CGFloat(index) * 0.025), 0.004, isDark ? 0.36 : 0.45)
            gray(isDark ? 0.92 : 1).setFill()
            NSBezierPath(ovalIn: rect(left + 0.105 - CGFloat(index) * 0.06, 0.745, 0.036, 0.036)).fill()
        }
        if unit >= 100 {
            for index in 0..<7 {
                fill(rect(0.495 + CGFloat(index) * 0.0555, 0.832, 0.032, 0.032), 0.006, isDark ? 0.50 : 0.84)
            }
        }
        NSGraphicsContext.restoreGraphicsState()

        // The front, a shade lighter toward the edge that catches the light.
        let front = rect(0.05, 0.12, 0.90, 0.54)
        let shape = NSBezierPath(roundedRect: front, xRadius: 0.045 * unit, yRadius: 0.045 * unit)
        let (low, high, edge) = isDark ? (0.38, 0.45, 0.60) : (0.55, 0.62, 0.78)
        NSGradient(starting: gray(low), ending: gray(high))?.draw(in: shape, angle: 90)
        guard unit >= 60 else { return }
        NSGraphicsContext.saveGraphicsState()
        shape.addClip()
        gray(edge).setFill()
        CGRect(x: front.minX, y: front.maxY - unit * 0.010, width: front.width, height: unit * 0.010).fill()
        NSGraphicsContext.restoreGraphicsState()
    }
}
