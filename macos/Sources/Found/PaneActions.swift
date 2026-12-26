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
        folders.dropFirst().forEach { host?.openTab($0, inBackground: true) }
    }

    /// A double click. With ⌘ a folder opens in a new tab, as in Finder; a
    /// single ⌘-click is taken, it adds to the selection.
    func open(_ clicked: FileItem?) {
        let wantsTab = NSApp.currentEvent?.modifierFlags.contains(.command) == true
        if !(wantsTab && openTab(for: clicked)) { openSelection(nil) }
    }

    /// Returns false if this is not a folder.
    @discardableResult
    func openTab(for item: FileItem?) -> Bool {
        guard let item, !item.isPackage else { return false }
        let real = PaneController.resolve(item)
        guard real.isFolder else { return false }
        host?.openTab(real)
        return true
    }

    /// Follow links and Finder aliases to what they stand for.
    private static func resolve(_ item: FileItem) -> String {
        if item.entry.isSymlink { return item.url.resolvingSymlinksInPath().path }
        let isAlias = try? item.url.resourceValues(forKeys: [.isAliasFileKey]).isAliasFile
        guard isAlias == true, let original = try? URL(resolvingAliasFileAt: item.url) else { return item.path }
        return original.path
    }

    @objc func openInNewTab(_ sender: Any?) {
        for (index, item) in selection.filter(\.isFolder).enumerated() {
            host?.openTab(item.path, inBackground: index > 0)
        }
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

    private func visit(_ place: PathText.Place) {
        place.isFolder ? go(to: place.path) : go(to: place.path.parentFolder, selecting: [place.path])
    }

    @objc func editPath(_ sender: Any?) {
        bar.editPath(go: { [weak self] in self?.visit($0) }, end: { [weak self] hadFocus in
            if hadFocus { self?.focus() }
        })
    }

    @objc func goToCopiedPath(_ sender: Any?) {
        guard let text = Clipboard.text else { return }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let place = PathText.place(in: text)
            DispatchQueue.main.async {
                guard let self else { return }
                if let place { return self.visit(place) }
                NSSound.beep()
                self.announce(L("What was copied is not the path of anything here"), symbol: "questionmark.folder")
            }
        }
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

    /// Into the folder the menu was opened on, instead of the one on show.
    @objc func pasteInto(_ sender: NSMenuItem) {
        if let folder = sender.representedObject as? String { paste(into: folder, move: false) }
    }

    private func paste(move: Bool) {
        // In columns the selected folder is where things go, but if that is
        // the one that was copied, the copy belongs next to it.
        let place = target
        paste(into: Clipboard.paths.contains(place) ? place.parentFolder : place, move: move)
    }

    private func paste(into place: String, move: Bool) {
        Clipboard.check()
        let wasCut = Clipboard.isMove
        let pasted = Clipboard.current
        receive(Clipboard.paths, in: place, move: move || wasCut) {
            if wasCut { Clipboard.finishMove(of: pasted) }
        }
    }

    /// Bring files here and say so.
    func receive(_ sources: [String], in place: String, move: Bool, then done: (() -> Void)? = nil) {
        guard !sources.isEmpty else { return }
        FileOperations.shared.transfer(sources, to: place, move: move) { [weak self] made in
            done?()
            self?.show(made, in: place)
            guard !made.isEmpty else { return }
            if place == self?.target || place == self?.folder {
                self?.announceArrival(of: made.count, moved: move)
            } else {
                self?.announce(
                    L(move ? "Moved %1$@ to “%2$@”" : "Copied %1$@ to “%2$@”",
                      Format.count(made.count), SidebarController.quickName(for: place)),
                    symbol: "checkmark.circle")
            }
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
        SidebarStore.shared.pin(selection.filter(\.isFolder).map(\.path), action: L("Add to Sidebar"))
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
            Clipboard.check()
            return !isSearching && Clipboard.files != nil
        case #selector(pasteInto): return Clipboard.files != nil
        case #selector(editPath), #selector(openFolderInTab), #selector(copyFolderPath): return true
        case #selector(goToCopiedPath):
            switch Clipboard.copiedPath {
            case .none: item.toolTip = nil; return false
            case .perhaps: item.toolTip = nil; return true
            case .known(let place): item.toolTip = place.path; return true
            }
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

    // MARK: Paths and pasting in menus

    /// For a step of the path bar.
    func pathMenu(for folder: String) -> NSMenu {
        let menu = NSMenu()
        func add(_ title: String, _ action: Selector) {
            let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
            item.target = self
            item.representedObject = folder
        }
        add(L("Edit Path"), #selector(editPath))
        addGoToCopiedPath(to: menu)
        menu.addItem(.separator())
        add(L("Open in New Tab"), #selector(openFolderInTab))
        add(L("Copy Path"), #selector(copyFolderPath))
        addPasteInto(folder, to: menu)
        return menu
    }

    @objc func openFolderInTab(_ sender: NSMenuItem) {
        if let folder = sender.representedObject as? String { host?.openTab(folder) }
    }

    @objc func copyFolderPath(_ sender: NSMenuItem) {
        guard let folder = sender.representedObject as? String else { return }
        Clipboard.put(folder)
        announce(L("Path copied"), symbol: "doc.on.doc")
    }

    private func addPasteInto(_ folder: String, to menu: NSMenu) {
        Clipboard.check()
        guard Clipboard.files != nil else { return }
        let name = Clipboard.shortened(SidebarController.quickName(for: folder))
        let item = menu.addItem(withTitle: L("Paste into “%@”", name), action: #selector(pasteInto), keyEquivalent: "")
        item.target = self
        item.representedObject = folder
    }

    /// Only when that is what was copied: most of the time it is not.
    private func addGoToCopiedPath(to menu: NSMenu) {
        if case .none = Clipboard.copiedPath { return }
        menu.addItem(withTitle: L("Go to Copied Path"), action: #selector(goToCopiedPath), keyEquivalent: "").target = self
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
            Clipboard.check()
            add(Clipboard.pasteTitle, #selector(paste(_:)))
            menu.addItem(.separator())
            addGoToCopiedPath(to: menu)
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
        if chosen.count == 1, chosen[0].isFolder { addPasteInto(chosen[0].path, to: menu) }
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
