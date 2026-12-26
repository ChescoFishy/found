import AppKit

/// Menu commands. They reach the active pane through the responder chain.
extension PaneController: NSMenuItemValidation {
    private var paths: [String] { selection.map(\.path) }

    // MARK: Opening

    @objc func openSelection(_ sender: Any?) {
        var folders: [String] = []
        var files: [URL] = []
        for item in selection {
            let real = PaneController.resolve(item)
            if item.isPackage || !real.isFolder { files.append(item.url) } else { folders.append(real) }
        }
        if !files.isEmpty { liftSelection(scale: 2.2) }
        files.forEach { NSWorkspace.shared.open($0) }
        guard let first = folders.first else { return }
        go(to: first)
        folders.dropFirst().forEach { host?.openTab($0) }
    }

    /// Follow links and Finder aliases to what they stand for.
    private static func resolve(_ item: FileItem) -> String {
        if item.entry.isSymlink { return item.url.resolvingSymlinksInPath().path }
        let isAlias = try? item.url.resourceValues(forKeys: [.isAliasFileKey]).isAliasFile
        guard isAlias == true, let original = try? URL(resolvingAliasFileAt: item.url) else { return item.path }
        return original.path
    }

    @objc func openInNewTab(_ sender: Any?) {
        selection.filter(\.isFolder).forEach { host?.openTab($0.path) }
    }

    @objc func openWith(_ sender: NSMenuItem) {
        guard let app = sender.representedObject as? URL else { return }
        NSWorkspace.shared.open(selection.map(\.url), withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
    }

    @objc func openInTerminal(_ sender: Any?) {
        guard let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.Terminal") else { return }
        NSWorkspace.shared.open([target.fileURL], withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
    }

    @objc func showInFolder(_ sender: Any?) {
        guard let path = paths.first else { return }
        go(to: path.parentFolder, selecting: [path])
    }

    // MARK: Going

    @objc func goBack(_ sender: Any?) { goBack() }
    @objc func goForward(_ sender: Any?) { goForward() }
    @objc func goUp(_ sender: Any?) {
        if folder != "/" { go(to: folder.parentFolder, selecting: [folder]) }
    }

    // MARK: Changing files

    @objc func newFolder(_ sender: Any?) { create(isFolder: true) }
    @objc func newFile(_ sender: Any?) { create(isFolder: false) }

    private func create(isFolder: Bool) {
        let place = target
        guard let path = FileOperations.shared.create(in: place, isFolder: isFolder) else { return }
        load(place, movingRows: false) { [weak self] in
            guard let self, let item = self.store.items(in: place)?.first(where: { $0.path == path }) else { return }
            self.select([path])
            self.beginRenaming(item)
        }
    }

    @objc func renameSelection(_ sender: Any?) {
        let chosen = selection
        if chosen.count == 1 {
            beginRenaming(chosen[0])
        } else if chosen.count > 1 {
            beginBatchRenaming(chosen)
        }
    }

    @objc func duplicateSelection(_ sender: Any?) {
        guard let folder = paths.first?.parentFolder else { return }
        FileOperations.shared.duplicate(paths) { [weak self] in
            self?.show($0, in: folder)
            self?.announce(L("Duplicated %@", Format.count($0.count)), symbol: "plus.square.on.square")
        }
    }

    @objc func compressSelection(_ sender: Any?) {
        guard let folder = paths.first?.parentFolder else { return }
        FileOperations.shared.compress(paths) { [weak self] in
            self?.show($0, in: folder)
            self?.announce(L("Compressed"), symbol: "archivebox")
        }
    }

    @objc func moveToTrash(_ sender: Any?) {
        let folders = Set(paths.map(\.parentFolder))
        FileOperations.shared.trash(paths) { [weak self] trashed in
            self?.removed(from: folders)
            if !trashed.isEmpty {
                self?.announce(L("Moved %@ to the Trash", Format.count(trashed.count)), symbol: "trash")
            }
        }
    }

    @objc func deleteForever(_ sender: Any?) {
        let folders = Set(paths.map(\.parentFolder))
        FileOperations.shared.deleteForever(paths) { [weak self] _ in self?.removed(from: folders) }
    }

    private func removed(from folders: Set<String>) {
        if isSearching { return refreshSearch() }
        folders.filter { store.items(in: $0) != nil }.forEach { load($0) }
    }

    // MARK: Clipboard

    @objc func copy(_ sender: Any?) { putOnPasteboard(cut: false) }
    @objc func cut(_ sender: Any?) { putOnPasteboard(cut: true) }
    @objc func paste(_ sender: Any?) { paste(move: false) }
    @objc func pasteMoving(_ sender: Any?) { paste(move: true) }

    private func putOnPasteboard(cut: Bool) {
        let chosen = selection
        guard !chosen.isEmpty else { return }
        Clipboard.put(chosen, cut: cut)
        if !cut { liftSelection(scale: 1.5) }
        announce(L(cut ? "%@ ready to move" : "Copied %@", Format.count(chosen.count)), symbol: cut ? "scissors" : "doc.on.doc")
    }

    private func paste(move: Bool) {
        let wasCut = Clipboard.isMove
        let sources = Clipboard.paths
        guard !sources.isEmpty else { return }
        let place = target
        let moves = move || wasCut
        FileOperations.shared.transfer(sources, to: place, move: moves) { [weak self] made in
            if wasCut { Clipboard.finishMove() }
            self?.show(made, in: place)
            if !made.isEmpty { self?.announceArrival(of: made.count, moved: moves) }
        }
    }

    private func announceArrival(of count: Int, moved: Bool) {
        announce(L(moved ? "Moved %@ here" : "Copied %@ here", Format.count(count)), symbol: "checkmark.circle")
    }

    @objc func copyPath(_ sender: Any?) {
        Clipboard.put(paths.isEmpty ? target : paths.joined(separator: "\n"))
        announce(L("Path copied"), symbol: "doc.on.doc")
    }

    @objc func copyToOtherPane(_ sender: Any?) { sendToOtherPane(move: false) }
    @objc func moveToOtherPane(_ sender: Any?) { sendToOtherPane(move: true) }

    private func sendToOtherPane(move: Bool) {
        guard let other = host?.otherPane(than: self) else { return }
        let place = other.target
        send(Set(paths), to: other.contentArea)
        FileOperations.shared.transfer(paths, to: place, move: move) { made in
            other.show(made, in: place)
            if !made.isEmpty { other.announceArrival(of: made.count, moved: move) }
        }
    }

    @objc func addToFavorites(_ sender: Any?) {
        let folders = selection.filter(\.isFolder).map(\.path)
        Preferences.favorites += folders.filter { !Preferences.favorites.contains($0) }
    }

    // MARK: Finder tags

    @objc func toggleTag(_ sender: NSMenuItem) {
        guard let color = FinderTagColor(rawValue: sender.tag) else { return }
        FileOperations.shared.toggleTag(color, on: paths)
    }

    @objc func clearTags(_ sender: Any?) {
        FileOperations.shared.clearTags(on: paths)
    }

    // MARK: Shelf

    @objc func addToShelf(_ sender: Any?) {
        ShelfStore.shared.add(paths)
        view.layoutSubtreeIfNeeded()
        send(Set(paths), to: shelfBar.landing)
    }

    @objc func copyShelfHere(_ sender: Any?) { transferShelf(move: false) }
    @objc func moveShelfHere(_ sender: Any?) { transferShelf(move: true) }

    @objc func clearShelf(_ sender: Any?) {
        ShelfStore.shared.clear()
    }

    private func transferShelf(move: Bool) {
        guard !isSearching else { return }
        ShelfStore.shared.pruneMissing()
        let sources = ShelfStore.shared.paths
        guard !sources.isEmpty else { return }
        let place = target
        FileOperations.shared.transfer(sources, to: place, move: move) { [weak self] made in
            if move {
                ShelfStore.shared.remove(paths: Set(sources.filter { !$0.itemExists }))
            }
            self?.show(made, in: place)
            if !made.isEmpty { self?.announceArrival(of: made.count, moved: move) }
        }
    }

    // MARK: View options (the menu item's tag says which)

    @objc func changeViewMode(_ sender: NSMenuItem) {
        ViewMode(rawValue: sender.tag).map(setViewMode)
    }

    private static let iconSteps: [CGFloat] = [40, 56, 72, 96, 128, 160, 200]

    @objc func makeIconsLarger(_ sender: Any?) {
        if let next = PaneController.iconSteps.first(where: { $0 > options.iconSize }) { changeOptions { $0.iconSize = next } }
    }

    @objc func makeIconsSmaller(_ sender: Any?) {
        if let next = PaneController.iconSteps.last(where: { $0 < options.iconSize }) { changeOptions { $0.iconSize = next } }
    }

    @objc func changeOrder(_ sender: NSMenuItem) {
        guard let key = Core.Order.Key(rawValue: UInt32(sender.tag)) else { return }
        var order = options.order
        order.ascending = key == order.key ? !order.ascending : key == .name || key == .kind
        order.key = key
        setOrder(order)
    }

    @objc func toggleFoldersFirst(_ sender: Any?) { changeOptions { $0.order.foldersFirst.toggle() } }
    @objc func toggleHidden(_ sender: Any?) { ViewSettings.shared.toggleHidden(in: folder) }
    @objc func showViewOptions(_ sender: Any?) { bar.viewOptions.showOptions(of: folder) }

    // MARK: Menus

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        validate(item, whileTyping: view.window?.firstResponder is NSText)
    }

    /// Whether a command can be used now. The toolbar asks this too.
    func validate(_ item: NSMenuItem, whileTyping isTyping: Bool) -> Bool {
        switch item.action {
        case #selector(changeViewMode):
            item.state = item.tag == viewMode.rawValue ? .on : .off
            return true
        case #selector(changeOrder):
            item.state = item.tag == Int(options.order.key.rawValue) ? .on : .off
            return true
        case #selector(toggleFoldersFirst):
            item.state = options.order.foldersFirst ? .on : .off
            return true
        case #selector(toggleHidden):
            item.state = options.showsHidden ? .on : .off
            return true
        case #selector(showViewOptions): return true
        case #selector(goBack(_:)): return canGoBack
        case #selector(goForward(_:)): return canGoForward
        case #selector(makeIconsLarger):
            return viewMode == .icons && !isSearching && options.iconSize < ViewOptions.iconSizes.upperBound
        case #selector(makeIconsSmaller):
            return viewMode == .icons && !isSearching && options.iconSize > ViewOptions.iconSizes.lowerBound
        default: break
        }
        // While a name is being typed, ⌘⌫ and friends belong to the text.
        if isTyping { return false }
        let count = selectionCount
        switch item.action {
        case #selector(goUp): return folder != "/"
        case #selector(newFolder), #selector(newFile): return !isSearching
        case #selector(paste(_:)), #selector(pasteMoving):
            return !isSearching && Clipboard.hasFiles
        case #selector(copyPath), #selector(openInTerminal): return true
        case #selector(renameSelection): return count >= 1
        case #selector(toggleTag(_:)):
            guard count > 0 else { item.state = .off; return false }
            let chosen = selection
            // Reflect tag state from already-loaded caches without blocking the main thread.
            let known = chosen.compactMap { FinderTags.shared.cached(for: $0) }
            if known.count == chosen.count {
                let withColor = known.filter { $0.contains(where: { $0.colorIndex == item.tag }) }.count
                item.state = withColor == 0 ? .off : (withColor == chosen.count ? .on : .mixed)
            } else {
                item.state = .off
            }
            return true
        case #selector(clearTags(_:)): return count > 0
        case #selector(addToShelf(_:)): return count > 0
        case #selector(copyShelfHere(_:)), #selector(moveShelfHere(_:)):
            return !isSearching && !ShelfStore.shared.isEmpty
        case #selector(clearShelf(_:)): return !ShelfStore.shared.isEmpty
        case #selector(compressSelection):
            guard count > 0 else { return false }
            let chosen = selection
            let firstParent = chosen[0].path.parentFolder
            return chosen.allSatisfy { $0.path.parentFolder == firstParent }
        case #selector(duplicateSelection): return count > 0 && !isSearching
        case #selector(openInNewTab), #selector(addToFavorites):
            return count > 0 && selection.contains(where: \.isFolder)
        case #selector(copyToOtherPane), #selector(moveToOtherPane):
            return count > 0 && host?.otherPane(than: self) != nil
        default: return count > 0
        }
    }

    func contextMenu() -> NSMenu {
        let menu = NSMenu()
        func add(_ title: String, _ action: Selector) {
            menu.addItem(withTitle: title, action: action, keyEquivalent: "").target = self
        }
        let chosen = selection
        guard !chosen.isEmpty else {
            add(L("New Folder"), #selector(newFolder))
            add(L("New File"), #selector(newFile))
            menu.addItem(.separator())
            add(L("Paste"), #selector(paste(_:)))
            menu.addItem(.separator())
            add(L("Copy Path"), #selector(copyPath))
            add(L("Open in Terminal"), #selector(openInTerminal))
            menu.addItem(.separator())
            menu.addItem(MainMenu.sortItem())
            add(L("View Options for This Folder…"), #selector(showViewOptions))
            return menu
        }

        add(L("Open"), #selector(openSelection))
        if chosen.contains(where: \.isFolder) {
            add(L("Open in New Tab"), #selector(openInNewTab))
        } else if let item = openWithItem(chosen[0].url) {
            menu.addItem(item)
        }
        if isSearching { add(L("Show in Its Folder"), #selector(showInFolder)) }
        menu.addItem(.separator())
        add(L("Move to Trash"), #selector(moveToTrash))
        menu.addItem(.separator())
        add(L("Rename"), #selector(renameSelection))
        add(L("Duplicate"), #selector(duplicateSelection))
        add(L("Compress"), #selector(compressSelection))
        add(L("Quick Look"), #selector(togglePreview))
        menu.addItem(MainMenu.tagsItem(target: self, selection: chosen))
        menu.addItem(.separator())
        add(L("Cut"), #selector(cut(_:)))
        add(L("Copy"), #selector(copy(_:)))
        add(L("Copy Path"), #selector(copyPath))
        add(L("Add to Shelf"), #selector(addToShelf(_:)))
        if host?.otherPane(than: self) != nil {
            menu.addItem(.separator())
            add(L("Copy to Other Pane"), #selector(copyToOtherPane))
            add(L("Move to Other Pane"), #selector(moveToOtherPane))
        }
        menu.addItem(.separator())
        if chosen.contains(where: \.isFolder) { add(L("Add to Sidebar"), #selector(addToFavorites)) }
        menu.addItem(NSSharingServicePicker(items: chosen.map(\.url)).standardShareMenuItem)
        return menu
    }

    private func openWithItem(_ url: URL) -> NSMenuItem? {
        let preferred = NSWorkspace.shared.urlForApplication(toOpen: url)
        var apps = NSWorkspace.shared.urlsForApplications(toOpen: url).filter { $0 != preferred }
            .sorted { $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending }
        if let preferred { apps.insert(preferred, at: 0) }
        guard !apps.isEmpty else { return nil }
        let submenu = NSMenu()
        for (index, app) in apps.prefix(20).enumerated() {
            let name = FileManager.default.displayName(atPath: app.path)
            let item = submenu.addItem(
                withTitle: index == 0 && preferred != nil ? L("%@ (default)", name) : name,
                action: #selector(openWith), keyEquivalent: "")
            item.target = self
            item.representedObject = app
            item.image = NSWorkspace.shared.icon(forFile: app.path)
            item.image?.size = NSSize(width: 16, height: 16)
        }
        let item = NSMenuItem(title: L("Open With"), action: nil, keyEquivalent: "")
        item.submenu = submenu
        return item
    }
}
