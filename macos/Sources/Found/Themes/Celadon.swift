import AppKit

extension Theme {
    /// A green-gray glaze behind the files, a paler one on every card, and iron
    /// brown for what is chosen. The sidebar is the clay itself: porcelain by
    /// day, dark stoneware by night.
    static let celadon = Theme(
        id: "celadon", name: "Celadon",
        idea: "Soft green glaze, and a brush of iron where you are.",
        light: Colors(
            window: 0xB1CCBF, sidebar: 0xEEF2EC, list: 0xB1CCBF, card: 0xD9E8DF,
            ink: 0x1B2D27, inkSoft: 0x374E45, inkFaint: 0x557065, line: 0xCADDD3, accent: 0x7A4326,
            selection: 0x613824, selectionInk: 0xF8F4EB, selectionInkSoft: 0xE2D0C0,
            selectionMark: 0x613824, selectionIdle: 0xDCCFBE, hover: Shade(0xF6FBF7, 0.45),
            sidebarInk: 0x24362F, sidebarInkSoft: 0x56695F, sidebarIcon: 0x7F4C30,
            sidebarSelection: 0xBCD3C7, sidebarSelectionInk: 0x1B2D27),
        dark: Colors(
            window: 0x1F312A, sidebar: 0x1D1815, list: 0x1F312A, card: 0x2F463C,
            ink: 0xEAF2EB, inkSoft: 0xBACDC2, inkFaint: 0x86A092, line: 0x3A5348, accent: 0xDE9A68,
            selection: 0xC9824F, selectionInk: 0x1F1109, selectionInkSoft: 0x381F11,
            selectionMark: 0xDE9A68, selectionIdle: 0x574639, hover: Shade(0xCFE8DA, 0.08),
            sidebarInk: 0xEFE7DF, sidebarInkSoft: 0xB3A396, sidebarIcon: 0xD39263,
            sidebarSelection: 0x36503F, sidebarSelectionInk: 0xEFF6F0),
        type: Typeface(family: .rounded, nameSize: 13.5, nameWeight: .medium, folderWeight: .semibold, detailSize: 12.5),
        sidebar: Sidebar(
            iconSize: 14, iconWeight: .medium, rowHeight: 32, size: 13.5, weight: .medium,
            headerSize: 11.5, headerWeight: .bold, mark: .fill(inset: 10, corner: 12)),
        list: List(rowHeight: 31, gap: 3, iconSize: 23, mark: .fill(inset: 12, corner: 12)),
        grid: Grid(
            mark: .cell, nameSize: 12, padding: 54, narrowest: 126, rowGap: 12, margin: 18, corner: 24),
        bar: Bar(height: 38, size: 11, stepCorner: 9),
        folders: .drawn(celadonFolder),
        motion: Pace(quick: 0.15, standard: 0.27, curve: (0.2, 0.8, 0.2, 1), travel: 24))

    /// A folder made as a pot is: glazed down to a foot of bare clay, worn
    /// through to iron along the lip, with a few blades of grass from one brush.
    private static func celadonFolder(_ square: CGRect, _ colors: Colors) {
        guard let pen = NSGraphicsContext.current?.cgContext else { return }
        pen.saveGState()
        defer { pen.restoreGState() }
        pen.translateBy(x: square.minX, y: square.minY)
        pen.scaleBy(x: square.width / 100, y: square.height / 100)

        let isNight = colors.window.brightness < 0.5
        let isSmall = square.width <= 64

        func slab(_ bottom: CGFloat, _ top: CGFloat, inset: CGFloat, corner: CGFloat) -> CGPath {
            CGPath(
                roundedRect: CGRect(x: inset, y: bottom, width: 100 - inset * 2, height: top - bottom),
                cornerWidth: corner, cornerHeight: corner, transform: nil)
        }
        func paint(_ path: CGPath, _ shade: Shade) {
            pen.addPath(path)
            pen.setFillColor(shade.color.cgColor)
            pen.fillPath()
        }
        /// Glaze runs down: pale at `top`, deep at `bottom`.
        func glaze(_ path: CGPath, _ shades: [Shade], top: CGFloat, bottom: CGFloat) {
            guard let gradient = CGGradient(
                colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: shades.map(\.color.cgColor) as CFArray,
                locations: shades.count == 3 ? [0, 0.4, 1] : [0, 1]) else { return }
            pen.saveGState()
            pen.addPath(path)
            pen.clip()
            pen.drawLinearGradient(
                gradient, start: CGPoint(x: 0, y: top), end: CGPoint(x: 0, y: bottom),
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
            pen.restoreGState()
        }

        // The back, with its tab.
        let back = CGMutablePath()
        back.move(to: CGPoint(x: 6, y: 30))
        back.addLine(to: CGPoint(x: 6, y: 75))
        back.addQuadCurve(to: CGPoint(x: 17, y: 86), control: CGPoint(x: 6, y: 86))
        back.addLine(to: CGPoint(x: 33, y: 86))
        back.addCurve(to: CGPoint(x: 52, y: 77), control1: CGPoint(x: 43, y: 86), control2: CGPoint(x: 42, y: 77))
        back.addLine(to: CGPoint(x: 83, y: 77))
        back.addQuadCurve(to: CGPoint(x: 94, y: 66), control: CGPoint(x: 94, y: 77))
        back.addLine(to: CGPoint(x: 94, y: 30))
        back.closeSubpath()
        glaze(back, isNight ? [0x628D7B, 0x385C4E] : [0x64907E, 0x3F6A59], top: 86, bottom: 58)

        // The foot and the lip show where the front leaves them bare.
        let front = slab(isSmall ? 14 : 13, isSmall ? 63 : 65.2, inset: 3, corner: 13)
        paint(slab(isSmall ? 9 : 10, 50, inset: 5, corner: 14), isNight ? 0x6E4329 : 0x6A3B22)
        paint(slab(28, 68, inset: 3, corner: 13), isNight ? 0x9A5F39 : 0x7D4A2D)
        glaze(front, isNight ? [0xA6CAB8, 0x84AE9B, 0x588372] : [0xB0D0C0, 0x88B3A0, 0x5B8B78], top: 65, bottom: 13)

        // The grass, growing out of the foot. A brush is fine where it lands,
        // full where it is pressed, and leaves in a point.
        pen.addPath(front)
        pen.clip()
        pen.setFillColor((isNight ? Shade(0x47250F) : Shade(0x5E311A)).color.cgColor)
        func blade(_ a: CGPoint, _ b: CGPoint, _ c: CGPoint, _ d: CGPoint, _ breadth: CGFloat) {
            var (left, right): ([CGPoint], [CGPoint]) = ([], [])
            for step in 0...32 {
                let t = CGFloat(step) / 32, u = 1 - t
                func along(_ p: KeyPath<CGPoint, CGFloat>) -> (at: CGFloat, slope: CGFloat) {
                    let (a, b, c, d) = (a[keyPath: p], b[keyPath: p], c[keyPath: p], d[keyPath: p])
                    return (u * u * u * a + 3 * u * u * t * b + 3 * u * t * t * c + t * t * t * d,
                            3 * u * u * (b - a) + 6 * u * t * (c - b) + 3 * t * t * (d - c))
                }
                let (x, y) = (along(\.x), along(\.y))
                let pressed = (0.5 + 0.5 * sin(min(t / 0.45, 1) * .pi / 2)) * pow(1 - t * t, 0.9)
                let reach = breadth * pressed / 2 / max(hypot(x.slope, y.slope), 0.001)
                left.append(CGPoint(x: x.at - y.slope * reach, y: y.at + x.slope * reach))
                right.append(CGPoint(x: x.at + y.slope * reach, y: y.at - x.slope * reach))
            }
            pen.addLines(between: left + right.reversed())
            pen.closePath()
            pen.fillPath()
        }
        func at(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: y) }
        if isSmall {
            // Two blades would look like a check mark here.
            blade(at(35, 10), at(35, 30), at(38, 46), at(47, 57), 5.5)
            blade(at(38, 10), at(41, 24), at(50, 35), at(66, 36), 5)
            blade(at(31, 10), at(30, 24), at(25, 35), at(13, 38), 5)
        } else {
            blade(at(33, 11), at(32, 30), at(36, 47), at(52, 57), 4.6)
            blade(at(36, 11), at(38, 24), at(46, 36), at(63, 38), 3.8)
            blade(at(30, 11), at(29, 25), at(25, 36), at(13, 41), 3.6)
            blade(at(31.5, 11), at(30.5, 28), at(29, 42), at(24, 54), 2.8)
        }
    }
}
