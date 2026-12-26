// Checks that every theme can be read: text at 4.5:1 and marks at 3:1 on
// whatever they stand on, in light and dark. Run scripts/check-themes.sh.
import AppKit

private struct RGB {
    var (r, g, b): (Double, Double, Double) = (0, 0, 0)

    init(_ shade: Shade) {
        (r, g, b) = (Double(shade.rgb >> 16 & 255) / 255, Double(shade.rgb >> 8 & 255) / 255, Double(shade.rgb & 255) / 255)
    }

    /// `shade` laid over this color.
    func under(_ shade: Shade) -> RGB {
        let (top, a) = (RGB(shade), Double(shade.alpha))
        var mix = self
        (mix.r, mix.g, mix.b) = (r + (top.r - r) * a, g + (top.g - g) * a, b + (top.b - b) * a)
        return mix
    }

    private var luminance: Double {
        func linear(_ v: Double) -> Double { v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
        return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }

    func contrast(with other: RGB) -> Double {
        let (a, b) = (luminance, other.luminance)
        return (max(a, b) + 0.05) / (min(a, b) + 0.05)
    }
}

@main
enum CheckThemes {
    static func main() {
        var failures = 0
        for theme in Theme.all {
            guard let light = theme.light, let dark = theme.dark else { continue }
            for (look, c) in [("light", light), ("dark", dark)] {
                var worst: [(Double, String)] = []
                func check(_ what: String, _ ink: Shade, on surface: RGB, atLeast needed: Double = 4.5) {
                    let ratio = surface.under(ink).contrast(with: surface)
                    worst.append((ratio / needed, "\(what) \(String(format: "%.2f", ratio)) (needs \(needed))"))
                }
                for (end, base) in [("", c.window), (" (middle)", c.windowMiddle ?? c.window), (" (bottom)", c.windowEnd ?? c.window)] {
                    let window = RGB(base), list = window.under(c.list)
                    var places = [("list", list)]
                    if let stripe = c.stripe { places.append(("stripe", list.under(stripe))) }
                    if let card = c.card { places.append(("card", list.under(card))) }
                    for (name, place) in places {
                        check("ink on \(name)\(end)", c.ink, on: place)
                        check("inkSoft on \(name)\(end)", c.inkSoft, on: place)
                        check("ink on hovered \(name)\(end)", c.ink, on: place.under(c.hover))
                        check("inkSoft on hovered \(name)\(end)", c.inkSoft, on: place.under(c.hover))
                        check("ink on idle selection", c.ink, on: place.under(c.selectionIdle))
                        check("inkSoft on idle selection", c.inkSoft, on: place.under(c.selectionIdle))
                        check("selectionInk", c.selectionInk, on: place.under(c.selection))
                        check("selectionInkSoft", c.selectionInkSoft, on: place.under(c.selection))
                        check("accent on \(name)\(end)", c.accent, on: place, atLeast: 3)
                        // Which row is chosen shows by its fill, or by the mark along it.
                        let fill = place.under(c.selection).contrast(with: place)
                        let mark = place.under(c.selectionMark ?? c.accent).contrast(with: place)
                        worst.append((max(fill / 1.25, mark / 3), "selection stands out on \(name) by \(String(format: "%.2f", fill))"))
                    }
                    let bar = window.under(c.bar)
                    check("ink on bar\(end)", c.ink, on: theme.bar.hasPlates ? bar.under(c.hover) : bar)
                    check("inkSoft on bar\(end)", c.inkSoft, on: theme.bar.hasPlates ? bar.under(c.hover) : bar)
                    check("ink on window\(end)", c.ink, on: window)
                    check("inkSoft on window\(end)", c.inkSoft, on: window)
                }
                // The system's material is close to the window's color.
                let sidebar = RGB(c.window).under(c.sidebar)
                check("sidebarInk", c.sidebarInk ?? c.ink, on: sidebar)
                check("sidebarInkSoft", c.sidebarInkSoft ?? c.inkSoft, on: sidebar)
                check("sidebarIcon", c.sidebarIcon ?? c.accent, on: sidebar, atLeast: 3)
                check("sidebarSelectionInk", c.sidebarSelectionInk ?? c.selectionInk, on: sidebar.under(c.sidebarSelection ?? c.selection))
                let failed = worst.filter { $0.0 < 1 }
                failures += failed.count
                print("\(theme.name), \(look): " + (failed.isEmpty
                    ? "ok, closest is \(worst.min { $0.0 < $1.0 }!.1)" : "\(failed.count) too weak"))
                failed.forEach { print("  " + $0.1) }
            }
        }
        exit(failures == 0 ? 0 : 1)
    }
}
