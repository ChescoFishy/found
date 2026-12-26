import AppKit

extension Theme {
    static let overprint = Theme(
        id: "overprint", name: "Overprint",
        idea: "Pink and blue ink meet slightly out of register on cool white paper.",
        light: Colors(
            window: 0xF8FAFF, sidebar: 0xFFE4F0, list: 0xF8FAFF, bar: 0xDDE7FF,
            ink: 0x16174C, inkSoft: 0x475179, inkFaint: 0x727FAB, line: 0xC6CEEA,
            accent: 0x194CDD,
            selection: 0xFF94B9, selectionInk: 0x101039, selectionInkSoft: 0x30204C,
            selectionMark: 0x184BEE, selectionIdle: 0xDBE3FA, hover: Shade(0x245BFF, 0.07),
            sidebarInkSoft: 0xAB165A, sidebarIcon: 0x214AE7, sidebarSelectionInk: 0x000010,
            folder: 0x225FFF),
        dark: Colors(
            window: 0x191A32, sidebar: 0x302035, list: 0x191A32, bar: 0x242F55,
            ink: 0xF1F3FF, inkSoft: 0xB3BEE5, inkFaint: 0x8898CC, line: 0x414469,
            accent: 0x83AAFF,
            selection: 0xFFA6C7, selectionInk: 0x161337, selectionInkSoft: 0x402046,
            selectionMark: 0x4778FF, selectionIdle: 0x343D61, hover: Shade(0x84AAFF, 0.10),
            sidebarInkSoft: 0xFFA2C8, sidebarIcon: 0x88AAFF, sidebarSelectionInk: 0x000010,
            folder: 0x669DFF),
        type: Typeface(
            family: .width(.condensed), details: .system, nameSize: 15, nameWeight: .heavy,
            folderWeight: .black, detailSize: 12),
        window: Window(hasCompactToolbar: true),
        sidebar: Sidebar(
            icons: .filled, iconSize: 13, iconWeight: .semibold, rowHeight: 27, size: 14, weight: .medium,
            headerSize: 12, headerWeight: .heavy, mark: .edge(width: 6)),
        list: List(rowHeight: 27, iconSize: 20, mark: .edge(width: 7)),
        grid: Grid(
            mark: .plateAndLabel, nameSize: 14, padding: 42, narrowest: 116, rowGap: 12, margin: 13,
            corner: 0, labelCorner: 0),
        bar: Bar(height: 32, hasLine: false, stepCorner: 0),
        folders: .drawn(printFolder),
        motion: Pace(quick: 0.10, standard: 0.17, curve: (0.16, 0.9, 0.24, 1), travel: 16))

    private static func printFolder(in square: CGRect, colors: Colors) {
        let dark = colors.list.brightness < 0.5
        let pink = Shade(dark ? 0xFF4189 : 0xF92874)
        let blue = colors.folder ?? colors.accent
        let overlap = Shade(dark ? 0x5C56D7 : 0x251C97)

        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        let scale = square.width / 100
        NSGraphicsContext.current?.cgContext.scaleBy(x: scale, y: scale)

        // The pink back and blue pocket are separate stencils. Only their
        // intersection gets the deep third color.
        let back = NSBezierPath()
        back.move(to: CGPoint(x: 4, y: 19))
        back.line(to: CGPoint(x: 4, y: 88))
        back.line(to: CGPoint(x: 37, y: 88))
        back.line(to: CGPoint(x: 47, y: 78))
        back.line(to: CGPoint(x: 84, y: 78))
        back.line(to: CGPoint(x: 84, y: 19))
        back.close()
        pink.color.setFill()
        back.fill()

        let pocket = NSBezierPath()
        pocket.move(to: CGPoint(x: 10, y: 12))
        pocket.line(to: CGPoint(x: 18, y: 65))
        pocket.line(to: CGPoint(x: 97, y: 65))
        pocket.line(to: CGPoint(x: 89, y: 12))
        pocket.close()
        blue.color.setFill()
        pocket.fill()
        pocket.addClip()
        overlap.color.setFill()
        back.fill()

        // Let the blue show through a coarse halftone at the edge of the
        // pink stencil. At list sizes the solid silhouette reads better.
        guard square.width >= 128 else { return }
        back.addClip()
        blue.color.setFill()
        for column in 0..<4 {
            let diameter = CGFloat(column + 1)
            for row in 0..<9 {
                let center = CGPoint(x: 66 + 5 * column, y: 22 + 5 * row)
                NSBezierPath(ovalIn: CGRect(
                    x: center.x - diameter / 2, y: center.y - diameter / 2,
                    width: diameter, height: diameter)).fill()
            }
        }
    }
}
