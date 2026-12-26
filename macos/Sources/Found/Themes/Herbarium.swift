import AppKit

extension Theme {
    static let herbarium = Theme(
        id: "herbarium", name: "Herbarium",
        idea: "Pressed flowers on manila folders, with a specimen card for every file.",
        light: Colors(
            window: 0xE6E9E0, sidebar: 0xD4DCC7, list: 0xEEF1EB, bar: 0xE1E6D9, card: 0xFDFEF9,
            ink: 0x283323, inkSoft: 0x50594B, inkFaint: 0x76816C, line: 0xD2D9CB, accent: 0x893D5D,
            selection: 0x793A55, selectionInk: 0xFFFEFC, selectionInkSoft: 0xF9E9EF,
            selectionMark: 0x59283F, selectionIdle: 0xE5D4DB, hover: Shade(0x5A6937, 0.09),
            sidebarInk: 0x29351E, sidebarInkSoft: 0x4A5739, sidebarIcon: 0x754358,
            sidebarSelection: 0x465733, sidebarSelectionInk: 0xFAFDF6),
        dark: Colors(
            window: 0x232621, sidebar: 0x303828, list: 0x1B1F1A, bar: 0x292F23, card: 0x2C3229,
            ink: 0xF3F5E9, inkSoft: 0xBCC4B1, inkFaint: 0x8F9C82, line: 0x3D443A, accent: 0xEAA6BE,
            selection: 0xD7A0B2, selectionInk: 0x301222, selectionInkSoft: 0x502338,
            selectionMark: 0xEBB9C8, selectionIdle: 0x4B3843, hover: Shade(0xD6E4AB, 0.09),
            sidebarInk: 0xEDF3E3, sidebarInkSoft: 0xBDCCAB, sidebarIcon: 0xD7A6B7,
            sidebarSelection: 0xB6C89B, sidebarSelectionInk: 0x212D19),
        type: Typeface(
            family: .named("Georgia"), details: .system, nameSize: 14, folderWeight: .bold, detailSize: 12),
        window: Window(hasCompactToolbar: true),
        sidebar: Sidebar(
            icons: .filled, iconSize: 13, rowHeight: 27, size: 14, headerSize: 12, headerWeight: .bold,
            mark: .fill(inset: 8, corner: 3)),
        list: List(rowHeight: 27, iconSize: 20, hasLines: true, mark: .underline(inset: 7, width: 2)),
        grid: Grid(mark: .cell, nameSize: 12.5, padding: 40, narrowest: 112, rowGap: 9, margin: 14, corner: 3),
        bar: Bar(height: 34, stepCorner: 2),
        folders: .drawn(herbariumFolder),
        motion: Pace(quick: 0.13, standard: 0.23, curve: (0.22, 0.75, 0.25, 1), travel: 16))

    private static func herbariumFolder(_ square: CGRect, _ colors: Colors) {
        guard let pen = NSGraphicsContext.current?.cgContext else { return }
        pen.saveGState()
        defer { pen.restoreGState() }
        pen.translateBy(x: square.minX, y: square.minY)
        pen.scaleBy(x: square.width / 100, y: square.height / 100)
        pen.setLineJoin(.round)
        pen.setLineCap(.round)

        let small = square.width <= 64
        let detailed = square.width >= 256
        let night = colors.window.brightness < 0.5
        let edge: Shade = night ? 0xCFA666 : 0x986E35
        let paper: Shade = night ? 0xD6B679 : 0xEED294
        let moss: Shade = 0x43552B
        let petal: Shade = 0x883250

        func paint(_ fill: Shade, border: Shade? = nil) {
            pen.setFillColor(fill.color.cgColor)
            if let border {
                pen.setStrokeColor(border.color.cgColor)
                pen.setLineWidth(small ? 2 : 1.25)
                pen.drawPath(using: .fillStroke)
            } else {
                pen.fillPath()
            }
        }

        func rule(_ from: CGPoint, _ to: CGPoint, _ width: CGFloat, _ color: Shade) {
            pen.move(to: from)
            pen.addLine(to: to)
            pen.setStrokeColor(color.color.cgColor)
            pen.setLineWidth(width)
            pen.strokePath()
        }

        // Raised tab, the slip inside, and the folded front.
        pen.move(to: CGPoint(x: 5, y: 23))
        pen.addLine(to: CGPoint(x: 5, y: 82))
        pen.addQuadCurve(to: CGPoint(x: 11, y: 88), control: CGPoint(x: 5, y: 88))
        pen.addLine(to: CGPoint(x: 34, y: 88))
        pen.addCurve(to: CGPoint(x: 49, y: 78), control1: CGPoint(x: 41, y: 88), control2: CGPoint(x: 41, y: 78))
        pen.addLine(to: CGPoint(x: 89, y: 78))
        pen.addQuadCurve(to: CGPoint(x: 95, y: 72), control: CGPoint(x: 95, y: 78))
        pen.addLine(to: CGPoint(x: 95, y: 23))
        pen.closePath()
        paint(night ? 0x9D7642 : 0xCA9D51, border: edge)
        pen.addRect(CGRect(x: 10, y: 61, width: 80, height: 12))
        paint(0xFFF9DD)
        pen.addPath(CGPath(roundedRect: CGRect(x: 3, y: 12, width: 94, height: 56),
                           cornerWidth: 5, cornerHeight: 5, transform: nil))
        paint(paper, border: night ? 0x866235 : edge)
        if detailed {
            rule(CGPoint(x: 8, y: 15), CGPoint(x: 92, y: 15), 0.65, Shade(0x94642A, 0.45))
        }

        // A pressed sprig fastened with a narrow strip of tape.
        pen.move(to: CGPoint(x: 25, y: 18))
        pen.addQuadCurve(to: CGPoint(x: 39, y: 54), control: CGPoint(x: 30, y: 39))
        pen.setLineWidth(small ? 3 : 1.5)
        pen.setStrokeColor(moss.color.cgColor)
        pen.strokePath()

        func leaf(_ base: CGPoint, _ tip: CGPoint, _ breadth: CGFloat, _ ink: Shade) {
            let center = CGPoint(x: (base.x + tip.x) / 2, y: (base.y + tip.y) / 2)
            let normal = CGPoint(x: (tip.y - base.y) * breadth, y: (base.x - tip.x) * breadth)
            pen.move(to: base)
            pen.addQuadCurve(to: tip, control: CGPoint(x: center.x + normal.x, y: center.y + normal.y))
            pen.addQuadCurve(to: base, control: CGPoint(x: center.x - normal.x * 0.65, y: center.y - normal.y * 0.65))
            paint(ink)
            if detailed {
                let vein = CGPoint(x: tip.x + (base.x - tip.x) * 0.22, y: tip.y + (base.y - tip.y) * 0.22)
                rule(base, vein, 0.6, Shade(0xE8DB9A, 0.6))
            }
        }

        leaf(CGPoint(x: 28, y: 29), CGPoint(x: 12, y: 44), 0.45, moss)
        leaf(CGPoint(x: 30, y: 34), CGPoint(x: 49, y: 39), 0.43, 0x667438)
        if !small {
            leaf(CGPoint(x: 32, y: 40), CGPoint(x: 19, y: 56), 0.33, moss)
            pen.saveGState()
            pen.translateBy(x: 26, y: 24)
            pen.rotate(by: -0.21)
            pen.addRect(CGRect(x: -7, y: -2, width: 14, height: 4))
            paint(Shade(0xFFFAE8, 0.84))
            pen.restoreGState()
        }

        pen.saveGState()
        pen.translateBy(x: 39, y: 54)
        pen.rotate(by: -0.3)
        for i in 0..<5 {
            let reach: CGFloat = i == 0 || i == 3 ? 10 : 8.5
            pen.move(to: .zero)
            pen.addCurve(
                to: CGPoint(x: 0, y: reach), control1: CGPoint(x: -5, y: 2), control2: CGPoint(x: -6, y: reach + 1))
            pen.addCurve(to: .zero, control1: CGPoint(x: 6, y: reach + 1), control2: CGPoint(x: 5, y: 2))
            paint(i.isMultiple(of: 2) ? petal : 0xA43E5C)
            if detailed {
                rule(.zero, CGPoint(x: 0, y: reach * 0.65), 0.55, Shade(0xF2B2AD, 0.65))
            }
            pen.rotate(by: .pi * 2 / 5)
        }
        pen.restoreGState()
        if !small {
            pen.addEllipse(in: CGRect(x: 36.7, y: 51.7, width: 4.6, height: 4.6))
            paint(0xFFDC82)
        }

        // The collector's label.
        pen.addRect(CGRect(x: 53, y: 24, width: 35, height: 22))
        paint(0xFFFCED, border: small ? nil : 0xB1955E)
        if !small {
            rule(CGPoint(x: 58, y: 40), CGPoint(x: 73, y: 40), 1.8, petal)
            rule(CGPoint(x: 58, y: 34), CGPoint(x: 83, y: 34), 1, moss)
            rule(CGPoint(x: 58, y: 30), CGPoint(x: 78, y: 30), 1, moss)
        }
    }
}
