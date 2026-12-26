import AppKit
import UniformTypeIdentifiers

/// Fuzzy command palette (⌘K): jumps to frequent/recent folders, favorites,
/// volumes, items in the current folder, and any enabled menu command.
/// Hosted as an in-window floating glass overlay so opening and closing never
/// resigns key state on the browser window (avoiding a full window/toolbar repaint).
final class CommandPaletteController: NSObject, NSTableViewDataSource, NSTableViewDelegate,
    NSTextFieldDelegate
{
    enum Kind {
        case folder(path: String, subtitle: String, symbol: String)
        case file(path: String, subtitle: String)
        case command(item: NSMenuItem, shortcut: String, menuPath: String)
    }

    struct Candidate {
        let title: String
        let baseScore: Int32
        let kind: Kind
    }

    private struct Row {
        let candidate: Candidate
        let positions: [Int]
    }

    /// Immutable snapshot of one current-folder item so full indexing runs off the main thread.
    private struct ItemSnapshot {
        let path: String
        let rawName: String
        let resolvedName: String?
        let isFolder: Bool
        let isPackage: Bool
    }

    /// Search index built and queried exclusively on `rankQueue`.
    private struct SearchIndex {
        let candidates: [Candidate]
        let titles: [String]
        let scores: [Int32]
    }

    let searchField = NSTextField()
    let tableView = NSTableView()

    private let backdrop = PaletteBackdrop()
    private let card: NSView
    private weak var host: BrowserWindowController?
    private weak var pane: PaneController?
    private var emptyRows: [Row] = []
    private var rows: [Row] = []
    private var isOpen = false
    private var sessionID = 0
    private var queryGeneration = 0
    private var renderedQuery = ""
    private var pendingQuery = ""
    private var rankInFlight = false
    private var needsRerank = false
    private var fullIndex: SearchIndex?
    private var indexBuildScheduled = false
    private var sessionBaseCandidates: [Candidate] = []
    private var sessionMenuCommands: [Candidate] = []
    private var sessionFolderPaths: Set<String> = []
    private let nothing = NSTextField(labelWithString: "")

    private static let rankQueue = DispatchQueue(label: "found.palette.rank", qos: .userInteractive)
    private static let maxResults = 60
    private static let size = NSSize(width: 580, height: 420)

    var isShown: Bool { isOpen }

    /// Full-window transparent layer that keeps the palette centered, closes it
    /// on outside clicks, and catches Escape / ⌘Return.
    private final class PaletteBackdrop: NSView {
        var card: NSView?
        var onCommandReturn: (() -> Void)?
        var onEscape: (() -> Void)?
        var onOutsideClick: (() -> Void)?

        override func layout() {
            super.layout()
            guard let card else { return }
            let size = CommandPaletteController.size
            let w = min(size.width, max(260, bounds.width - 24))
            let h = min(size.height, max(200, bounds.height - 64))
            let x = round((bounds.width - w) / 2)
            let y = max(20, round(bounds.height - h - 76))
            card.frame = NSRect(x: x, y: y, width: w, height: h)
            card.layer?.shadowPath = CGPath(
                roundedRect: card.bounds, cornerWidth: 22, cornerHeight: 22, transform: nil)
        }

        override func mouseDown(with event: NSEvent) {
            let point = convert(event.locationInWindow, from: nil)
            if let card, !card.frame.contains(point) {
                onOutsideClick?()
            }
        }

        override func rightMouseDown(with event: NSEvent) {
            mouseDown(with: event)
        }

        override func performKeyEquivalent(with event: NSEvent) -> Bool {
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            if flags == .command, event.keyCode == 36 || event.keyCode == 76 {
                onCommandReturn?()
                return true
            }
            if event.keyCode == 53 {
                onEscape?()
                return true
            }
            return super.performKeyEquivalent(with: event)
        }

        override func cancelOperation(_ sender: Any?) {
            onEscape?()
        }
    }

    init(host: BrowserWindowController) {
        self.host = host
        self.pane = host.activePane
        let root = NSView()
        let surface = Style.floating(root)
        let container = NSView(frame: NSRect(origin: .zero, size: CommandPaletteController.size))
        container.wantsLayer = true
        container.layer?.masksToBounds = false
        container.layer?.shadowColor = NSColor.black.cgColor
        container.layer?.shadowOpacity = 0.28
        container.layer?.shadowRadius = 22
        container.layer?.shadowOffset = CGSize(width: 0, height: -10)
        surface.frame = container.bounds
        surface.autoresizingMask = [.width, .height]
        container.addSubview(surface)
        card = container
        super.init()

        buildUI(in: root)

        backdrop.card = card
        backdrop.autoresizingMask = [.width, .height]
        backdrop.isHidden = true
        backdrop.addSubview(card)
        backdrop.onCommandReturn = { [weak self] in self?.activateSelected(newTab: true) }
        backdrop.onEscape = { [weak self] in self?.close() }
        backdrop.onOutsideClick = { [weak self] in self?.close() }
    }

    private func buildUI(in root: NSView) {
        searchField.placeholderString = L("Jump to folder, item, or command…")
        let look = Style.look
        searchField.font = look.font(20, .light)
        searchField.textColor = look.isSystem ? .controlTextColor : look.ink
        searchField.isBordered = false
        searchField.drawsBackground = false
        searchField.focusRingType = .none
        searchField.delegate = self

        let lens = NSImageView(image: NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: nil)!)
        lens.symbolConfiguration = .init(pointSize: 17, weight: .regular)
        lens.contentTintColor = look.inkSoft

        let divider = NSBox()
        divider.dress()

        let col = NSTableColumn(identifier: .init("result"))
        col.resizingMask = .autoresizingMask
        tableView.addTableColumn(col)
        tableView.headerView = nil
        tableView.backgroundColor = .clear
        tableView.rowHeight = 42
        tableView.style = .inset
        tableView.selectionHighlightStyle = .regular
        tableView.intercellSpacing = NSSize(width: 0, height: 2)
        tableView.dataSource = self
        tableView.delegate = self
        tableView.target = self
        tableView.doubleAction = #selector(rowDoubleClicked)

        let scroll = NSScrollView()
        scroll.documentView = tableView
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false

        let hint = NSTextField(labelWithString: L("Return to open · ⌘Return for new tab · Esc to close"))
        hint.font = look.font(11)
        hint.textColor = look.inkSoft
        nothing.font = look.font(13)
        nothing.textColor = look.inkSoft

        for sub in [lens, searchField, divider, scroll, hint, nothing] {
            sub.translatesAutoresizingMaskIntoConstraints = false
            root.addSubview(sub)
        }
        NSLayoutConstraint.activate([
            lens.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 18),
            lens.centerYAnchor.constraint(equalTo: searchField.centerYAnchor),
            lens.widthAnchor.constraint(equalToConstant: 20),
            searchField.topAnchor.constraint(equalTo: root.topAnchor, constant: 15),
            searchField.leadingAnchor.constraint(equalTo: lens.trailingAnchor, constant: 8),
            searchField.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -16),

            divider.topAnchor.constraint(equalTo: searchField.bottomAnchor, constant: 14),
            divider.heightAnchor.constraint(equalToConstant: 1),
            divider.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            divider.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            scroll.topAnchor.constraint(equalTo: divider.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: hint.topAnchor, constant: -8),

            nothing.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            nothing.centerYAnchor.constraint(equalTo: scroll.centerYAnchor),

            hint.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 20),
            hint.trailingAnchor.constraint(lessThanOrEqualTo: root.trailingAnchor, constant: -20),
            hint.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -11),
        ])
    }

    func show() {
        guard let host, let parent = host.window,
              let hostView = (parent.contentView is NSSplitView ? parent.contentView?.superview : parent.contentView)
        else { return }
        pane = host.activePane
        isOpen = true
        sessionID += 1
        queryGeneration += 1
        renderedQuery = ""
        pendingQuery = ""
        rankInFlight = false
        needsRerank = false
        indexBuildScheduled = false

        // Gather menu commands BEFORE the palette steals first responder, and
        // build only the top 60 empty-query rows synchronously; full 10k indexing
        // runs on `rankQueue`.
        prepareCandidates(host: host, pane: host.activePane, session: sessionID)
        searchField.stringValue = ""
        applyRows(emptyRows, query: "")

        let wasInHost = backdrop.superview === hostView
        backdrop.frame = hostView.bounds
        if !wasInHost {
            hostView.addSubview(backdrop, positioned: .above, relativeTo: nil)
        } else if hostView.subviews.last !== backdrop {
            hostView.addSubview(backdrop, positioned: .above, relativeTo: nil)
        }
        backdrop.isHidden = false
        if !wasInHost {
            backdrop.layoutSubtreeIfNeeded()
        }
        Motion.arrive(card, scale: 0.96, duration: Motion.quick)
        parent.makeFirstResponder(searchField)
    }

    func close() {
        guard isOpen else { return }
        isOpen = false
        sessionID += 1
        queryGeneration += 1
        rankInFlight = false
        needsRerank = false
        indexBuildScheduled = false
        sessionBaseCandidates = []
        sessionMenuCommands = []
        sessionFolderPaths = []

        // Release the 10k search index off the main thread so closing never stalls on deallocation.
        CommandPaletteController.rankQueue.async { [weak self] in
            self?.fullIndex = nil
        }

        // The keyboard goes back to the pane now; the card fades on its own.
        Motion.leave(card, scale: 0.98) { [weak self] in
            guard let self, !self.isOpen else { return }
            self.backdrop.isHidden = true
        }
        pane?.focus()
        onClosed?()
    }

    /// Called when the browser window itself closes so the overlay never leaks.
    func tearDown() {
        isOpen = false
        sessionID += 1
        backdrop.removeFromSuperview()
        CommandPaletteController.rankQueue.async { [weak self] in
            self?.fullIndex = nil
        }
    }

    var onClosed: (() -> Void)?

    // MARK: Gathering candidates

    private static func fastDisplayName(rawName: String, resolvedName: String?, isPackage: Bool) -> String {
        if let resolvedName { return resolvedName }
        // Avoid bridging every filename to NSString when it has no ":" (the 99.99% case).
        let shown = rawName.utf8.contains(UInt8(ascii: ":")) ? FileItem.shown(rawName) : rawName
        if isPackage, shown.count >= 4, shown.lowercased().hasSuffix(".app") {
            return String(shown.dropLast(4))
        }
        return shown
    }

    private func prepareCandidates(host: BrowserWindowController, pane: PaneController, session: Int) {
        var baseList: [Candidate] = []
        var folderScores: [String: (title: String, score: Int32, subtitle: String, symbol: String)] = [:]

        // 1. Recent & frequent folders (frecency history).
        for (path, score) in FrecencyStore.shared.rankedFolders() where path != pane.folder {
            let title = path == "/" ? "/" : FileItem.shown(path.fileName)
            let sub = (path.parentFolder as NSString).abbreviatingWithTildeInPath
            folderScores[path] = (title, score + 100, sub, "clock")
        }

        // 2. Favorites from sidebar.
        for path in Preferences.favorites where path.itemExists {
            let title = path == "/" ? "/" : FileItem.shown(path.fileName)
            let sub = (path as NSString).abbreviatingWithTildeInPath
            if var existing = folderScores[path] {
                existing.score += 140
                existing.symbol = "star"
                folderScores[path] = existing
            } else {
                folderScores[path] = (title, 180, sub, "star")
            }
        }

        // 3. Mounted volumes.
        for (path, name) in SidebarController.mountedVolumes {
            if var existing = folderScores[path] {
                existing.score += 100
                folderScores[path] = existing
            } else {
                folderScores[path] = (name, 140, path, "externaldrive")
            }
        }

        baseList.reserveCapacity(folderScores.count + 96)
        for (path, info) in folderScores {
            baseList.append(Candidate(
                title: info.title, baseScore: info.score,
                kind: .folder(path: path, subtitle: info.subtitle, symbol: info.symbol)))
        }

        let currentItems = pane.items
        let currentSubtitle = L("In this folder")
        let folderPaths = Set(folderScores.keys)

        // 4a. Only the first 60 folders (score 90) and 60 files (score 70) can ever
        // reach the top 60 for an empty query; avoid touching all 10k items synchronously.
        var initialList = baseList
        var pickedFolders = 0
        var pickedFiles = 0
        for item in currentItems {
            if item.isFolder {
                if pickedFolders < CommandPaletteController.maxResults, !folderPaths.contains(item.path) {
                    let name = CommandPaletteController.fastDisplayName(
                        rawName: item.entry.name, resolvedName: item.resolvedDisplayName, isPackage: item.entry.isPackage)
                    initialList.append(Candidate(
                        title: name, baseScore: 90,
                        kind: .folder(path: item.path, subtitle: currentSubtitle, symbol: "folder")))
                    pickedFolders += 1
                }
            } else if pickedFiles < CommandPaletteController.maxResults {
                let name = CommandPaletteController.fastDisplayName(
                    rawName: item.entry.name, resolvedName: item.resolvedDisplayName, isPackage: item.entry.isPackage)
                initialList.append(Candidate(
                    title: name, baseScore: 70,
                    kind: .file(path: item.path, subtitle: currentSubtitle)))
                pickedFiles += 1
            }
            if pickedFolders >= CommandPaletteController.maxResults && pickedFiles >= CommandPaletteController.maxResults {
                break
            }
        }

        // 5. Every enabled menu command with its keyboard shortcut.
        var menuCommands: [Candidate] = []
        if let mainMenu = NSApp.mainMenu {
            collectMenuCommands(from: mainMenu, prefix: [], into: &menuCommands)
        }
        initialList.append(contentsOf: menuCommands)

        // Compute the empty-query top 60 directly in Swift (matching Rust's score desc, index asc).
        let rankedEmpty = initialList.enumerated()
            .sorted { a, b in
                a.element.baseScore != b.element.baseScore
                    ? a.element.baseScore > b.element.baseScore
                    : a.offset < b.offset
            }
            .prefix(CommandPaletteController.maxResults)
            .map { Row(candidate: $0.element, positions: []) }
        emptyRows = Array(rankedEmpty)
        sessionBaseCandidates = baseList
        sessionMenuCommands = menuCommands
        sessionFolderPaths = folderPaths
    }

    /// Snapshot current-folder item metadata lazily on the first typed character
    /// so opening the palette touches at most 60 items on the main thread.
    private func ensureFullIndexQueued() {
        guard !indexBuildScheduled, let pane else { return }
        indexBuildScheduled = true
        let currentItems = pane.items
        let currentSubtitle = L("In this folder")
        let baseList = sessionBaseCandidates
        let menuCommands = sessionMenuCommands
        let folderPaths = sessionFolderPaths

        var snapshots: [ItemSnapshot] = []
        snapshots.reserveCapacity(currentItems.count)
        for item in currentItems {
            snapshots.append(ItemSnapshot(
                path: item.path,
                rawName: item.entry.name,
                resolvedName: item.resolvedDisplayName,
                isFolder: item.isFolder,
                isPackage: item.entry.isPackage))
        }

        CommandPaletteController.rankQueue.async { [weak self] in
            guard let self else { return }
            var all = baseList
            all.reserveCapacity(baseList.count + snapshots.count + menuCommands.count)
            for snap in snapshots {
                if snap.isFolder {
                    if !folderPaths.contains(snap.path) {
                        let name = CommandPaletteController.fastDisplayName(
                            rawName: snap.rawName, resolvedName: snap.resolvedName, isPackage: snap.isPackage)
                        all.append(Candidate(
                            title: name, baseScore: 90,
                            kind: .folder(path: snap.path, subtitle: currentSubtitle, symbol: "folder")))
                    }
                } else {
                    let name = CommandPaletteController.fastDisplayName(
                        rawName: snap.rawName, resolvedName: snap.resolvedName, isPackage: snap.isPackage)
                    all.append(Candidate(
                        title: name, baseScore: 70,
                        kind: .file(path: snap.path, subtitle: currentSubtitle)))
                }
            }
            all.append(contentsOf: menuCommands)
            var titles: [String] = []
            var scores: [Int32] = []
            titles.reserveCapacity(all.count)
            scores.reserveCapacity(all.count)
            for c in all {
                titles.append(c.title)
                scores.append(c.baseScore)
            }
            self.fullIndex = SearchIndex(candidates: all, titles: titles, scores: scores)
        }
    }

    private func collectMenuCommands(from menu: NSMenu, prefix: [String], into list: inout [Candidate]) {
        for item in menu.items {
            if item.isSeparatorItem || item.isHidden { continue }
            if let submenu = item.submenu {
                if submenu === NSApp.servicesMenu { continue }
                let nextPrefix = menu === NSApp.mainMenu ? [] : prefix + [item.title]
                collectMenuCommands(from: submenu, prefix: nextPrefix, into: &list)
                continue
            }
            guard let action = item.action else { continue }
            if action == #selector(BrowserWindowController.showCommandPalette(_:)) { continue }
            guard isMenuItemEnabled(item) else { continue }

            let title = prefix.isEmpty ? item.title : (prefix + [item.title]).joined(separator: " › ")
            let shortcut = CommandPaletteController.formatShortcut(item)
            let menuName = menu.title
            list.append(Candidate(
                title: title, baseScore: 55,
                kind: .command(item: item, shortcut: shortcut, menuPath: menuName)))
        }
    }

    private func isMenuItemEnabled(_ item: NSMenuItem) -> Bool {
        guard let action = item.action else { return false }
        guard let target = NSApp.target(forAction: action, to: item.target, from: item) as AnyObject? else {
            return false
        }
        if let validator = target as? NSMenuItemValidation {
            return validator.validateMenuItem(item)
        }
        return item.isEnabled
    }

    private static func formatShortcut(_ item: NSMenuItem) -> String {
        let key = item.keyEquivalent
        guard !key.isEmpty else { return "" }
        let mods = item.keyEquivalentModifierMask
        var out = ""
        if mods.contains(.control) { out += "⌃" }
        if mods.contains(.option) { out += "⌥" }
        if mods.contains(.shift) { out += "⇧" }
        if mods.contains(.command) { out += "⌘" }

        let displayKey: String
        if let scalar = key.unicodeScalars.first {
            switch Int(scalar.value) {
            case 0x08, 0x7F: displayKey = "⌫"
            case NSUpArrowFunctionKey: displayKey = "↑"
            case NSDownArrowFunctionKey: displayKey = "↓"
            case NSLeftArrowFunctionKey: displayKey = "←"
            case NSRightArrowFunctionKey: displayKey = "→"
            case NSF5FunctionKey: displayKey = "F5"
            case NSF6FunctionKey: displayKey = "F6"
            case 0x20: displayKey = "Space"
            default: displayKey = key.uppercased()
            }
        } else {
            displayKey = key.uppercased()
        }
        return out + displayKey
    }

    // MARK: Filtering & Execution

    private func updateMatches() {
        let query = searchField.stringValue
        pendingQuery = query
        queryGeneration += 1
        if query.trimmingCharacters(in: .whitespaces).isEmpty {
            needsRerank = false
            applyRows(emptyRows, query: query)
            return
        }
        if rankInFlight {
            needsRerank = true
            return
        }
        scheduleRank()
    }

    private func scheduleRank() {
        ensureFullIndexQueued()
        let query = pendingQuery
        let gen = queryGeneration
        let session = sessionID
        rankInFlight = true
        needsRerank = false

        CommandPaletteController.rankQueue.async { [weak self] in
            guard let self, let index = self.fullIndex else {
                DispatchQueue.main.async { [weak self] in
                    guard let self, self.sessionID == session else { return }
                    self.rankInFlight = false
                }
                return
            }
            let matches = Core.fuzzyRank(
                query: query, candidates: index.titles, baseScores: index.scores,
                maxResults: CommandPaletteController.maxResults)
            let nextRows = matches.map { Row(candidate: index.candidates[$0.index], positions: $0.positions) }
            DispatchQueue.main.async { [weak self] in
                guard let self, self.sessionID == session else { return }
                self.rankInFlight = false
                if self.queryGeneration == gen {
                    self.applyRows(nextRows, query: query)
                }
                if self.needsRerank, self.queryGeneration != gen {
                    self.scheduleRank()
                }
            }
        }
    }

    /// Update the table in place without tearing down visible rows on every keystroke.
    private func applyRows(_ nextRows: [Row], query: String) {
        let oldCount = rows.count
        rows = nextRows
        renderedQuery = query
        if nextRows.count != oldCount {
            tableView.noteNumberOfRowsChanged()
        }
        nothing.stringValue = rows.isEmpty ? L("No results for “%@”", query) : ""
        if !rows.isEmpty {
            if tableView.selectedRow != 0 {
                tableView.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
            }
            if tableView.visibleRect.minY > 0 {
                tableView.scrollRowToVisible(0)
            }
            let visible = tableView.rows(in: tableView.visibleRect)
            if visible.length > 0 {
                for row in visible.location..<(visible.location + visible.length) where rows.indices.contains(row) {
                    if let cell = tableView.view(atColumn: 0, row: row, makeIfNecessary: false) as? PaletteCell {
                        let entry = rows[row]
                        cell.show(entry.candidate, positions: entry.positions)
                    }
                }
            }
        }
    }

    private func activateSelected(newTab: Bool) {
        // If Return arrived before the latest background rank landed, finish it synchronously.
        let currentQuery = searchField.stringValue
        if renderedQuery != currentQuery {
            let trimmed = currentQuery.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty {
                applyRows(emptyRows, query: currentQuery)
            } else {
                ensureFullIndexQueued()
                let nextRows: [Row] = CommandPaletteController.rankQueue.sync {
                    guard let index = self.fullIndex else { return self.rows }
                    let matches = Core.fuzzyRank(
                        query: currentQuery, candidates: index.titles, baseScores: index.scores,
                        maxResults: CommandPaletteController.maxResults)
                    return matches.map { Row(candidate: index.candidates[$0.index], positions: $0.positions) }
                }
                applyRows(nextRows, query: currentQuery)
            }
        }

        let idx = tableView.selectedRow
        guard rows.indices.contains(idx) else { return }
        let chosen = rows[idx].candidate
        let host = self.host
        let pane = self.pane
        close()

        switch chosen.kind {
        case .folder(let path, _, _):
            if newTab {
                host?.openTab(path)
            } else {
                pane?.go(to: path)
            }
        case .file(let path, _):
            if newTab {
                let tab = host.map { BrowserWindowController.show(path.parentFolder, asTabOf: $0.window) }
                tab?.activePane.go(to: path.parentFolder, selecting: [path])
            } else if let pane {
                if path.parentFolder == pane.folder && !pane.isSearching {
                    pane.select([path])
                } else {
                    pane.go(to: path.parentFolder, selecting: [path])
                }
            }
        case .command(let menuItem, _, _):
            guard let action = menuItem.action else { return }
            // Dispatch on next turn after parent window has reclaimed key focus.
            DispatchQueue.main.async {
                NSApp.sendAction(action, to: menuItem.target, from: menuItem)
            }
        }
    }

    @objc private func rowDoubleClicked() {
        activateSelected(newTab: false)
    }

    // MARK: NSTextFieldDelegate

    func controlTextDidChange(_ obj: Notification) {
        updateMatches()
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        switch commandSelector {
        case #selector(NSResponder.moveDown(_:)):
            moveSelection(delta: 1)
            return true
        case #selector(NSResponder.moveUp(_:)):
            moveSelection(delta: -1)
            return true
        case #selector(NSResponder.insertNewline(_:)):
            let cmd = NSApp.currentEvent?.modifierFlags.contains(.command) == true
            activateSelected(newTab: cmd)
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            close()
            return true
        default:
            return false
        }
    }

    private func moveSelection(delta: Int) {
        guard !rows.isEmpty else { return }
        let cur = tableView.selectedRow
        let next = cur < 0 ? 0 : max(0, min(rows.count - 1, cur + delta))
        tableView.selectRowIndexes(IndexSet(integer: next), byExtendingSelection: false)
        tableView.scrollRowToVisible(next)
    }

    // MARK: NSTableViewDataSource / Delegate

    func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        PaletteRowView.make(in: tableView)
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let id = NSUserInterfaceItemIdentifier("PaletteRow")
        let cell = tableView.makeView(withIdentifier: id, owner: nil) as? PaletteCell ?? PaletteCell(id)
        let entry = rows[row]
        cell.show(entry.candidate, positions: entry.positions)
        return cell
    }
}

/// The search box keeps the keyboard, but Return acts on the list, so its
/// selection looks as active as it is.
private final class PaletteRowView: MarkedRowView {
    private static let reuseID = NSUserInterfaceItemIdentifier("PaletteRowView")
    override var isEmphasized: Bool { get { true } set {} }

    static func make(in tableView: NSTableView) -> PaletteRowView {
        if let row = tableView.makeView(withIdentifier: reuseID, owner: nil) as? PaletteRowView { return row }
        let row = PaletteRowView()
        row.identifier = reuseID
        return row
    }
}

/// Uses direct frame layout and cached icons so keystroke updates never pay
/// Auto Layout constraint solving or LaunchServices lookups.
private final class PaletteCell: NSTableCellView, InkFollower {
    var isChosen = false {
        didSet {
            applyTitle()
            for label in [subtitleLabel, shortcutLabel] {
                label.textColor = isChosen ? Style.look.selectionInkSoft : Style.look.inkSoft
            }
            iconView.contentTintColor = isChosen ? Style.look.selectionInk : Style.look.inkSoft
        }
    }
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let shortcutLabel = NSTextField(labelWithString: "")

    private var currentTitle = ""
    private var currentPositions: [Int] = []
    private var hasSubtitle = false
    private var shortcutWidth: CGFloat = 0

    // The palette is made anew for another theme, so these hold for as long as a cell does.
    private static var titleFont: NSFont { Style.look.font(13) }
    private static var matchFont: NSFont { Style.look.font(13, .bold) }
    private let subtitleFont = Style.look.font(11)
    private let shortcutFont = Style.look.font(12)
    private lazy var titleHeight = height(PaletteCell.titleFont, atLeast: 17)
    private lazy var subtitleHeight = height(subtitleFont, atLeast: 14)
    private lazy var shortcutHeight = height(shortcutFont, atLeast: 16)

    private func height(_ font: NSFont, atLeast least: CGFloat) -> CGFloat {
        max(least, ceil(font.ascender - font.descender + font.leading))
    }
    private static var symbolCache: [String: NSImage] = [:]
    private static var extIconCache: [String: NSImage] = [:]
    private static let genericDocImage = NSImage(systemSymbolName: "doc", accessibilityDescription: nil)

    init(_ id: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        identifier = id

        iconView.imageScaling = .scaleProportionallyDown
        titleLabel.lineBreakMode = .byTruncatingMiddle
        subtitleLabel.font = subtitleFont
        subtitleLabel.textColor = Style.look.inkSoft
        subtitleLabel.lineBreakMode = .byTruncatingHead
        shortcutLabel.font = shortcutFont
        shortcutLabel.textColor = Style.look.inkSoft
        shortcutLabel.alignment = .right

        addSubview(iconView)
        addSubview(titleLabel)
        addSubview(subtitleLabel)
        addSubview(shortcutLabel)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        let w = bounds.width
        let h = bounds.height
        let iconSize: CGFloat = 24
        iconView.frame = NSRect(x: 8, y: floor((h - iconSize) / 2), width: iconSize, height: iconSize)

        let textX: CGFloat = 8 + iconSize + 10
        let rightPad: CGFloat = 10
        let textRight: CGFloat
        if shortcutWidth > 0 {
            let sw = ceil(shortcutWidth) + 2
            let sx = max(textX, w - rightPad - sw)
            shortcutLabel.frame = NSRect(x: sx, y: floor((h - shortcutHeight) / 2), width: sw, height: shortcutHeight)
            textRight = sx - 10
        } else {
            shortcutLabel.frame = .zero
            textRight = w - rightPad
        }
        let textW = max(0, textRight - textX)
        if hasSubtitle {
            let totalH = titleHeight + 1 + subtitleHeight
            let baseY = floor((h - totalH) / 2)
            subtitleLabel.frame = NSRect(x: textX, y: baseY, width: textW, height: subtitleHeight)
            titleLabel.frame = NSRect(x: textX, y: baseY + subtitleHeight + 1, width: textW, height: titleHeight)
        } else {
            titleLabel.frame = NSRect(x: textX, y: floor((h - titleHeight) / 2), width: textW, height: titleHeight)
            subtitleLabel.frame = .zero
        }
    }

    func show(_ candidate: CommandPaletteController.Candidate, positions: [Int]) {
        currentTitle = candidate.title
        currentPositions = positions
        applyTitle()

        let subtitle: String
        let shortcut: String
        switch candidate.kind {
        case let .folder(_, sub, symbol):
            iconView.image = PaletteCell.symbolImage(symbol)
            subtitle = sub
            shortcut = ""
        case let .file(path, sub):
            iconView.image = PaletteCell.fileIcon(forPath: path)
            subtitle = sub
            shortcut = ""
        case let .command(_, sc, menuPath):
            iconView.image = PaletteCell.symbolImage("command")
            subtitle = menuPath
            shortcut = sc
        }

        let prevHasSubtitle = hasSubtitle
        hasSubtitle = !subtitle.isEmpty
        if subtitleLabel.stringValue != subtitle { subtitleLabel.stringValue = subtitle }
        if subtitleLabel.isHidden == hasSubtitle { subtitleLabel.isHidden = !hasSubtitle }

        let prevShortcutW = shortcutWidth
        if shortcutLabel.stringValue != shortcut {
            shortcutLabel.stringValue = shortcut
            shortcutWidth = shortcut.isEmpty ? 0 : (shortcut as NSString).size(withAttributes: [.font: shortcutFont]).width
        }
        shortcutLabel.isHidden = shortcut.isEmpty
        if prevHasSubtitle != hasSubtitle || prevShortcutW != shortcutWidth {
            needsLayout = true
        }
    }

    /// Matches are in the accent color, which disappears on the accent-colored
    /// selection; there their weight has to do.
    override var backgroundStyle: NSView.BackgroundStyle {
        didSet {
            guard backgroundStyle != oldValue else { return }
            applyTitle()
        }
    }

    private func applyTitle() {
        let bright = Style.look.isSystem ? backgroundStyle == .emphasized : isChosen
        titleLabel.attributedStringValue = PaletteCell.highlighted(
            currentTitle, byteOffsets: currentPositions, bright: bright)
    }

    private static func symbolImage(_ name: String) -> NSImage? {
        if let cached = symbolCache[name] { return cached }
        guard let img = NSImage(systemSymbolName: name, accessibilityDescription: nil) else { return nil }
        symbolCache[name] = img
        return img
    }

    private static func fileIcon(forPath path: String) -> NSImage? {
        let ext = path.fileExtension.lowercased()
        if ext.isEmpty { return genericDocImage }
        if let cached = extIconCache[ext] { return cached }
        let img = UTType(filenameExtension: ext).map(NSWorkspace.shared.icon(for:)) ?? genericDocImage
        if let img { extIconCache[ext] = img }
        return img
    }

    private static func highlighted(_ text: String, byteOffsets: [Int], bright: Bool) -> NSAttributedString {
        let baseColor = bright ? Style.look.selectionInk : Style.look.ink
        let attr = NSMutableAttributedString(string: text, attributes: [
            .font: titleFont,
            .foregroundColor: baseColor,
        ])
        guard !byteOffsets.isEmpty else { return attr }
        let matchColor = bright ? Style.look.selectionInk : Style.look.accent
        let utf8 = text.utf8
        for offset in byteOffsets where offset >= 0 && offset < utf8.count {
            let start = utf8.index(utf8.startIndex, offsetBy: offset)
            let end = text.index(after: start)
            let range = NSRange(start..<end, in: text)
            attr.addAttributes([
                .font: matchFont,
                .foregroundColor: matchColor,
            ], range: range)
        }
        return attr
    }
}
