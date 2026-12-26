import Foundation

/// What it takes to bring a tab back: after a launch, after closing it by
/// mistake, or a second time next to the first.
struct TabState: Codable {
    struct Pane: Codable {
        var folder: String
        var back: [String] = []
        var forward: [String] = []
    }

    /// One, or two side by side.
    var panes: [Pane]
    var active = 0

    init(panes: [Pane], active: Int = 0) {
        self.panes = panes
        self.active = active
    }

    init(folder: String) { panes = [Pane(folder: folder)] }

    var folder: String? { panes.indices.contains(active) ? panes[active].folder : panes.first?.folder }
}

struct WindowState: Codable {
    var tabs: [TabState]
    var selected: Int
    var frame: String
}
