import AppKit

extension Theme {
    /// Fog over water. The window is mist that the desktop shows through, thicker
    /// where there is something to read. Nothing has an edge: shapes are capsules,
    /// and what is chosen is the one clear thing in the fog. By day that is deep
    /// water, by night it is moonlight.
    static let drift = Theme(
        id: "drift", name: "Drift", idea: "Fog over water, with your desktop shining through.",
        light: Colors(
            window: Shade(0xE2F0F3, 0.34), sidebar: Shade(0xD6E6EB, 0.32), list: .clear,
            bar: Shade(0xFCFEFE, 0.62),
            ink: 0x10242C, inkSoft: 0x3A515B, inkFaint: 0x6D858F, line: Shade(0x5F8290, 0.22), accent: 0x1F6480,
            selection: 0x1D566C, selectionInk: 0xFFFFFF, selectionInkSoft: 0xCDE2EA, selectionMark: 0x1F6480,
            selectionIdle: Shade(0x4F8296, 0.24), hover: Shade(0x3F7488, 0.10),
            sidebarIcon: 0x2B6278, folder: 0x5BA3BD),
        dark: Colors(
            window: Shade(0x06222C, 0.48), sidebar: Shade(0x0A1D26, 0.42), list: .clear,
            bar: Shade(0x486774, 0.50),
            ink: 0xE6EFF2, inkSoft: 0xC2D2D9, inkFaint: 0x78909B, line: Shade(0xA9C6D2, 0.16), accent: 0x8CC5D9,
            selection: 0xCFE6EE, selectionInk: 0x0A1B22, selectionInkSoft: 0x33505C, selectionMark: 0x8CC5D9,
            selectionIdle: Shade(0x8DB8C9, 0.19), hover: Shade(0x9CC4D3, 0.11),
            sidebarIcon: 0x9CCBDB, folder: 0x74AABF),
        type: Typeface(
            family: .named("Avenir"), nameSize: 14, nameWeight: .light, folderWeight: .regular, detailSize: 12),
        window: Window(isGlass: true, margin: 6),
        sidebar: Sidebar(
            iconSize: 14, iconWeight: .light, rowHeight: 30, size: 13.5, weight: .regular,
            headerSize: 11.5, headerWeight: .regular, mark: .fill(inset: 10, corner: 15)),
        list: List(rowHeight: 28, gap: 4, iconSize: 22, mark: .fill(inset: 4, corner: 14)),
        grid: Grid(
            nameSize: 13, padding: 36, narrowest: 112, rowGap: 18, margin: 12, corner: 26, labelCorner: 10),
        bar: Bar(height: 36, margin: 12, corner: 18, hasLine: false, size: 11.5, stepCorner: 11),
        folders: .drawn(paintWaterFolder),
        motion: Pace(quick: 0.17, standard: 0.30, curve: (0.22, 0.7, 0.2, 1), travel: 22))
}

/// A sheet of mist with a rounded tab, and water standing in front of it: the
/// flap's upper edge is a slow swell, with a paler one behind.
private func paintWaterFolder(in square: CGRect, colors: Theme.Colors) {
    let water = (colors.folder ?? colors.accent).color
    func at(_ x: CGFloat, _ y: CGFloat) -> NSPoint {
        NSPoint(x: square.minX + x * square.width, y: square.minY + y * square.height)
    }
    func paler(_ part: CGFloat) -> NSColor { water.blended(withFraction: part, of: .white) ?? water }
    func deeper(_ part: CGFloat) -> NSColor {
        water.blended(withFraction: part, of: NSColor(srgbRed: 0.02, green: 0.16, blue: 0.24, alpha: 1)) ?? water
    }
    func swell(_ left: CGFloat, _ crest: CGFloat, _ trough: CGFloat, _ right: CGFloat) -> NSBezierPath {
        let edge = NSBezierPath()
        edge.move(to: at(0, left))
        edge.curve(to: at(0.52, (crest + trough) / 2), controlPoint1: at(0.17, crest), controlPoint2: at(0.33, crest))
        edge.curve(to: at(1, right), controlPoint1: at(0.71, trough), controlPoint2: at(0.84, trough))
        return edge
    }
    func body(under edge: NSBezierPath) -> NSBezierPath {
        let shape = edge.copy() as! NSBezierPath
        shape.line(to: at(1, 0))
        shape.line(to: at(0, 0))
        shape.close()
        return shape
    }

    let (left, right, bottom, top, tab): (CGFloat, CGFloat, CGFloat, CGFloat, CGFloat) = (0.04, 0.96, 0.10, 0.77, 0.875)
    let round = 0.12 * square.width
    let sheet = NSBezierPath()
    sheet.move(to: at(left, 0.5))
    sheet.appendArc(from: at(left, bottom), to: at(0.5, bottom), radius: round)
    sheet.appendArc(from: at(right, bottom), to: at(right, 0.5), radius: round)
    sheet.appendArc(from: at(right, top), to: at(0.6, top), radius: round)
    sheet.line(to: at(0.56, top))
    sheet.curve(to: at(0.37, tab), controlPoint1: at(0.46, top), controlPoint2: at(0.47, tab))
    sheet.appendArc(from: at(left, tab), to: at(left, 0.5), radius: round)
    sheet.close()

    NSGraphicsContext.saveGraphicsState()
    sheet.addClip()
    NSGradient(starting: paler(0.22), ending: paler(0.42))?.draw(in: sheet.bounds, angle: 90)
    paler(0.12).setFill()
    body(under: swell(0.58, 0.60, 0.74, 0.66)).fill()
    let edge = swell(0.65, 0.72, 0.52, 0.60)
    NSGradient(starting: deeper(0.16), ending: water)?.draw(in: body(under: edge), angle: 90)
    // Light along the crest.
    edge.lineWidth = 0.014 * square.width
    paler(0.62).setStroke()
    edge.stroke()
    NSGraphicsContext.restoreGraphicsState()
}
