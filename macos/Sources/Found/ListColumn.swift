import Foundation

/// The columns a list can have.
enum ListColumn: String, Codable, CaseIterable {
    case name, modified, created, size, kind, location

    /// The ones to turn on and off. The name is always there, and the location
    /// only says something about search results.
    static let optional: [ListColumn] = [.modified, .created, .size, .kind]

    var title: String {
        switch self {
        case .name: L("Name")
        case .modified: L("Date Modified")
        case .created: L("Date Created")
        case .size: L("Size")
        case .kind: L("Kind")
        case .location: L("Location")
        }
    }

    var width: CGFloat {
        switch self {
        case .name: 320
        case .modified, .created: 160
        case .size: 80
        case .kind: 140
        case .location: 260
        }
    }

    var minWidth: CGFloat {
        switch self {
        case .name: 140
        case .modified, .created: 130
        case .size, .kind, .location: 60
        }
    }

    var sortKey: Core.Order.Key? {
        switch self {
        case .name: .name
        case .modified: .modified
        case .created: .created
        case .size: .size
        case .kind: .kind
        case .location: nil
        }
    }

    /// Dates and sizes are first looked at from their large end.
    var isAscendingAtFirst: Bool { self == .name || self == .kind }

    /// The narrowest pane that still has room for this column next to names.
    var neededWidth: CGFloat {
        switch self {
        case .name, .location: 0
        case .size: 300
        case .modified: 340
        case .kind: 600
        case .created: 720
        }
    }

    /// One optional column as set up by the user. Their order is the order on
    /// screen.
    struct Setup: Codable, Equatable {
        let column: ListColumn
        var width: CGFloat
        var isOn: Bool
    }

    static let standard = optional.map { Setup(column: $0, width: $0.width, isOn: $0 != .created) }

    /// What was saved may be from a version with other columns.
    static func complete(_ saved: [Setup]) -> [Setup] {
        var known = saved.filter { optional.contains($0.column) }
        for setup in standard where !known.contains(where: { $0.column == setup.column }) {
            known.append(.init(column: setup.column, width: setup.width, isOn: false))
        }
        return known
    }
}

extension [ListColumn.Setup] {
    func isOn(_ column: ListColumn) -> Bool { contains { $0.column == column && $0.isOn } }

    mutating func toggle(_ column: ListColumn) {
        if let index = firstIndex(where: { $0.column == column }) { self[index].isOn.toggle() }
    }
}
