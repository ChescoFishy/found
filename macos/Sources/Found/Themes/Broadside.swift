import AppKit

extension Theme {
    static let broadside = Theme(
        id: "broadside", name: "Broadside",
        idea: "Wide headlines in black and white, with the chosen name in reverse.",
        light: Colors(
            window: 0xFFFFFF, sidebar: 0xFFFFFF, list: 0xFFFFFF,
            ink: 0x000000, inkSoft: 0x545454, inkFaint: 0x737373, line: 0xD5D5D5,
            accent: 0x000000,
            selection: 0x000000, selectionInk: 0xFFFFFF, selectionInkSoft: 0xD2D2D2,
            selectionIdle: 0xDCDCDC, hover: Shade(0x000000, 0.055),
            sidebarSelection: 0xE5E5E5, sidebarSelectionInk: 0x000000),
        dark: Colors(
            window: 0x141414, sidebar: 0x141414, list: 0x0B0B0B,
            ink: 0xF5F5F5, inkSoft: 0xB6B6B6, inkFaint: 0x959595, line: 0x383838,
            accent: 0xFFFFFF,
            selection: 0xFFFFFF, selectionInk: 0x000000, selectionInkSoft: 0x4C4C4C,
            selectionIdle: 0x393939, hover: Shade(0xFFFFFF, 0.08),
            sidebarSelection: 0x343434, sidebarSelectionInk: 0xFFFFFF),
        type: Typeface(
            // Leave space for the icon and chevron in a 230-point column.
            family: .width(.init(rawValue: NSFont.Width.expanded.rawValue * 0.65)), details: .system,
            nameSize: 20, nameWeight: .semibold, folderWeight: .bold, detailSize: 12),
        window: Window(hasCompactToolbar: true),
        sidebar: Sidebar(
            icons: .filled, iconSize: 12, iconWeight: .medium, rowHeight: 31,
            size: 13, weight: .regular, headerSize: 11, headerWeight: .bold,
            mark: .fill(inset: 0, corner: 0)),
        list: List(rowHeight: 42, iconSize: 20, mark: .fill(inset: 0, corner: 0)),
        grid: Grid(
            mark: .cell, nameSize: 16, padding: 92, narrowest: 164,
            rowGap: 5, margin: 12, corner: 0, labelCorner: 0),
        bar: Bar(height: 34, size: 11, stepCorner: 0),
        folders: .drawn(drawBroadsideFolder),
        motion: Pace(quick: 0.1, standard: 0.16, travel: 10))

    // A wide tab at the back and a single sheet showing above the folded lip.
    private static func drawBroadsideFolder(in square: CGRect, colors: Colors) {
        let dark = colors.list.brightness < 0.5
        let scale = square.width / 100
        func point(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: x * scale, y: y * scale)
        }

        let back = NSBezierPath()
        back.move(to: point(4, 14))
        back.line(to: point(4, 86))
        back.line(to: point(39, 86))
        back.line(to: point(48, 77))
        back.line(to: point(96, 77))
        back.line(to: point(96, 14))
        back.close()
        Shade(dark ? 0x646464 : 0x515151).color.setFill()
        back.fill()

        Shade(0xF7F7F7).color.setFill()
        CGRect(x: 9 * scale, y: 50 * scale, width: 82 * scale, height: 22 * scale).fill()

        let face = NSBezierPath()
        face.move(to: point(4, 14))
        face.line(to: point(4, 61))
        face.line(to: point(40, 61))
        face.line(to: point(47, 68))
        face.line(to: point(96, 68))
        face.line(to: point(96, 14))
        face.close()
        Shade(dark ? 0xACACAC : 0x919191).color.setFill()
        face.fill()
    }
}
