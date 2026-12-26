import AppKit

/// A section or a place in an outline. The same instance stays for as long as
/// the thing it stands for does, as the outline expects.
final class SidebarSectionNode: NSObject {
    fileprivate(set) var section: SidebarSection
    fileprivate(set) var places: [SidebarPlaceNode]
    fileprivate init(_ section: SidebarSection) {
        self.section = section
        places = section.places.map(SidebarPlaceNode.init)
    }
}

final class SidebarPlaceNode: NSObject {
    fileprivate(set) var place: SidebarPlace
    fileprivate init(_ place: SidebarPlace) { self.place = place }
}

/// The sections and places of an outline, how they change, and dragging them
/// around. The sidebar and the Edit Sidebar sheet each have one.
final class SidebarTree: NSObject, NSOutlineViewDataSource {
    private static let placeType = NSPasteboard.PasteboardType("app.found.sidebar.place")
    private static let sectionType = NSPasteboard.PasteboardType("app.found.sidebar.section")

    private let outline: NSOutlineView
    private(set) var sections: [SidebarSectionNode] = []
    /// Bring a cell that is already on screen up to date with its node.
    var refresh: ((NSObject) -> Void)?
    /// Whether files can be dropped onto a place, to move them there.
    var takesFiles = false
    /// Set while the outline changes by itself, not by the user's hand.
    private(set) var isUpdating = false
    /// Whether the folders of the current drag could all go in the sidebar.
    /// Asking the disk again for every move of the pointer would make it stutter.
    private var checkedDrag: (number: Int, isFolders: Bool)?

    init(_ outline: NSOutlineView) {
        self.outline = outline
        super.init()
        outline.dataSource = self
        outline.registerForDraggedTypes([SidebarTree.placeType, SidebarTree.sectionType, .fileURL])
        outline.setDraggingSourceOperationMask([.move], forLocal: true)
    }

    // MARK: Showing

    func show(_ new: [SidebarSection]) {
        guard new != sections.map(\.section) else { return }
        isUpdating = true
        defer { isUpdating = false }
        let old = sections.map(\.section)
        if old.map(\.id) != new.map(\.id) {
            let known = Dictionary(uniqueKeysWithValues: sections.map { ($0.section.id, $0) })
            sections = new.map { section in
                guard let node = known[section.id] else { return SidebarSectionNode(section) }
                _ = update(node, to: section)
                return node
            }
            outline.reloadData()
            if !old.isEmpty { Motion.crossFade(outline) }
        } else {
            changeRows(to: new)
        }
        for node in sections where outline.isItemExpanded(node) == node.section.isCollapsed {
            node.section.isCollapsed ? outline.collapseItem(node) : outline.expandItem(node)
        }
    }

    private func changeRows(to new: [SidebarSection]) {
        var changed: [NSObject] = []
        var needsReload = false
        let animated = outline.window != nil
        Motion.changeRows(animated: animated) {
            outline.beginUpdates()
            for (node, section) in zip(sections, new) {
                if node.section.title != section.title || node.section.isHidden != section.isHidden { changed.append(node) }
                let diff = update(node, to: section)
                changed += diff.updates.map { node.places[$0] }
                // A closed section has no rows to change, but must count again.
                if diff.shouldReloadAll || !outline.isItemExpanded(node) {
                    needsReload = needsReload || !diff.isEmpty
                    continue
                }
                outline.removeItems(at: diff.removals, inParent: node, withAnimation: animated ? Motion.rowsOut : [])
                for move in diff.tableMoves {
                    outline.moveItem(at: move.from, inParent: node, to: move.to, inParent: node)
                }
                outline.insertItems(at: diff.insertions, inParent: node, withAnimation: animated ? Motion.rowsIn : [])
            }
            outline.endUpdates()
        }
        needsReload ? reload() : changed.forEach { refresh?($0) }
    }

    /// Load every row again. All of them, because the outline gives a title its
    /// look only then, not to a row that is loaded by itself. There are few.
    func reload() {
        let wasUpdating = isUpdating
        isUpdating = true
        outline.reloadData()
        isUpdating = wasUpdating
    }

    private func update(_ node: SidebarSectionNode, to section: SidebarSection) -> ListDiff {
        let diff = node.section.places == section.places ? .unchanged : ListDiff.compute(
            old: node.section.places, new: section.places, id: \.path, changed: !=)
        let known = Dictionary(uniqueKeysWithValues: node.places.map { ($0.place.path, $0) })
        node.places = section.places.map { place in
            let kept = known[place.path] ?? SidebarPlaceNode(place)
            kept.place = place
            return kept
        }
        node.section = section
        return diff
    }

    func section(of place: SidebarPlaceNode) -> SidebarSectionNode? {
        sections.first { $0.places.contains(place) }
    }

    func node(at path: String) -> SidebarPlaceNode? {
        sections.lazy.flatMap(\.places).first { $0.place.path == path }
    }

    // MARK: Contents

    func outlineView(_ outlineView: NSOutlineView, numberOfChildrenOfItem item: Any?) -> Int {
        guard let item else { return sections.count }
        return (item as? SidebarSectionNode)?.places.count ?? 0
    }

    func outlineView(_ outlineView: NSOutlineView, child index: Int, ofItem item: Any?) -> Any {
        (item as? SidebarSectionNode)?.places[index] ?? sections[index]
    }

    func outlineView(_ outlineView: NSOutlineView, isItemExpandable item: Any) -> Bool { item is SidebarSectionNode }

    // MARK: Dragging: onto a place to move files there, between places to pin or reorder

    /// What is dragged from here is not a file, so that letting go of a favorite
    /// over a folder can never move the real thing.
    func outlineView(_ outlineView: NSOutlineView, pasteboardWriterForItem item: Any) -> NSPasteboardWriting? {
        let writer = NSPasteboardItem()
        if let place = item as? SidebarPlaceNode {
            writer.setString(place.place.path, forType: SidebarTree.placeType)
        } else if let section = item as? SidebarSectionNode {
            writer.setString(section.section.id, forType: SidebarTree.sectionType)
        }
        return writer
    }

    func outlineView(
        _ outlineView: NSOutlineView, validateDrop info: NSDraggingInfo, proposedItem item: Any?, proposedChildIndex index: Int
    ) -> NSDragOperation {
        let pasteboard = info.draggingPasteboard
        if pasteboard.availableType(from: [SidebarTree.sectionType]) != nil {
            outline.setDropItem(nil, dropChildIndex: sectionGap(near: item, index))
            return .move
        }
        let isPlace = pasteboard.availableType(from: [SidebarTree.placeType]) != nil
        if let node = item as? SidebarSectionNode {
            guard node.section.id != SidebarLayout.Section.mostUsed else { return [] }
            // Onto a title means into that section, at its end.
            return isPlace ? .move : isFolders(info) ? .link : []
        }
        guard takesFiles, !isPlace, index < 0, let node = item as? SidebarPlaceNode else { return [] }
        let paths = FileViewController.paths(on: pasteboard)
        let folder = node.place.path
        guard !paths.contains(where: { folder.isInside($0) || $0.parentFolder == folder }) else { return [] }
        if folder == SidebarLayout.trash { return .move }
        return info.draggingSourceOperationMask == .copy ? .copy : .move
    }

    /// Sections go between sections. Over the rows of one, that means above it
    /// from its upper half and below it from its lower half.
    private func sectionGap(near item: Any?, _ index: Int) -> Int {
        if item == nil { return index < 0 ? sections.count : index }
        let place = item as? SidebarPlaceNode
        guard let node = item as? SidebarSectionNode ?? place.flatMap(section(of:)),
              let position = sections.firstIndex(of: node) else { return sections.count }
        let row = place.flatMap(node.places.firstIndex(of:)) ?? index
        return position + (row * 2 > node.places.count ? 1 : 0)
    }

    private func isFolders(_ info: NSDraggingInfo) -> Bool {
        if let checkedDrag, checkedDrag.number == info.draggingSequenceNumber { return checkedDrag.isFolders }
        let isFolders = FileViewController.paths(on: info.draggingPasteboard).allSatisfy(\.isFolder)
        checkedDrag = (info.draggingSequenceNumber, isFolders)
        return isFolders
    }

    func outlineView(_ outlineView: NSOutlineView, acceptDrop info: NSDraggingInfo, item: Any?, childIndex index: Int) -> Bool {
        let pasteboard = info.draggingPasteboard
        if let id = pasteboard.string(forType: SidebarTree.sectionType) {
            let next = sections.dropFirst(max(index, 0)).first { $0.section.id != id }?.section.id
            SidebarStore.shared.edit(L("Move Section")) { $0.moveSection(id, before: next) }
            return true
        }
        let dragged = pasteboard.string(forType: SidebarTree.placeType)
        let paths = dragged.map { [$0] } ?? FileViewController.paths(on: pasteboard)
        if let node = item as? SidebarSectionNode {
            // The one it lands above, not a number: folders that are missing or
            // hidden keep their place in the list without being on show.
            let next = index < 0 ? nil : node.places.dropFirst(index).first { !paths.contains($0.place.path) }
            SidebarStore.shared.edit(dragged == nil ? L("Add to Sidebar") : L("Move in Sidebar")) {
                $0.place(paths, in: node.section.id, before: next?.place.path)
            }
            return true
        }
        guard let node = item as? SidebarPlaceNode else { return false }
        let copy = info.draggingSourceOperationMask == .copy
        DispatchQueue.main.async {
            if node.place.path == SidebarLayout.trash {
                FileOperations.shared.trash(paths)
            } else {
                FileOperations.shared.transfer(paths, to: node.place.path, move: !copy)
            }
        }
        return true
    }
}
