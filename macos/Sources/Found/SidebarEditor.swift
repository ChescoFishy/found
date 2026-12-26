import AppKit

/// The Edit Sidebar sheet: every section and place with a checkbox, also the
/// hidden ones. Changes show at once in the sidebar behind it, so there is
/// nothing to confirm, and ⌘Z takes them back.
final class SidebarEditor: NSWindowController, NSWindowDelegate, NSOutlineViewDelegate, NSMenuDelegate {
    private let outline = SidebarEditorOutline()
    private lazy var tree = SidebarTree(outline)
    private let addButton = NSPopUpButton(frame: .zero, pullsDown: true)
    private let removeButton = NSButton()
    private let lookButton = NSButton()
    private let sizes = NSSegmentedControl(
        labels: Style.SidebarSize.allCases.map(\.title), trackingMode: .selectOne, target: nil, action: nil)
    private let counts = NSPopUpButton()
    private var isRenaming = false
    private var store: SidebarStore { .shared }

    init() {
        let sheet = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 560), styleMask: [.titled, .resizable],
            backing: .buffered, defer: false)
        sheet.title = L("Edit Sidebar")
        sheet.minSize = NSSize(width: 420, height: 400)
        super.init(window: sheet)
        sheet.delegate = self
        build()
        NotificationCenter.default.addObserver(
            self, selector: #selector(update), name: SidebarStore.changed, object: nil)
        update()
    }

    required init?(coder: NSCoder) { fatalError() }

    /// The sheet that is open. There is one sidebar, so there is one editor.
    private static var current: SidebarEditor?

    static func show(on parent: NSWindow) {
        guard current == nil, parent.attachedSheet == nil else { return NSSound.beep() }
        current = SidebarEditor()
        current?.begin(on: parent)
    }

    private func begin(on parent: NSWindow) {
        guard let window else { return }
        // Within the window behind, unless that is too small to be any guide.
        window.setContentSize(NSSize(width: 460, height: parent.frame.height < 500 ? 560 : min(560, parent.frame.height - 90)))
        parent.beginSheet(window) { _ in SidebarEditor.current = nil }
        window.makeFirstResponder(outline)
    }

    /// Changes to the sidebar are undone together with everything else.
    func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? { FileOperations.shared.undoManager }

    // MARK: Layout

    private func build() {
        let title = NSTextField(labelWithString: L("Edit Sidebar"))
        title.font = .preferredFont(forTextStyle: .headline)
        let hint = NSTextField(wrappingLabelWithString: L(
            "Drag sections and folders to arrange them. Double-click a name to change it here; the folder keeps its own."))
        hint.font = .preferredFont(forTextStyle: .subheadline)
        hint.textColor = .secondaryLabelColor

        let column = NSTableColumn(identifier: .init("place"))
        outline.addTableColumn(column)
        outline.outlineTableColumn = column
        outline.headerView = nil
        outline.style = .inset
        outline.rowHeight = 26
        outline.indentationPerLevel = 18
        outline.usesAlternatingRowBackgroundColors = false
        outline.delegate = self
        outline.target = self
        outline.doubleAction = #selector(renameClicked)
        outline.onDelete = { [weak self] in self?.remove(nil) }
        outline.onSpace = { [weak self] in self?.toggleSelected() }
        outline.onEscape = { [weak self] in self?.close(nil) }
        outline.onReturn = { [weak self] in self?.renameSelected() }
        outline.setAccessibilityLabel(L("Edit Sidebar"))
        tree.refresh = { [weak self] in self?.refresh($0) }
        let scroll = NSScrollView()
        scroll.documentView = outline
        scroll.hasVerticalScroller = true
        scroll.borderType = .bezelBorder

        addButton.addItem(withTitle: "")
        addButton.item(at: 0)?.image = NSImage(systemSymbolName: "plus", accessibilityDescription: L("Add"))
        addButton.menu?.delegate = self
        addButton.toolTip = L("Add")
        addButton.setAccessibilityLabel(L("Add"))
        removeButton.image = NSImage(systemSymbolName: "minus", accessibilityDescription: L("Remove"))
        removeButton.toolTip = L("Remove")
        removeButton.setAccessibilityLabel(L("Remove"))
        lookButton.title = L("Icon and Color…")
        for (button, action) in [(removeButton, #selector(remove)), (lookButton, #selector(editLook))] {
            button.bezelStyle = .push
            button.target = self
            button.action = action
        }
        let tools = NSStackView(views: [addButton, removeButton, lookButton])

        sizes.target = self
        sizes.action = #selector(pickSize)
        sizes.setAccessibilityLabel(L("Icon Size"))
        counts.addItems(withTitles: SidebarLayout.mostUsedCounts.map { L("%d folders", $0) })
        counts.target = self
        counts.action = #selector(pickCount)
        counts.setAccessibilityLabel(L("Most Used"))
        let clear = NSButton(title: L("Clear History"), target: self, action: #selector(clearHistory))
        clear.toolTip = L("Forget which folders you opened, here and in the command palette.")
        let options = NSGridView(views: [
            [NSTextField(labelWithString: L("Icon Size") + ":"), sizes],
            [NSTextField(labelWithString: L("Most Used") + ":"), NSStackView(views: [counts, clear])],
        ])
        options.column(at: 0).xPlacement = .trailing
        options.rowAlignment = .firstBaseline
        options.rowSpacing = 10
        options.columnSpacing = 8
        options.setContentHuggingPriority(.required, for: .horizontal)

        let reset = NSButton(title: L("Reset to Default…"), target: self, action: #selector(reset))
        let done = NSButton(title: L("Done"), target: self, action: #selector(close(_:)))
        done.keyEquivalent = "\r"
        let space = NSView()
        space.setContentHuggingPriority(.init(1), for: .horizontal)
        let bottom = NSStackView(views: [reset, space, done])

        let stack = NSStackView(views: [title, hint, scroll, tools, options, bottom])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.setCustomSpacing(4, after: title)
        stack.setCustomSpacing(8, after: scroll)
        stack.setCustomSpacing(18, after: tools)
        stack.setCustomSpacing(20, after: options)
        stack.edgeInsets = NSEdgeInsets(top: 20, left: 20, bottom: 20, right: 20)
        window?.contentView = stack
        scroll.setContentHuggingPriority(.init(1), for: .vertical)
        for part in [hint, scroll, bottom] {
            part.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -40).isActive = true
        }
    }

    // MARK: Showing

    @objc private func update() {
        guard !isRenaming else { return }
        tree.show(store.all.map { section in
            // Everything stays open here, so there is always a place to drop.
            var section = section
            section.isCollapsed = false
            return section
        })
        sizes.selectedSegment = Style.SidebarSize.allCases.firstIndex(of: store.layout.iconSize) ?? 1
        counts.selectItem(at: SidebarLayout.mostUsedCounts.firstIndex(of: store.layout.mostUsedCount) ?? 1)
        updateButtons()
    }

    private func updateButtons() {
        let node = selected
        lookButton.isEnabled = node is SidebarPlaceNode
        removeButton.isEnabled = node.map(canRemove) ?? false
    }

    private var selected: NSObject? { outline.item(atRow: outline.selectedRow) as? NSObject }

    /// Found's own sections, disks and the Trash can only be hidden.
    private func canRemove(_ node: NSObject) -> Bool {
        if let node = node as? SidebarPlaceNode { return !SidebarLayout.isAutomatic(node.place.path) }
        guard let node = node as? SidebarSectionNode else { return false }
        return store.layout.sections.first { $0.id == node.section.id }?.isBuiltIn == false
    }

    func outlineView(_ outlineView: NSOutlineView, viewFor column: NSTableColumn?, item: Any) -> NSView? {
        let identifier = NSUserInterfaceItemIdentifier(item is SidebarPlaceNode ? "place" : "section")
        let cell = outlineView.makeView(withIdentifier: identifier, owner: nil) as? SidebarEditorCell
            ?? SidebarEditorCell(identifier)
        fill(cell, item as! NSObject)
        return cell
    }

    private func fill(_ cell: SidebarEditorCell, _ node: NSObject) {
        if let node = node as? SidebarPlaceNode {
            cell.show(node.place)
        } else if let node = node as? SidebarSectionNode {
            cell.show(node.section)
        }
        cell.onToggle = { [weak self, weak node] in node.map { self?.toggle($0) } }
    }

    private func cell(for node: NSObject) -> SidebarEditorCell? {
        let row = outline.row(forItem: node)
        return row < 0 ? nil : outline.view(atColumn: 0, row: row, makeIfNecessary: false) as? SidebarEditorCell
    }

    private func refresh(_ node: NSObject) { cell(for: node).map { fill($0, node) } }

    func outlineViewSelectionDidChange(_ notification: Notification) { updateButtons() }
    func outlineView(_ outlineView: NSOutlineView, shouldCollapseItem item: Any) -> Bool { false }
    func outlineView(_ outlineView: NSOutlineView, shouldShowOutlineCellForItem item: Any) -> Bool { false }

    // MARK: Changing

    private func toggle(_ node: NSObject) {
        if let node = node as? SidebarSectionNode {
            store.setHidden(!node.section.isHidden, section: node.section.id)
        } else if let node = node as? SidebarPlaceNode {
            let isHidden = !node.place.isHidden
            store.edit(isHidden ? L("Hide in Sidebar") : L("Show in Sidebar")) {
                $0.change(node.place.path) { $0.isHidden = isHidden }
            }
        }
    }

    private func toggleSelected() { selected.map(toggle) }

    private func rename(_ node: NSObject) {
        guard let cell = cell(for: node) else { return }
        isRenaming = true
        let old = cell.label.stringValue
        cell.label.edit { [weak self] typed in
            guard let self else { return }
            self.isRenaming = false
            if let typed, typed != old { self.store.rename(node, to: typed) }
            self.update()
        }
    }

    private func renameSelected() { selected.map(rename) }

    @objc private func renameClicked(_ sender: Any?) {
        (outline.item(atRow: outline.clickedRow) as? NSObject).map(rename)
    }

    @objc private func remove(_ sender: Any?) {
        guard let node = selected, canRemove(node) else { return NSSound.beep() }
        if let node = node as? SidebarPlaceNode {
            store.edit(L("Remove from Sidebar")) { $0.remove(node.place.path) }
        } else if let node = node as? SidebarSectionNode {
            store.edit(L("Remove Section")) { $0.removeSection(node.section.id) }
        }
    }

    @objc private func editLook(_ sender: Any?) {
        guard let node = selected as? SidebarPlaceNode else { return }
        _ = SidebarLookController.show(for: node.place.path, at: outline.rect(ofRow: outline.selectedRow), of: outline)
    }

    @objc private func pickSize(_ sender: Any?) {
        let size = Style.SidebarSize.allCases[sizes.selectedSegment]
        store.edit(L("Icon Size")) { $0.iconSize = size }
    }

    @objc private func pickCount(_ sender: Any?) {
        let count = SidebarLayout.mostUsedCounts[counts.indexOfSelectedItem]
        store.edit(L("Number of Folders")) { $0.mostUsedCount = count }
    }

    @objc private func clearHistory(_ sender: Any?) { store.clearHistory() }

    @objc private func reset(_ sender: Any?) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = L("Reset the sidebar?")
        alert.informativeText = L("Your sections, names, icons and order go away. Your folders are not touched.")
        alert.addButton(withTitle: L("Reset"))
        alert.addButton(withTitle: L("Cancel"))
        alert.beginSheetModal(for: window) { [store] response in
            if response == .alertFirstButtonReturn { store.reset() }
        }
    }

    @objc private func close(_ sender: Any?) {
        guard let window else { return }
        // Ends typing first, so a name being changed is kept.
        window.makeFirstResponder(nil)
        window.sheetParent?.endSheet(window)
    }

    /// Escape, wherever the keyboard is. While a name is typed, the field takes it.
    override func cancelOperation(_ sender: Any?) { close(sender) }

    // MARK: Adding

    /// New folders go below what is selected, in its section.
    private var destination: String {
        let node = selected
        let section = (node as? SidebarPlaceNode).flatMap(tree.section(of:)) ?? node as? SidebarSectionNode
        guard let id = section?.section.id, id != SidebarLayout.Section.mostUsed else { return SidebarLayout.Section.favorites }
        return id
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        // The first item of a pull-down button is its face.
        while menu.numberOfItems > 1 { menu.removeItem(at: 1) }
        menu.add(L("Add Folder…")) { [weak self] in
            guard let self, let window = self.window else { return }
            let section = self.destination
            SidebarController.chooseFolders(on: window) { self.store.add($0, to: section) }
        }
        menu.add(L("New Section")) { [weak self] in
            guard let self else { return }
            let id = self.store.addSection(after: nil)
            guard let node = self.tree.sections.first(where: { $0.section.id == id }) else { return }
            let row = self.outline.row(forItem: node)
            self.outline.selectRowIndexes([row], byExtendingSelection: false)
            self.outline.scrollRowToVisible(row)
            self.outline.layoutSubtreeIfNeeded()
            self.rename(node)
        }
        let suggestions = store.suggestions
        guard !suggestions.isEmpty else { return }
        menu.addItem(.separator())
        for path in suggestions {
            menu.add(SidebarController.quickName(for: path)) { [weak self] in
                guard let self else { return }
                self.store.add([path], to: self.destination)
            }
        }
    }
}

/// An outline that knows the keys people try on a list: delete, space, return and escape.
private final class SidebarEditorOutline: NSOutlineView {
    var onDelete: (() -> Void)?
    var onSpace: (() -> Void)?
    var onReturn: (() -> Void)?
    var onEscape: (() -> Void)?

    override func keyDown(with event: NSEvent) {
        switch event.charactersIgnoringModifiers {
        case "\u{7f}": onDelete?()
        case " ": onSpace?()
        case "\r": onReturn?()
        case "\u{1b}": onEscape?()
        default: super.keyDown(with: event)
        }
    }
}

/// A checkbox, a symbol, a name, and where the folder is.
private final class SidebarEditorCell: NSTableCellView {
    let label = SidebarLabel()
    var onToggle: (() -> Void)?
    private let checkbox = NSButton(checkboxWithTitle: "", target: nil, action: nil)
    private let icon = NSImageView()
    private let detail = NSTextField(labelWithString: "")

    init(_ identifier: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        self.identifier = identifier
        checkbox.target = self
        checkbox.action = #selector(toggle)
        icon.cell?.setAccessibilityElement(false)
        icon.widthAnchor.constraint(equalToConstant: 20).isActive = true
        detail.font = .systemFont(ofSize: 11)
        detail.textColor = .secondaryLabelColor
        detail.alignment = .right
        detail.lineBreakMode = .byTruncatingMiddle
        detail.setContentCompressionResistancePriority(.init(200), for: .horizontal)
        label.setContentCompressionResistancePriority(.init(400), for: .horizontal)
        detail.setContentHuggingPriority(.init(100), for: .horizontal)
        let stack = NSStackView(views: [checkbox, icon, label, detail])
        stack.spacing = 6
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        textField = label
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ place: SidebarPlace) {
        icon.image = SidebarCell.image(of: place)
        icon.contentTintColor = place.color?.color ?? .controlAccentColor
        label.stringValue = place.name
        detail.stringValue = place.isMissing
            ? L("Not found") : (place.path as NSString).abbreviatingWithTildeInPath
        detail.isHidden = SidebarLayout.isAutomatic(place.path)
        toolTip = place.path
        show(isShown: !place.isHidden, isFaint: place.isHidden || place.isMissing)
    }

    func show(_ section: SidebarSection) {
        icon.isHidden = true
        label.stringValue = section.title
        label.font = .boldSystemFont(ofSize: NSFont.systemFontSize)
        detail.stringValue = section.id == SidebarLayout.Section.mostUsed ? L("Fills itself with the folders you open most") : ""
        show(isShown: !section.isHidden, isFaint: section.isHidden)
    }

    private func show(isShown: Bool, isFaint: Bool) {
        checkbox.state = isShown ? .on : .off
        checkbox.setAccessibilityLabel(L("Show “%@” in the sidebar", label.stringValue))
        for part in [icon, label, detail] { part.alphaValue = isFaint ? Style.faded : 1 }
    }

    @objc private func toggle(_ sender: Any?) { onToggle?() }
}
