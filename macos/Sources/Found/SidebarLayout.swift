import Foundation

/// What the sidebar holds and in what order, as the user arranged it. A plain
/// value: every change is made on a copy, so undo only has to keep the last one.
struct SidebarLayout: Codable, Equatable {
    struct Item: Codable, Equatable {
        fileprivate(set) var path: String
        /// A label of the user's own; the folder keeps its name.
        var name: String?
        var symbol: String?
        /// A `FinderTagColor`, or nil for the accent color.
        var color: Int?
        var isHidden = false
    }

    struct Section: Codable, Equatable {
        let id: String
        /// A title of the user's own, or nil for the one Found gives it.
        var name: String?
        var isHidden = false
        var isCollapsed = false
        var items: [Item] = []

        /// Found's own sections can be hidden but not removed: there is no
        /// other way to get the disks back.
        var isBuiltIn: Bool { [Section.favorites, Section.mostUsed, Section.locations].contains(id) }

        static let favorites = "favorites"
        static let mostUsed = "mostUsed"
        static let locations = "locations"
    }

    var sections: [Section]
    /// Folders the user does not want to see in Most Used, however often they open them.
    var removedFromMostUsed: [String] = []
    var mostUsedCount = 5
    var iconSize = Style.SidebarSize.medium

    static let mostUsedCounts = [3, 5, 8, 10, 15]

    static func standard(favorites: [String]) -> SidebarLayout {
        SidebarLayout(sections: [
            Section(id: Section.favorites, items: favorites.map { Item(path: $0) }),
            Section(id: Section.mostUsed),
            Section(id: Section.locations),
        ])
    }

    static let trash = FileOperations.trashFolder
    static let cloud = NSHomeDirectory().appending(name: "Library/Mobile Documents/com~apple~CloudDocs")
    static func isDisk(_ path: String) -> Bool { path == "/" || path.parentFolder == "/Volumes" }
    /// Places Found puts in the sidebar by itself. They can only be hidden,
    /// because they would come back at the next launch.
    static func isAutomatic(_ path: String) -> Bool { path == trash || path == cloud || isDisk(path) }

    // MARK: Looking things up

    func index(of section: String) -> Int? { sections.firstIndex { $0.id == section } }

    func position(of path: String) -> (section: Int, item: Int)? {
        for (index, section) in sections.enumerated() {
            if let item = section.items.firstIndex(where: { $0.path == path }) { return (index, item) }
        }
        return nil
    }

    func item(_ path: String) -> Item? {
        position(of: path).map { sections[$0.section].items[$0.item] }
    }

    // MARK: Changing things

    mutating func change(_ path: String, _ change: (inout Item) -> Void) {
        guard let position = position(of: path) else { return }
        change(&sections[position.section].items[position.item])
    }

    mutating func change(section id: String, _ change: (inout Section) -> Void) {
        if let index = index(of: id) { change(&sections[index]) }
    }

    /// Put folders in a section, before another folder or at the end. A folder is
    /// in the sidebar once, so one that is already there moves with its looks.
    mutating func place(_ paths: [String], in section: String, before next: String? = nil) {
        guard section != Section.mostUsed, index(of: section) != nil else { return }
        var moving: [Item] = []
        for path in paths where !moving.contains(where: { $0.path == path }) {
            var item = item(path) ?? Item(path: path)
            item.isHidden = false
            moving.append(item)
        }
        for index in sections.indices {
            sections[index].items.removeAll { item in moving.contains { $0.path == item.path } }
        }
        change(section: section) {
            let place = $0.items.firstIndex { $0.path == next } ?? $0.items.count
            $0.items.insert(contentsOf: moving, at: place)
        }
    }

    mutating func remove(_ path: String) {
        guard let position = position(of: path) else { return }
        if SidebarLayout.isAutomatic(path) {
            sections[position.section].items[position.item].isHidden = true
        } else {
            sections[position.section].items.remove(at: position.item)
        }
    }

    /// A folder was renamed or moved. It keeps its place and its looks.
    mutating func follow(_ old: String, to new: String) {
        removedFromMostUsed = removedFromMostUsed.map { $0 == old ? new : $0 }
        // A folder is in the sidebar once. Left where it was, the old entry
        // would be found to have moved again, every time anyone looked.
        guard position(of: new) == nil else { return remove(old) }
        change(old) { $0.path = new }
    }

    mutating func addSection(_ name: String, after previous: String? = nil) -> String {
        let section = Section(id: UUID().uuidString, name: name)
        let place = previous.flatMap(index(of:)).map { $0 + 1 } ?? sections.count
        sections.insert(section, at: place)
        return section.id
    }

    /// Remove one of the user's sections. Disks and the Trash go back to Locations.
    mutating func removeSection(_ id: String) {
        guard let index = index(of: id), !sections[index].isBuiltIn else { return }
        let automatic = sections.remove(at: index).items.filter { SidebarLayout.isAutomatic($0.path) }
        change(section: Section.locations) { $0.items += automatic }
    }

    mutating func moveSection(_ id: String, before next: String?) {
        guard id != next, let index = index(of: id) else { return }
        let section = sections.remove(at: index)
        sections.insert(section, at: next.flatMap(self.index(of:)) ?? sections.count)
    }

    /// Give disks and other automatic places that are not in the sidebar yet a
    /// place in Locations: above the Trash, which stays last unless it was moved.
    mutating func include(automatic paths: [String]) {
        for path in paths where position(of: path) == nil {
            change(section: Section.locations) { section in
                let isAboveTrash = section.items.last?.path == SidebarLayout.trash
                section.items.insert(Item(path: path), at: section.items.count - (isAboveTrash ? 1 : 0))
            }
        }
    }

    /// Without the disks that are gone and that the user never touched, so that
    /// years of mounted disk images don't pile up in the settings.
    func forgetting(missing: Set<String>) -> SidebarLayout {
        var kept = self
        kept.change(section: Section.locations) { section in
            section.items.removeAll {
                SidebarLayout.isDisk($0.path) && missing.contains($0.path) && $0 == Item(path: $0.path)
            }
        }
        return kept
    }
}
