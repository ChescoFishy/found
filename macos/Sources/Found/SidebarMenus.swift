import AppKit

/// A menu item that knows what to do by itself.
final class ActionMenuItem: NSMenuItem {
    private let run: () -> Void

    init(_ title: String, isOn: Bool = false, isEnabled: Bool = true, _ run: @escaping () -> Void) {
        self.run = run
        super.init(title: title, action: #selector(runAction), keyEquivalent: "")
        state = isOn ? .on : .off
        // Without a target the menu itself turns the item off.
        target = isEnabled ? self : nil
        if !isEnabled { action = nil }
    }

    required init(coder: NSCoder) { fatalError() }

    @objc private func runAction() { run() }
}

extension NSMenu {
    @discardableResult
    func add(_ title: String, isOn: Bool = false, isEnabled: Bool = true, _ run: @escaping () -> Void) -> NSMenuItem {
        let item = ActionMenuItem(title, isOn: isOn, isEnabled: isEnabled, run)
        addItem(item)
        return item
    }

    func add(_ title: String, submenu fill: (NSMenu) -> Void) {
        let submenu = NSMenu(title: title)
        fill(submenu)
        guard submenu.numberOfItems > 0 else { return }
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = submenu
        addItem(item)
    }
}

/// Everything that can be done to the sidebar, also without dragging.
extension SidebarController: NSMenuDelegate {
    private var store: SidebarStore { .shared }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let node = outline.clickedRow < 0 ? nil : outline.item(atRow: outline.clickedRow)
        let section = node as? SidebarSectionNode ?? (node as? SidebarPlaceNode).flatMap(tree.section(of:))
        if let node = node as? SidebarPlaceNode, let section {
            section.section.id == SidebarLayout.Section.mostUsed
                ? addMostUsedItems(to: menu, for: node) : addItems(to: menu, for: node, in: section)
        } else if let node = node as? SidebarSectionNode {
            addItems(to: menu, for: node)
        }
        if menu.numberOfItems > 0 { menu.addItem(.separator()) }
        menu.add(L("New Section")) { [weak self] in
            self?.addSection(after: section?.section.id)
        }
        menu.add(L("Sections")) { menu in
            for section in store.all {
                menu.add(section.title, isOn: !section.isHidden) { [store] in
                    store.setHidden(!section.isHidden, section: section.id)
                }
            }
        }
        menu.add(L("Icon Size")) { menu in
            for size in Style.SidebarSize.allCases {
                menu.add(size.title, isOn: size == store.layout.iconSize) { [store] in
                    store.edit(L("Icon Size")) { $0.iconSize = size }
                }
            }
        }
        menu.addItem(.separator())
        menu.add(L("Edit Sidebar…")) { [weak self] in self?.edit(nil) }
    }

    private func addItems(to menu: NSMenu, for node: SidebarPlaceNode, in section: SidebarSectionNode) {
        let place = node.place
        menu.add(L("Open in New Tab")) { [weak self] in self?.onOpenTab?(place.path) }
        if place.path == SidebarLayout.trash {
            menu.add(L("Empty Trash…")) { FileOperations.shared.emptyTrash() }
        }
        if place.isEjectable { menu.add(L("Eject")) { SidebarController.eject(place.path) } }
        menu.addItem(.separator())
        menu.add(L("Rename…")) { [weak self] in self?.rename(node) }
        menu.add(L("Icon and Color…")) { [weak self] in self?.showLook(of: node) }
        menu.add(L("Move To")) { menu in
            for other in store.all where other.id != section.section.id && other.id != SidebarLayout.Section.mostUsed {
                menu.add(other.title) { [store] in
                    store.edit(L("Move in Sidebar")) { $0.place([place.path], in: other.id) }
                }
            }
        }
        let paths = section.places.map(\.place.path)
        let index = paths.firstIndex(of: place.path)!
        addMoves(to: menu, index: index, among: paths) { [store] next in
            store.edit(L("Move in Sidebar")) { $0.place([place.path], in: section.section.id, before: next) }
        }
        menu.addItem(.separator())
        menu.add(L("Remove from Sidebar")) { [store] in
            store.edit(L("Remove from Sidebar")) { $0.remove(place.path) }
        }
    }

    private func addMostUsedItems(to menu: NSMenu, for node: SidebarPlaceNode) {
        let path = node.place.path
        menu.add(L("Open in New Tab")) { [weak self] in self?.onOpenTab?(path) }
        menu.addItem(.separator())
        menu.add(L("Pin to Favorites")) { [store] in store.pin([path], action: L("Pin to Favorites")) }
        menu.add(L("Remove from Most Used")) { [store] in
            store.edit(L("Remove from Most Used")) { $0.removedFromMostUsed.append(path) }
        }
        menu.addItem(.separator())
        addMostUsedOptions(to: menu)
    }

    private func addMostUsedOptions(to menu: NSMenu) {
        menu.add(L("Number of Folders")) { menu in
            for count in SidebarLayout.mostUsedCounts {
                menu.add("\(count)", isOn: count == store.layout.mostUsedCount) { [store] in
                    store.edit(L("Number of Folders")) { $0.mostUsedCount = count }
                }
            }
        }
        if !store.layout.removedFromMostUsed.isEmpty {
            menu.add(L("Show Removed Folders Again")) { [store] in
                store.edit(L("Show Removed Folders Again")) { $0.removedFromMostUsed = [] }
            }
        }
        menu.add(L("Clear History")) { [store] in store.clearHistory() }
    }

    private func addItems(to menu: NSMenu, for node: SidebarSectionNode) {
        let section = node.section
        menu.add(L("Rename…")) { [weak self] in self?.rename(node) }
        if section.id == SidebarLayout.Section.mostUsed {
            addMostUsedOptions(to: menu)
        } else {
            // The folder you are in is usually the one you want to keep at hand.
            let folder = current
            if store.layout.item(folder)?.isHidden != false {
                menu.add(L("Add “%@”", SidebarController.quickName(for: folder))) { [store] in
                    store.add([folder], to: section.id)
                }
            }
            menu.add(L("Add Folder…")) { [weak self] in
                guard let window = self?.view.window else { return }
                SidebarController.chooseFolders(on: window) { SidebarStore.shared.add($0, to: section.id) }
            }
        }
        menu.addItem(.separator())
        let ids = tree.sections.map(\.section.id)
        addMoves(to: menu, index: ids.firstIndex(of: section.id)!, among: ids) { [store] next in
            store.edit(L("Move Section")) { $0.moveSection(section.id, before: next) }
        }
        menu.addItem(.separator())
        menu.add(L("Hide Section")) { [store] in store.setHidden(true, section: section.id) }
        if store.layout.sections.first(where: { $0.id == section.id })?.isBuiltIn == false {
            menu.add(L("Remove Section")) { [store] in
                store.edit(L("Remove Section")) { $0.removeSection(section.id) }
            }
        }
    }

    /// Reordering without a mouse. `move` gets what the moved one goes in front of.
    private func addMoves(to menu: NSMenu, index: Int, among ids: [String], _ move: @escaping (String?) -> Void) {
        menu.add(L("Move Up"), isEnabled: index > 0) { move(ids[index - 1]) }
        menu.add(L("Move Down"), isEnabled: index < ids.count - 1) {
            move(ids.dropFirst(index + 2).first)
        }
    }

    /// A new section starts with its name open for typing.
    private func addSection(after previous: String?) {
        let id = store.addSection(after: previous)
        guard let node = tree.sections.first(where: { $0.section.id == id }) else { return }
        outline.scrollRowToVisible(outline.row(forItem: node))
        outline.layoutSubtreeIfNeeded()
        rename(node)
    }

    static func chooseFolders(on window: NSWindow, then add: @escaping ([String]) -> Void) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = true
        panel.prompt = L("Add")
        panel.beginSheetModal(for: window) { response in
            if response == .OK { add(panel.urls.map(\.path)) }
        }
    }

    private static func eject(_ path: String) {
        FileManager.default.unmountVolume(at: path.fileURL, options: [.allPartitionsAndEjectDisk]) { error in
            guard let error else { return }
            DispatchQueue.main.async { NSAlert(error: error).runModal() }
        }
    }
}

extension Style.SidebarSize {
    var title: String {
        switch self {
        case .small: L("Small")
        case .medium: L("Medium")
        case .large: L("Large")
        }
    }
}
