import AppKit
import UniformTypeIdentifiers

/// Fuzzy command palette (⌘K): jumps to frequent/recent folders, favorites,
/// volumes, items in the current folder, and any enabled menu command.
final class CommandPaletteController: NSObject, NSTableViewDataSource, NSTableViewDelegate,
    NSTextFieldDelegate, NSWindowDelegate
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

    /// Exposed so the visual/motion layer can style or animate the palette panel.
    let panel: PalettePanel
    let searchField = NSTextField()
    let tableView = NSTableView()

    private weak var host: BrowserWindowController?
    private weak var pane: PaneController?
    private var candidates: [Candidate] = []
    private var candidateTitles: [String] = []
    private var candidateScores: [Int32] = []
    private var rows: [Row] = []
    private var isClosing = false
    private let nothing = NSTextField(labelWithString: "")

    final class PalettePanel: NSPanel {
        var onCommandReturn: (() -> Void)?
        var onEscape: (() -> Void)?

        override var canBecomeKey: Bool { true }
        override var canBecomeMain: Bool { false }

        override func performKeyEquivalent(with event: NSEvent) -> Bool {
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            if flags == .command, event.keyCode == 36 || event.keyCode == 76 {
                onCommandReturn?()
                return true
            }
            if event.keyCode == 53 { // Escape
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
        panel = PalettePanel(
            contentRect: NSRect(origin: .zero, size: CommandPaletteController.size),
            styleMask: [.borderless],
            backing: .buffered, defer: false)
        super.init()

        panel.isFloatingPanel = true
        panel.becomesKeyOnlyIfNeeded = false
        panel.isMovableByWindowBackground = false
        panel.isReleasedWhenClosed = false
        panel.isOpaque = false
        panel.backgroundColor = .clear
        // Found moves it itself, the same way on every version of macOS.
        panel.animationBehavior = .none
        panel.delegate = self
        panel.onCommandReturn = { [weak self] in self?.activateSelected(newTab: true) }
        panel.onEscape = { [weak self] in self?.close() }

        buildUI()
    }

    private func buildUI() {
        let root = NSView()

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
        panel.contentView = Style.floating(root)
    }

    func show() {
        guard let host, let parent = host.window else { return }
        // Gather and validate menu commands BEFORE the palette steals first responder!
        collectCandidates(host: host, pane: host.activePane)
        searchField.stringValue = ""
        updateMatches()

        let parentFrame = parent.frame
        let size = CommandPaletteController.size
        let x = parentFrame.midX - size.width / 2
        let y = parentFrame.maxY - size.height - 76
        panel.setFrame(NSRect(x: x, y: y, width: size.width, height: size.height), display: false)
        parent.addChildWindow(panel, ordered: .above)
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(searchField)
        if let content = panel.contentView { Motion.arrive(content, scale: 0.96, duration: Motion.quick) }
    }

    private static let size = NSSize(width: 580, height: 420)

    func close() {
        guard !isClosing else { return }
        isClosing = true
        // The keyboard goes back to the window now; the panel fades on its own.
        let panel = panel
        panel.ignoresMouseEvents = true
        let away = {
            panel.parent?.removeChildWindow(panel)
            panel.orderOut(nil)
        }
        if let content = panel.contentView { Motion.leave(content, scale: 0.98, then: away) } else { away() }
        host?.window?.makeKeyAndOrderFront(nil)
        pane?.focus()
        onClosed?()
    }

    var onClosed: (() -> Void)?

    func windowDidResignKey(_ notification: Notification) {
        close()
    }

    // MARK: Gathering candidates

    private func collectCandidates(host: BrowserWindowController, pane: PaneController) {
        var list: [Candidate] = []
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

        for (path, info) in folderScores {
            list.append(Candidate(
                title: info.title, baseScore: info.score,
                kind: .folder(path: path, subtitle: info.subtitle, symbol: info.symbol)))
        }

        // 4. Items in the current folder (already loaded in memory).
        let currentItems = pane.items
        let currentSubtitle = L("In this folder")
        for item in currentItems {
            if item.isFolder {
                if folderScores[item.path] == nil {
                    list.append(Candidate(
                        title: item.displayName, baseScore: 90,
                        kind: .folder(path: item.path, subtitle: currentSubtitle, symbol: "folder")))
                }
            } else {
                list.append(Candidate(
                    title: item.displayName, baseScore: 70,
                    kind: .file(path: item.path, subtitle: currentSubtitle)))
            }
        }

        // 5. Every enabled menu command with its keyboard shortcut.
        if let mainMenu = NSApp.mainMenu {
            collectMenuCommands(from: mainMenu, prefix: [], into: &list)
        }

        candidates = list
        candidateTitles = list.map(\.title)
        candidateScores = list.map(\.baseScore)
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
        let matches = Core.fuzzyRank(
            query: query, candidates: candidateTitles, baseScores: candidateScores, maxResults: 60)
        rows = matches.map { Row(candidate: candidates[$0.index], positions: $0.positions) }
        tableView.reloadData()
        nothing.stringValue = rows.isEmpty ? L("No results for “%@”", query) : ""
        if !rows.isEmpty {
            tableView.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
            tableView.scrollRowToVisible(0)
        }
    }

    private func activateSelected(newTab: Bool) {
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

    func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? { PaletteRowView() }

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
    override var isEmphasized: Bool { get { true } set {} }
}

private final class PaletteCell: NSTableCellView, InkFollower {
    var isChosen = false {
        didSet {
            colorTitle(bright: isChosen)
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

    init(_ id: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        identifier = id

        titleLabel.lineBreakMode = .byTruncatingMiddle
        subtitleLabel.font = Style.look.font(11)
        subtitleLabel.textColor = Style.look.inkSoft
        subtitleLabel.lineBreakMode = .byTruncatingHead
        shortcutLabel.font = Style.look.font(12)
        shortcutLabel.textColor = Style.look.inkSoft
        shortcutLabel.alignment = .right
        shortcutLabel.setContentHuggingPriority(.required, for: .horizontal)
        shortcutLabel.setContentCompressionResistancePriority(.required, for: .horizontal)

        let textStack = NSStackView(views: [titleLabel, subtitleLabel])
        textStack.orientation = .vertical
        textStack.alignment = .leading
        textStack.spacing = 1
        // The text takes the slack, so shortcuts line up on the right.
        textStack.setHuggingPriority(.defaultLow - 1, for: .horizontal)

        let rowStack = NSStackView(views: [iconView, textStack, shortcutLabel])
        rowStack.spacing = 10
        rowStack.alignment = .centerY
        rowStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(rowStack)

        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: 24),
            iconView.heightAnchor.constraint(equalToConstant: 24),
            rowStack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            rowStack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -10),
            rowStack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ candidate: CommandPaletteController.Candidate, positions: [Int]) {
        titleLabel.attributedStringValue = PaletteCell.highlighted(candidate.title, byteOffsets: positions)
        switch candidate.kind {
        case let .folder(_, subtitle, symbol):
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            subtitleLabel.stringValue = subtitle
            subtitleLabel.isHidden = subtitle.isEmpty
            shortcutLabel.stringValue = ""
        case let .file(path, subtitle):
            iconView.image = UTType(filenameExtension: path.fileExtension).map(NSWorkspace.shared.icon(for:))
                ?? NSImage(systemSymbolName: "doc", accessibilityDescription: nil)
            subtitleLabel.stringValue = subtitle
            subtitleLabel.isHidden = subtitle.isEmpty
            shortcutLabel.stringValue = ""
        case let .command(_, shortcut, menuPath):
            iconView.image = NSImage(systemSymbolName: "command", accessibilityDescription: nil)
            subtitleLabel.stringValue = menuPath
            subtitleLabel.isHidden = menuPath.isEmpty
            shortcutLabel.stringValue = shortcut
        }
    }

    /// Matches are in the accent color, which disappears on the accent-colored
    /// selection; there their weight has to do.
    override var backgroundStyle: NSView.BackgroundStyle {
        didSet { if Style.look.isSystem { colorTitle(bright: backgroundStyle == .emphasized) } }
    }

    private func colorTitle(bright: Bool) {
        let look = Style.look
        let text = NSMutableAttributedString(attributedString: titleLabel.attributedStringValue)
        text.enumerateAttribute(.font, in: NSRange(location: 0, length: text.length)) { font, range, _ in
            let isMatch = (font as? NSFont) == PaletteCell.matchFont
            text.addAttribute(
                .foregroundColor, value: bright ? look.selectionInk : isMatch ? look.accent : look.ink, range: range)
        }
        titleLabel.attributedStringValue = text
    }

    private static var matchFont: NSFont { Style.look.font(13, .bold) }

    private static func highlighted(_ text: String, byteOffsets: [Int]) -> NSAttributedString {
        let attr = NSMutableAttributedString(string: text, attributes: [
            .font: Style.look.font(13),
            .foregroundColor: Style.look.ink,
        ])
        guard !byteOffsets.isEmpty else { return attr }
        let utf8 = text.utf8
        for offset in byteOffsets where offset >= 0 && offset < utf8.count {
            let start = utf8.index(utf8.startIndex, offsetBy: offset)
            let end = text.index(after: start)
            let range = NSRange(start..<end, in: text)
            attr.addAttributes([
                .font: PaletteCell.matchFont,
                .foregroundColor: Style.look.accent,
            ], range: range)
        }
        return attr
    }
}
