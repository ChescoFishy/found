import AppKit

/// One complete look for the app. Every trait starts out as Found's own look,
/// so a theme states only what it changes. To add one: a file in this folder,
/// and a line in `Theme.all`.
struct Theme {
    /// Saved in the preferences; never change it once it has shipped.
    let id: String
    /// As the menu shows it.
    let name: String
    /// The thought behind it, in one short sentence.
    let idea: String

    /// Both or neither. Without them a theme uses the system's own colors.
    var light: Colors?
    var dark: Colors?
    var type = Typeface()
    var window = Window()
    var sidebar = Sidebar()
    var list = List()
    var grid = Grid()
    var bar = Bar()
    var folders = Folders.system
    var motion = Pace()

    /// In the order of the menu.
    static let all: [Theme] = [
        .found,
        .greenbar,
        .contact,
        .drift,
        .platform,
        .celadon,
        .cyanotype,
        .herbarium,
        .overprint,
        .twilight,
        .broadside,
    ]

    /// Today's look: the system's colors and type, and no color but the files'.
    static let found = Theme(id: "found", name: "Found", idea: "Quiet and native; the files bring the color.")

    static func named(_ id: String?) -> Theme { all.first { $0.id == id } ?? found }
}

/// A color as designers write it: `0x1F2A44`, or `Shade(0x1F2A44, 0.6)`.
struct Shade: ExpressibleByIntegerLiteral {
    let rgb: UInt32
    var alpha: CGFloat = 1

    init(integerLiteral value: UInt32) { rgb = value }
    init(_ rgb: UInt32, _ alpha: CGFloat = 1) {
        self.rgb = rgb
        self.alpha = alpha
    }

    static let clear = Shade(0, 0)

    var color: NSColor {
        NSColor(
            srgbRed: CGFloat(rgb >> 16 & 255) / 255, green: CGFloat(rgb >> 8 & 255) / 255,
            blue: CGFloat(rgb & 255) / 255, alpha: alpha)
    }

    /// Perceived brightness, 0 to 1.
    var brightness: CGFloat {
        (0.299 * CGFloat(rgb >> 16 & 255) + 0.587 * CGFloat(rgb >> 8 & 255) + 0.114 * CGFloat(rgb & 255)) / 255
    }
}

extension Theme {
    /// The colors of one appearance. Text needs 4.5:1 on what it stands on.
    struct Colors {
        // MARK: Surfaces

        /// Behind everything: under the toolbar, and around an inset list. The
        /// toolbar's own controls follow the appearance, so keep this light in
        /// light and dark in dark.
        var window: Shade
        /// Where `window` ends up at the bottom, for a surface that changes on the way.
        var windowEnd: Shade?
        /// What it passes through halfway down. Two colors that are far apart
        /// turn muddy on the way without one.
        var windowMiddle: Shade?
        /// Less than opaque lets the system's sidebar material through.
        var sidebar: Shade
        /// Behind the files. Less than opaque lets `window` through.
        var list: Shade
        /// The strip with the path. Left out, it is part of `window`.
        var bar: Shade = .clear
        /// Every other row, drawn over `list`.
        var stripe: Shade?
        /// The card each icon sits on in the grid.
        var card: Shade?

        // MARK: Text and lines

        var ink: Shade
        /// Dates, sizes, extensions, status.
        var inkSoft: Shade
        /// Chevrons and other marks that carry no text.
        var inkFaint: Shade
        /// Separators and borders.
        var line: Shade
        /// Drop targets, the active pane, and matches in the command palette.
        var accent: Shade

        // MARK: Selection

        /// Where the keyboard acts.
        var selection: Shade
        var selectionInk: Shade
        var selectionInkSoft: Shade
        /// The mark along an edge or around the outside, for the shapes that have one.
        var selectionMark: Shade?
        /// In a pane or window that does not have the keyboard. Text on it is `ink`.
        var selectionIdle: Shade
        var hover: Shade

        // MARK: Sidebar

        /// These follow the ones above unless the sidebar is a different world.
        var sidebarInk: Shade?
        var sidebarInkSoft: Shade?
        var sidebarIcon: Shade?
        var sidebarSelection: Shade?
        var sidebarSelectionInk: Shade?

        /// The body of a folder, for `.tinted` folders.
        var folder: Shade?
    }

    /// The families of type, all of which come with macOS.
    struct Typeface {
        enum Family {
            case system, rounded, serif, mono
            /// The system's font, narrower or wider.
            case width(NSFont.Width)
            /// By family name, e.g. "Avenir Next".
            case named(String)
        }

        var family = Family.system
        /// For dates, sizes and the path, if they are set in something else.
        var details: Family?
        /// Added to every size, for families that run small or large.
        var adjust: CGFloat = 0
        var nameSize: CGFloat = 13
        var nameWeight = NSFont.Weight.regular
        /// Folders can be set heavier than files.
        var folderWeight: NSFont.Weight?
        var detailSize: CGFloat = 12
    }

    struct Window {
        /// Smaller toolbar, more room for files.
        var hasCompactToolbar = false
        /// Lets the desktop shine through whatever is less than opaque.
        var isGlass = false
        /// Space around the files, which makes them a sheet on the window.
        var margin: CGFloat = 0
        var corner: CGFloat = 0
        /// A border in `line` around that sheet.
        var isOutlined = false
    }

    /// How a chosen row is marked.
    enum RowMark {
        /// Filled, with this much space at the sides.
        case fill(inset: CGFloat, corner: CGFloat)
        /// Filled from side to side, with `selectionMark` along the leading edge.
        case edge(width: CGFloat)
        /// Filled, with an outline in `selectionMark`.
        case outline(inset: CGFloat, corner: CGFloat, width: CGFloat)
        /// Filled, with a line in `selectionMark` under the row.
        case underline(inset: CGFloat, width: CGFloat)
    }

    struct Sidebar {
        enum Icons {
            case outline, filled
            /// A small rounded tile in `sidebarIcon` with the symbol cut out of it.
            case tile(corner: CGFloat)
        }

        var icons = Icons.outline
        var iconSize: CGFloat = 0
        var iconWeight = NSFont.Weight.regular
        var rowHeight: CGFloat = 0
        var size: CGFloat = 13
        var weight = NSFont.Weight.regular
        var headerSize: CGFloat = 11
        var headerWeight = NSFont.Weight.semibold
        var mark = RowMark.fill(inset: 10, corner: 8)
    }

    struct List {
        var rowHeight: CGFloat = 26
        /// Space between rows.
        var gap: CGFloat = 0
        var iconSize: CGFloat = 20
        /// A line in `line` under every row.
        var hasLines = false
        var mark = RowMark.fill(inset: 10, corner: 8)
    }

    struct Grid {
        enum Mark {
            /// A soft plate behind the picture and a filled label under it.
            case plateAndLabel
            /// The whole cell, name included.
            case cell
            /// A ring in `selectionMark` around the picture, and a filled label.
            case ring(width: CGFloat)
        }

        var mark = Mark.plateAndLabel
        var nameSize: CGFloat = 12
        /// Added to the width of the picture to get the width of a cell.
        var padding: CGFloat = 32
        var narrowest: CGFloat = 116
        var rowGap: CGFloat = 6
        var margin: CGFloat = 14
        /// Of the plate, the ring or the cell.
        var corner: CGFloat = 12
        var labelCorner: CGFloat = 5
    }

    /// The strip with the path, the count and the icon size.
    struct Bar {
        enum Edge { case bottom, top }
        enum Step { case chevron, slash }

        var edge = Edge.bottom
        var height: CGFloat = 30
        /// Space around it, which makes it an island.
        var margin: CGFloat = 0
        var corner: CGFloat = 0
        var hasLine = true
        var isOutlined = false
        var size: CGFloat = 11
        var step = Step.chevron
        /// Every step on a small plate of its own, in `hover`.
        var hasPlates = false
        var stepCorner: CGFloat = 5
    }

    enum Folders {
        case system
        /// The system's folder in the theme's `folder` color.
        case tinted
        /// Drawn by the theme, in a square with the origin at the bottom left.
        /// Drawn once per size, so it stays sharp and costs nothing per row.
        case drawn((_ square: CGRect, _ colors: Colors) -> Void)
    }

    /// How things move. Motion's rules still hold: short, and never in the way.
    struct Pace {
        var quick: TimeInterval = 0.14
        var standard: TimeInterval = 0.22
        /// The curve's two control points.
        var curve: (Float, Float, Float, Float) = (0.2, 0.85, 0.25, 1)
        /// How far a folder travels as it comes in.
        var travel: CGFloat = 40
    }
}
