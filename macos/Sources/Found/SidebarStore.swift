import AppKit

/// A folder or disk as the sidebar shows it.
struct SidebarPlace: Equatable {
    let path: String
    let name: String
    let symbol: String
    let color: FinderTagColor?
    let isEjectable: Bool
    let isHidden: Bool
    let isMissing: Bool
}

struct SidebarSection: Equatable {
    let id: String
    let title: String
    let isHidden: Bool
    var isCollapsed: Bool
    var places: [SidebarPlace]
}

/// The one sidebar that every window shows: the user's layout, the disks that
/// are there right now, and the folders used most. Views only read from it, and
/// it reads the disk only in the background.
final class SidebarStore {
    static let shared = SidebarStore()
    static let changed = Notification.Name("FoundSidebarChanged")

    private struct Disk: Equatable {
        let path: String
        let name: String
        let symbol: String
        let isEjectable: Bool
    }

    private static let layoutKey = "sidebarLayout"
    private static let queue = DispatchQueue(label: "found.sidebar", qos: .userInitiated)

    private let defaults = UserDefaults.standard
    private(set) var layout: SidebarLayout
    private var disks: [Disk] = []
    /// Every folder that could be in Most Used, best first.
    private var ranking: [String]
    /// Known to be gone. Until the first look at the disk, that is assumed of
    /// everything on other disks: a name that appears is calmer than one that goes.
    private var missing: Set<String>
    private var known = KnownFolders()
    /// Every folder that moved since launch, in order. A layout kept for undo
    /// is from before some of them, and must not bring back where they were.
    private var moves: [(from: String, to: String)] = []
    private var generation = 0
    private var pendingLook: DispatchWorkItem?

    private init() {
        layout = defaults.data(forKey: SidebarStore.layoutKey)
            .flatMap { try? JSONDecoder().decode(SidebarLayout.self, from: $0) }
            // Favorites from before the sidebar could be customized.
            ?? .standard(favorites: defaults.stringArray(forKey: "favorites") ?? SidebarStore.standardFavorites)
        layout.include(automatic: [SidebarLayout.trash])
        ranking = FrecencyStore.mostUsed(in: FrecencyStore.shared.records)
        missing = Set((layout.sections.flatMap(\.items).map(\.path) + ranking).filter {
            SidebarLayout.isDisk($0) || $0.hasPrefix("/Volumes/")
        })

        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(lookSoon), name: FrecencyStore.changed, object: nil)
        center.addObserver(self, selector: #selector(lookAgain), name: FileOperations.moved, object: nil)
        // Folders come and go while other apps are in front.
        center.addObserver(self, selector: #selector(lookAgain), name: NSApplication.didBecomeActiveNotification, object: nil)
        for change in [
            NSWorkspace.didMountNotification, NSWorkspace.didUnmountNotification, NSWorkspace.didRenameVolumeNotification,
        ] {
            NSWorkspace.shared.notificationCenter.addObserver(
                self, selector: #selector(lookForDisks), name: change, object: nil)
        }
        lookForDisks()
    }

    private static var standardFavorites: [String] {
        ["/Applications"] + ["", "Desktop", "Documents", "Downloads", "Pictures"].map {
            NSHomeDirectory().appending(name: $0)
        }
    }

    // MARK: Reading

    /// Everything in the layout, for the Edit Sidebar sheet. Most Used fills
    /// itself, so there its places are left out.
    var all: [SidebarSection] {
        layout.sections.map { section in
            SidebarSection(
                id: section.id, title: SidebarStore.title(of: section),
                isHidden: section.isHidden, isCollapsed: section.isCollapsed,
                places: section.items.map { place($0) })
        }
    }

    /// What the sidebar shows. Most Used only appears once it has something to show.
    var shown: [SidebarSection] {
        all.compactMap { section in
            guard !section.isHidden else { return nil }
            var section = section
            section.places.removeAll { $0.isHidden || $0.isMissing }
            if section.id == SidebarLayout.Section.mostUsed {
                section.places = mostUsed.map { place(layout.item($0) ?? .init(path: $0)) }
                if section.places.isEmpty { return nil }
            }
            return section
        }
    }

    /// Folders that qualify for Most Used, best first and more than it shows.
    var mostUsedCandidates: [String] {
        let placed = Set(layout.sections.filter { !$0.isHidden }.flatMap(\.items).filter { !$0.isHidden }.map(\.path))
        let removed = Set(layout.removedFromMostUsed)
        return ranking.filter { !placed.contains($0) && !removed.contains($0) && !missing.contains($0) }
    }

    private var mostUsed: [String] { Array(mostUsedCandidates.prefix(layout.mostUsedCount)) }

    private func place(_ item: SidebarLayout.Item) -> SidebarPlace {
        let disk = disks.first { $0.path == item.path }
        let isTrash = item.path == SidebarLayout.trash
        return SidebarPlace(
            path: item.path,
            name: item.name ?? disk?.name ?? (isTrash ? L("Trash") : SidebarController.quickName(for: item.path)),
            symbol: item.symbol ?? disk?.symbol ?? (isTrash ? "trash" : SidebarStore.symbol(for: item.path)),
            color: item.color.flatMap(FinderTagColor.init(rawValue:)),
            isEjectable: disk?.isEjectable ?? false,
            isHidden: item.isHidden,
            isMissing: missing.contains(item.path))
    }

    func symbol(at path: String) -> String { place(layout.item(path) ?? .init(path: path)).symbol }

    private static func title(of section: SidebarLayout.Section) -> String {
        if let name = section.name { return name }
        return switch section.id {
        case SidebarLayout.Section.favorites: L("Favorites")
        case SidebarLayout.Section.mostUsed: L("Most Used")
        case SidebarLayout.Section.locations: L("Locations")
        default: L("New Section")
        }
    }

    private static func symbol(for path: String) -> String {
        let home = NSHomeDirectory()
        return switch path {
        case home: "house"
        case "/Applications": "square.grid.2x2"
        case home + "/Desktop": "menubar.dock.rectangle"
        case home + "/Documents": "doc"
        case home + "/Downloads": "arrow.down.circle"
        case home + "/Pictures": "photo"
        case home + "/Movies": "film"
        case home + "/Music": "music.note"
        case SidebarLayout.cloud: "icloud"
        default: SidebarLayout.isDisk(path) ? "externaldrive" : "folder"
        }
    }

    var mountedVolumes: [(path: String, name: String)] { disks.map { ($0.path, $0.name) } }

    /// The folders the user keeps in the sidebar, for the rest of the app.
    var favorites: [String] {
        layout.sections.filter { !$0.isHidden }.flatMap(\.items)
            .filter { !$0.isHidden && !SidebarLayout.isAutomatic($0.path) }.map(\.path)
    }

    /// Well-known folders that are not in the sidebar now, to add with one click.
    var suggestions: [String] {
        let home = NSHomeDirectory()
        let known = [home] + ["Desktop", "Documents", "Downloads", "Pictures", "Movies", "Music"].map {
            home.appending(name: $0)
        } + ["/Applications"]
        return known.filter { layout.position(of: $0) == nil }
    }

    // MARK: Changing the layout

    /// Change the sidebar of every window. With an action name the change can be undone.
    func edit(_ action: String?, _ change: (inout SidebarLayout) -> Void) {
        let before = layout
        change(&layout)
        guard layout != before else { return }
        if let action { registerRestore(before, action) }
        save()
        lookAgain()
    }

    /// Give a section or place a label of the user's own; empty means Found's again.
    func rename(_ node: NSObject, to typed: String) {
        let typed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = typed.isEmpty ? nil : typed
        if let node = node as? SidebarSectionNode {
            edit(L("Rename Section")) { $0.change(section: node.section.id) { $0.name = name } }
        } else if let node = node as? SidebarPlaceNode {
            edit(L("Rename in Sidebar")) { $0.change(node.place.path) { $0.name = name } }
        }
    }

    func reset() {
        edit(L("Reset Sidebar")) {
            $0 = .standard(favorites: SidebarStore.standardFavorites)
            $0.include(automatic: disks.map(\.path) + [SidebarLayout.trash])
        }
    }

    func add(_ folders: [String], to section: String, before next: String? = nil) {
        edit(L("Add to Sidebar")) { $0.place(folders, in: section, before: next) }
    }

    /// Put folders in Favorites, unless they are on show somewhere already.
    func pin(_ folders: [String], action: String) {
        let new = folders.filter { !favorites.contains($0) }
        guard !new.isEmpty else { return }
        edit(action) {
            $0.place(new, in: SidebarLayout.Section.favorites)
            $0.change(section: SidebarLayout.Section.favorites) { $0.isHidden = false }
        }
    }

    func setHidden(_ isHidden: Bool, section id: String) {
        edit(isHidden ? L("Hide Section") : L("Show Section")) { $0.change(section: id) { $0.isHidden = isHidden } }
    }

    /// Add a section of the user's own. Returns its identifier.
    func addSection(after previous: String?) -> String {
        var id = ""
        edit(L("New Section")) { id = $0.addSection(L("New Section"), after: previous) }
        return id
    }

    func clearHistory() {
        let action = L("Clear History")
        edit(action) { $0.removedFromMostUsed = [] }
        let old = FrecencyStore.shared.clear()
        if !old.isEmpty { registerUndo(action) { $0.bringBack(old, action) } }
    }

    private func bringBack(_ history: [String: FrecencyStore.Record], _ action: String) {
        FrecencyStore.shared.restore(history)
        registerUndo(action) { $0.clearHistory() }
    }

    private func registerRestore(_ old: SidebarLayout, _ action: String) {
        let moved = moves.count
        registerUndo(action) { $0.restore(old, movedSince: moved, action) }
    }

    private func restore(_ old: SidebarLayout, movedSince moved: Int, _ action: String) {
        let now = layout
        layout = old
        for move in moves[moved...] { layout.follow(move.from, to: move.to) }
        // Opening and closing a section is looking around, not editing.
        for section in now.sections {
            layout.change(section: section.id) { $0.isCollapsed = section.isCollapsed }
        }
        layout.include(automatic: disks.map(\.path) + [SidebarLayout.trash])
        registerRestore(now, action)
        save()
        lookAgain()
    }

    private func registerUndo(_ action: String, _ undo: @escaping (SidebarStore) -> Void) {
        let manager = FileOperations.shared.undoManager
        manager.registerUndo(withTarget: self, handler: undo)
        if !manager.isUndoing, !manager.isRedoing { manager.setActionName(action) }
    }

    private func save() {
        if let data = try? JSONEncoder().encode(layout.forgetting(missing: missing)) {
            defaults.set(data, forKey: SidebarStore.layoutKey)
        }
        announce()
    }

    private func announce() { NotificationCenter.default.post(name: SidebarStore.changed, object: nil) }

    // MARK: Looking at the disk

    /// See which folders are still there and which are used most.
    @objc private func lookAgain() { look(forDisks: false) }
    /// After a visit: the folder that is opening comes first, and going through
    /// several in a row is one change.
    @objc private func lookSoon() {
        pendingLook?.cancel()
        let look = DispatchWorkItem { [weak self] in self?.lookAgain() }
        pendingLook = look
        DispatchQueue.main.asyncAfter(deadline: .now() + 2 * Motion.standard, execute: look)
    }

    /// Something changed in these folders, not by Found's own hand.
    func filesChanged(in folders: Set<String>) {
        let kept = layout.sections.lazy.flatMap(\.items).map(\.path) + ranking.prefix(60)
        if kept.contains(where: { folders.contains($0.parentFolder) }) { lookSoon() }
    }

    @objc private func lookForDisks() { look(forDisks: true) }

    private func look(forDisks: Bool) {
        // A look for disks is never dropped for a later one that skips them.
        if !forDisks { generation += 1 }
        let attempt = generation
        let records = FrecencyStore.shared.records
        let places = layout.sections.flatMap(\.items).map(\.path).filter { $0 != SidebarLayout.trash } + ToolbarFolders.all
        let known = known
        SidebarStore.queue.async { [weak self] in
            let ranking = FrecencyStore.mostUsed(in: records)
            // Far more than Most Used can show, with room for those already elsewhere.
            let news = known.look(at: Set(places + ranking.prefix(60)))
            let disks = forDisks ? SidebarStore.findDisks() : nil
            DispatchQueue.main.async {
                guard let self else { return }
                var isNews = false
                if let disks, disks != self.disks {
                    self.disks = disks
                    self.layout.include(automatic: disks.map(\.path))
                    isNews = true
                }
                if attempt == self.generation {
                    self.known.learn(news)
                    if !news.moved.isEmpty { return self.follow(news.moved) }
                    if ranking != self.ranking || news.missing != self.missing {
                        self.ranking = ranking
                        self.missing = news.missing
                        isNews = true
                    }
                }
                if isNews { self.announce() }
            }
        }
    }

    /// Folders were renamed or moved. Whatever keeps them by path keeps them.
    private func follow(_ moved: [String: String]) {
        // The ones furthest in first: a folder around them may have moved too.
        for (old, new) in moved.sorted(by: { $0.key.count > $1.key.count }) {
            moves.append((old, new))
            layout.follow(old, to: new)
            FrecencyStore.shared.follow(old, to: new)
            ToolbarFolders.follow(old, to: new)
        }
        ranking = FrecencyStore.mostUsed(in: FrecencyStore.shared.records)
        save()
        lookAgain()
    }

    private static func findDisks() -> [Disk] {
        var disks: [Disk] = []
        if SidebarLayout.cloud.itemExists {
            disks.append(Disk(path: SidebarLayout.cloud, name: "iCloud Drive", symbol: "icloud", isEjectable: false))
        }
        let keys: Set<URLResourceKey> = [
            .volumeIsEjectableKey, .volumeIsRemovableKey, .volumeIsLocalKey, .volumeLocalizedNameKey,
        ]
        let mounted = FileManager.default.mountedVolumeURLs(
            includingResourceValuesForKeys: Array(keys), options: .skipHiddenVolumes) ?? []
        for volume in mounted {
            let values = try? volume.resourceValues(forKeys: keys)
            let isLocal = values?.volumeIsLocal != false
            let ejectable = values?.volumeIsEjectable == true || values?.volumeIsRemovable == true || !isLocal
            disks.append(Disk(
                path: volume.path,
                name: values?.volumeLocalizedName ?? (volume.path == "/" ? "/" : volume.path.fileName),
                symbol: !isLocal ? "server.rack" : ejectable ? "externaldrive" : "internaldrive",
                isEjectable: ejectable && volume.path != "/"))
        }
        return disks
    }
}
