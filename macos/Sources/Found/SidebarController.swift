import AppKit

/// Favorites, places and disks.
final class SidebarController: NSViewController, NSOutlineViewDataSource, NSOutlineViewDelegate {
    var onGo: ((String) -> Void)?
    var onOpenTab: ((String) -> Void)?

    private final class Section: NSObject {
        let title: String
        var places: [Place]
        init(_ title: String, _ places: [Place]) {
            self.title = title
            self.places = places
        }
    }

    private final class Place: NSObject {
        let path: String
        let name: String
        let symbol: String
        let isEjectable: Bool
        init(_ path: String, name: String? = nil, symbol: String, isEjectable: Bool = false) {
            self.path = path
            self.name = name ?? (path == "/" ? "/" : FileItem.shown(path.fileName))
            self.symbol = symbol
            self.isEjectable = isEjectable
        }
    }

    private let outline = NSOutlineView()
    private var sections: [Section] = []
    private var current = ""
    private var isUpdating = false
    private var rebuildGeneration = 0
    /// The row size the system picked for this list, which follows its settings.
    private var ownRowSize = NSTableView.RowSizeStyle.default
    private var ownRowHeight: CGFloat = 0
    private var ownHighlight = NSTableView.SelectionHighlightStyle.regular
    private static let sidebarQueue = DispatchQueue(label: "found.sidebar", qos: .userInitiated)
    private static var cachedVolumes: [(path: String, name: String, symbol: String, isEjectable: Bool)] = []

    static var mountedVolumes: [(path: String, name: String)] {
        cachedVolumes.map { ($0.path, $0.name) }
    }

    override func loadView() {
        let column = NSTableColumn(identifier: .init("place"))
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .sourceList
        outline.floatsGroupRows = false
        outline.dataSource = self
        outline.delegate = self
        outline.registerForDraggedTypes([.fileURL])
        outline.setDraggingSourceOperationMask([.move], forLocal: true)
        let menu = NSMenu()
        menu.delegate = self
        outline.menu = menu
        let scroll = NSScrollView()
        scroll.documentView = outline
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        // The system's sidebar paints over a scroll view's own background.
        view = Surface()
        scroll.frame = view.bounds
        scroll.autoresizingMask = [.width, .height]
        view.addSubview(scroll)
        (ownRowSize, ownRowHeight) = (outline.rowSizeStyle, outline.rowHeight)
        ownHighlight = outline.selectionHighlightStyle
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)

        NotificationCenter.default.addObserver(
            self, selector: #selector(rebuild), name: Preferences.changed, object: nil)
        for change in [NSWorkspace.didMountNotification, NSWorkspace.didUnmountNotification, NSWorkspace.didRenameVolumeNotification] {
            NSWorkspace.shared.notificationCenter.addObserver(
                self, selector: #selector(rebuild), name: change, object: nil)
        }
        rebuild()
    }

    private func dress() {
        let look = Style.look
        let height = look.theme.sidebar.rowHeight
        if look.isSystem || height == 0 {
            outline.rowSizeStyle = ownRowSize
            outline.rowHeight = ownRowHeight
        } else {
            outline.rowSizeStyle = .custom
            outline.rowHeight = height
        }
        // The system paints a source list's selection itself, in its own
        // colors; a theme's rows do it instead.
        outline.selectionHighlightStyle = look.isSystem ? ownHighlight : .none
        (view as? Surface)?.fill = look.sidebar
    }

    @objc private func restyle() {
        dress()
        outline.reloadData()
        outline.expandItem(nil, expandChildren: true)
        highlight(current)
    }

    func outlineView(_ outlineView: NSOutlineView, rowViewForItem item: Any) -> NSTableRowView? {
        Style.look.isSystem ? nil : SidebarRowView()
    }

    @objc private func rebuild() {
        rebuildGeneration += 1
        let gen = rebuildGeneration
        let rawFavorites = Preferences.favorites

        // Populate immediately with zero blocking disk/volume calls so the first window appears fast.
        if sections.isEmpty {
            let quickFavs = rawFavorites.filter(\.itemExists).map {
                Place($0, name: SidebarController.quickName(for: $0), symbol: SidebarController.symbol(for: $0))
            }
            let quickPlaces = SidebarController.cachedVolumes.map {
                Place($0.path, name: $0.name, symbol: $0.symbol, isEjectable: $0.isEjectable)
            } + [Place(FileOperations.trashFolder, name: L("Trash"), symbol: "trash")]
            sections = [Section(L("Favorites"), quickFavs), Section(L("Locations"), quickPlaces)]
            outline.reloadData()
            outline.expandItem(nil, expandChildren: true)
            highlight(current)
        }

        // Load mounted volumes and localized names off the main thread.
        SidebarController.sidebarQueue.async { [weak self] in
            let favorites = rawFavorites.filter(\.itemExists).map { path -> (String, String, String) in
                (path, SidebarController.quickName(for: path), SidebarController.symbol(for: path))
            }
            var volumes: [(path: String, name: String, symbol: String, isEjectable: Bool)] = []
            let cloud = NSHomeDirectory().appending(name: "Library/Mobile Documents/com~apple~CloudDocs")
            if cloud.itemExists {
                volumes.append((cloud, "iCloud Drive", "icloud", false))
            }
            let keys: Set<URLResourceKey> = [.volumeIsEjectableKey, .volumeIsRemovableKey, .volumeIsLocalKey, .volumeLocalizedNameKey]
            let mounted = FileManager.default.mountedVolumeURLs(
                includingResourceValuesForKeys: Array(keys), options: .skipHiddenVolumes) ?? []
            for volume in mounted {
                let values = try? volume.resourceValues(forKeys: keys)
                let isLocal = values?.volumeIsLocal != false
                let ejectable = values?.volumeIsEjectable == true || values?.volumeIsRemovable == true || !isLocal
                let name = values?.volumeLocalizedName ?? (volume.path == "/" ? "/" : volume.path.fileName)
                volumes.append((
                    volume.path, name,
                    !isLocal ? "server.rack" : ejectable ? "externaldrive" : "internaldrive",
                    ejectable && volume.path != "/"))
            }
            DispatchQueue.main.async {
                SidebarController.cachedVolumes = volumes
                guard let self, self.rebuildGeneration == gen else { return }
                let favItems = favorites.map { Place($0.0, name: $0.1, symbol: $0.2) }
                let placeItems = volumes.map {
                    Place($0.path, name: $0.name, symbol: $0.symbol, isEjectable: $0.isEjectable)
                } + [Place(FileOperations.trashFolder, name: L("Trash"), symbol: "trash")]
                self.sections = [Section(L("Favorites"), favItems), Section(L("Locations"), placeItems)]
                self.outline.reloadData()
                self.outline.expandItem(nil, expandChildren: true)
                self.highlight(self.current)
            }
        }
    }

    /// The name macOS shows for a well-known folder, without asking the disk.
    static func quickName(for path: String) -> String {
        let home = NSHomeDirectory()
        return switch path {
        case home: FileItem.shown(home.fileName)
        case "/Applications": L("Applications")
        case home + "/Desktop": L("Desktop")
        case home + "/Documents": L("Documents")
        case home + "/Downloads": L("Downloads")
        case home + "/Pictures": L("Pictures")
        case home + "/Movies": L("Movies")
        case home + "/Music": L("Music")
        default: path == "/" ? "/" : FileItem.shown(path.fileName)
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
        default: "folder"
        }
    }

    func highlight(_ path: String) {
        current = path
        isUpdating = true
        defer { isUpdating = false }
        let place = sections.flatMap(\.places).first { $0.path == path }
        let row = place.map { outline.row(forItem: $0) } ?? -1
        if row >= 0 {
            outline.selectRowIndexes([row], byExtendingSelection: false)
        } else {
            outline.deselectAll(nil)
        }
    }

    // MARK: Contents

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        guard let item else { return sections.count }
        return (item as? Section)?.places.count ?? 0
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        (item as? Section)?.places[index] ?? sections[index]
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool { item is Section }
    func outlineView(_ outlineView: NSOutlineView, isGroupItem item: Any) -> Bool { item is Section }
    func outlineView(_ outlineView: NSOutlineView, shouldSelectItem item: Any) -> Bool { item is Place }

    func outlineView(_ outlineView: NSOutlineView, viewFor column: NSTableColumn?, item: Any) -> NSView? {
        let place = item as? Place
        let identifier = NSUserInterfaceItemIdentifier((place == nil ? "section" : "place") + "\(Style.look.version)")
        let cell = outlineView.makeView(withIdentifier: identifier, owner: nil) as? PlaceCell
            ?? makeCell(identifier, withIcon: place != nil)
        cell.label.stringValue = place?.name ?? (item as! Section).title
        if let place {
            cell.imageView?.image = Style.look.isSystem
                ? NSImage(systemSymbolName: place.symbol, accessibilityDescription: nil) : Style.look.placeImage(place.symbol)
            cell.toolTip = place.path
        }
        return cell
    }

    private func makeCell(_ identifier: NSUserInterfaceItemIdentifier, withIcon: Bool) -> PlaceCell {
        let cell = PlaceCell()
        cell.identifier = identifier
        cell.isTitle = !withIcon
        let label = cell.label
        label.lineBreakMode = .byTruncatingTail
        label.translatesAutoresizingMaskIntoConstraints = false
        cell.addSubview(label)
        // The system sets the type of what it knows about; a theme brings its own.
        if Style.look.isSystem { cell.textField = label }
        var leading = cell.leadingAnchor
        if withIcon {
            let icon = Style.look.isSystem ? NSImageView() : PlainImageView()
            icon.translatesAutoresizingMaskIntoConstraints = false
            cell.addSubview(icon)
            cell.imageView = icon
            NSLayoutConstraint.activate([
                icon.leadingAnchor.constraint(equalTo: cell.leadingAnchor, constant: 2),
                icon.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
                icon.widthAnchor.constraint(equalToConstant: 20),
            ])
            leading = icon.trailingAnchor
        }
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leading, constant: withIcon ? 6 : 2),
            label.trailingAnchor.constraint(equalTo: cell.trailingAnchor, constant: -2),
            label.centerYAnchor.constraint(equalTo: cell.centerYAnchor),
        ])
        if !Style.look.isSystem { cell.dress() }
        return cell
    }

    func outlineViewSelectionDidChange(_ notification: Notification) {
        guard !isUpdating, let place = outline.item(atRow: outline.selectedRow) as? Place else { return }
        onGo?(place.path)
    }

    // MARK: Dragging: onto a place to move files there, between favorites to pin or reorder

    func outlineView(_ outlineView: NSOutlineView, pasteboardWriterForItem item: Any) -> NSPasteboardWriting? {
        guard let place = item as? Place, sections[0].places.contains(place) else { return nil }
        return place.path.fileURL as NSURL
    }

    func outlineView(
        _ outlineView: NSOutlineView, validateDrop info: NSDraggingInfo, proposedItem item: Any?, proposedChildIndex index: Int
    ) -> NSDragOperation {
        let paths = FileViewController.paths(on: info.draggingPasteboard)
        if index >= 0, item as? Section === sections[0] {
            let isReorder = info.draggingSource as? NSOutlineView === outline
            return paths.allSatisfy(\.isFolder) ? (isReorder ? .move : .link) : []
        }
        guard index < 0, let place = item as? Place, info.draggingSource as? NSOutlineView !== outline,
              !paths.contains(where: { place.path.isInside($0) || $0.parentFolder == place.path }) else { return [] }
        if place.path == FileOperations.trashFolder { return .move }
        return info.draggingSourceOperationMask == .copy ? .copy : .move
    }

    func outlineView(_ outlineView: NSOutlineView, acceptDrop info: NSDraggingInfo, item: Any?, childIndex index: Int) -> Bool {
        let paths = FileViewController.paths(on: info.draggingPasteboard)
        if index >= 0 {
            // Positions count what is on show; missing favorites stay at the end.
            var favorites = sections[0].places.map(\.path)
            let missing = Preferences.favorites.filter { !favorites.contains($0) }
            let before = favorites.prefix(index).filter { !paths.contains($0) }.count
            favorites.removeAll(where: paths.contains)
            favorites.insert(contentsOf: paths, at: before)
            Preferences.favorites = favorites + missing
            return true
        }
        guard let place = item as? Place else { return false }
        let copy = info.draggingSourceOperationMask == .copy
        DispatchQueue.main.async {
            if place.path == FileOperations.trashFolder {
                FileOperations.shared.trash(paths)
            } else {
                FileOperations.shared.transfer(paths, to: place.path, move: !copy)
            }
        }
        return true
    }
}

/// A picture in exactly its tint: the sidebar's material would blend it away.
private final class PlainImageView: NSImageView {
    override var allowsVibrancy: Bool { false }
}

/// A place or a section's title. In a theme it brings its own type and ink.
private final class PlaceCell: NSTableCellView, InkFollower {
    let label = NSTextField(labelWithString: "")
    var isTitle = false
    var isChosen = false { didSet { if isChosen != oldValue { dress() } } }

    func dress() {
        let look = Style.look
        label.font = isTitle ? look.sidebarHeaderFont : look.sidebarFont
        label.textColor = isChosen ? look.sidebarSelectionInk : isTitle ? look.sidebarInkSoft : look.sidebarInk
        imageView?.contentTintColor = isChosen ? look.sidebarSelectionInk : look.sidebarIcon
    }
}

extension SidebarController: NSMenuDelegate {
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        guard let place = outline.item(atRow: outline.clickedRow) as? Place else { return }
        func add(_ title: String, _ action: Selector) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.representedObject = place.path
        }
        add(L("Open in New Tab"), #selector(openTab))
        if place.path == FileOperations.trashFolder { add(L("Empty Trash…"), #selector(emptyTrash)) }
        if place.isEjectable { add(L("Eject"), #selector(eject)) }
        if sections[0].places.contains(place) { add(L("Remove from Sidebar"), #selector(removeFavorite)) }
    }

    @objc private func openTab(_ sender: NSMenuItem) { onOpenTab?(sender.representedObject as! String) }
    @objc private func emptyTrash() { FileOperations.shared.emptyTrash() }

    @objc private func removeFavorite(_ sender: NSMenuItem) {
        Preferences.favorites.removeAll { $0 == sender.representedObject as? String }
    }

    @objc private func eject(_ sender: NSMenuItem) {
        let url = (sender.representedObject as! String).fileURL
        FileManager.default.unmountVolume(at: url, options: [.allPartitionsAndEjectDisk]) { error in
            guard let error else { return }
            DispatchQueue.main.async { NSAlert(error: error).runModal() }
        }
    }
}
