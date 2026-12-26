import AppKit
import os
import Quartz

/// One browsing area: a folder, how you got there, and what is selected. A
/// window has one, or two side by side.
final class PaneController: NSViewController {
    weak var host: BrowserWindowController?
    let store = FolderStore()
    private(set) var folder: String
    private(set) var viewMode = Preferences.viewMode

    private var back: [String] = []
    private var forward: [String] = []
    private var watcher: FolderWatcher?
    private var loading = 0

    private var content: FileViewController!
    private let contentHolder = Surface()
    private let backdrop = Surface()
    private var glass: NSVisualEffectView?
    private var placement: [NSLayoutConstraint] = []
    let shelfBar = ShelfBar()
    let bar = PaneBar()
    private let message = MessageView()
    private var batchRenameSheet: BatchRenameController?

    private var search: Core.Search?
    private var searchGeneration = 0
    private var searchFetchInFlight = false
    private var searchNeedsRefetch = false
    private var searchEntries: [Core.Entry] = []
    private var searchItemsByPath: [String: FileItem] = [:]
    private var searchSignpost: OSSignpostIntervalState?
    private var results: [FileItem] = []
    private(set) var searchText = ""
    private static let searchQueue = DispatchQueue(label: "found.search.results", qos: .userInitiated)

    private var measuring: [String: Core.Job] = [:]
    private var isRenaming = false
    private var lastTyped: TimeInterval = 0
    private var changedWhileRenaming: Set<String> = []
    /// A new order moves everything, so the list fades to it as a whole.
    private var isReordering = false

    /// Cached selection snapshot, invalidated whenever the view's selection changes.
    private var cachedSelection: [FileItem]?

    init(folder: String) {
        self.folder = folder
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    var isSearching: Bool { !searchText.isEmpty }
    var items: [FileItem] { isSearching ? results : store.items(in: folder) ?? [] }
    var selectionCount: Int { content?.selectionCount ?? 0 }
    var selection: [FileItem] {
        if let cachedSelection { return cachedSelection }
        let current = content?.selection ?? []
        cachedSelection = current
        return current
    }
    var canGoBack: Bool { !back.isEmpty }
    var canGoForward: Bool { !forward.isEmpty }

    func searchItem(atPath path: String) -> FileItem? { searchItemsByPath[path] }

    /// Whether commands go here, and whether there is another pane they could go to.
    var role = PaneBar.Role.only {
        didSet {
            bar.role = role
            // The shelf is one and the same everywhere; it stays with the pane
            // that "here" means.
            shelfBar.isWanted = role != .waiting
        }
    }

    // MARK: View

    override func loadView() {
        view = NSView()
        contentHolder.layer?.masksToBounds = true
        for part in [backdrop, contentHolder, shelfBar, bar] {
            part.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(part)
        }
        message.translatesAutoresizingMaskIntoConstraints = false
        contentHolder.addSubview(message)
        NSLayoutConstraint.activate([
            backdrop.topAnchor.constraint(equalTo: view.topAnchor),
            backdrop.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            backdrop.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            backdrop.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            shelfBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            shelfBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            message.centerXAnchor.constraint(equalTo: contentHolder.centerXAnchor),
            message.centerYAnchor.constraint(equalTo: contentHolder.centerYAnchor),
            message.widthAnchor.constraint(lessThanOrEqualTo: contentHolder.widthAnchor, constant: -40),
            view.widthAnchor.constraint(greaterThanOrEqualToConstant: 260),
        ])
        dress()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)
        bar.trail.onGo = { [weak self] in self?.go(to: $0) }
        bar.trail.onDrop = { [weak self] paths, folder, move in
            FileOperations.shared.transfer(paths, to: folder, move: move) { self?.show($0, in: folder) }
        }
        shelfBar.onCopyHere = { [weak self] in self?.copyShelfHere(nil) }
        shelfBar.onMoveHere = { [weak self] in self?.moveShelfHere(nil) }
        shelfBar.onClear = { [weak self] in self?.clearShelf(nil) }
        showContentView()
        NotificationCenter.default.addObserver(
            self, selector: #selector(preferencesChanged), name: Preferences.changed, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(cutChanged), name: Clipboard.cutChanged, object: nil)
        go(to: folder)
    }

    /// Surfaces of the theme, and where it wants the files and the bar.
    private func dress() {
        let look = Style.look
        let (sheet, strip) = (look.theme.window, look.theme.bar)
        backdrop.isHidden = look.isSystem
        backdrop.fill = look.isSystem ? nil : look.window
        backdrop.fillEnd = look.windowEnd
        contentHolder.fill = look.isSystem ? nil : look.list
        contentHolder.corner = sheet.corner
        contentHolder.outline = sheet.isOutlined ? look.line : nil
        if !sheet.isGlass {
            glass?.removeFromSuperview()
            glass = nil
        } else if glass == nil {
            let effect = NSVisualEffectView(frame: view.bounds)
            effect.material = .underWindowBackground
            effect.autoresizingMask = [.width, .height]
            view.addSubview(effect, positioned: .below, relativeTo: backdrop)
            glass = effect
        }

        let isTop = strip.edge == .top
        // An inset sheet starts under the toolbar instead of running behind it.
        let top = isTop ? bar.bottomAnchor : sheet.margin > 0 ? view.safeAreaLayoutGuide.topAnchor : view.topAnchor
        NSLayoutConstraint.deactivate(placement)
        placement = [
            contentHolder.topAnchor.constraint(equalTo: top, constant: isTop ? strip.margin : 0),
            contentHolder.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: sheet.margin),
            contentHolder.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -sheet.margin),
            contentHolder.bottomAnchor.constraint(equalTo: shelfBar.topAnchor, constant: isTop ? -sheet.margin : 0),
            bar.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: strip.margin),
            bar.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -strip.margin),
        ] + (isTop ? [
            bar.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            shelfBar.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ] : [
            shelfBar.bottomAnchor.constraint(equalTo: bar.topAnchor, constant: -strip.margin),
            bar.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -strip.margin),
        ])
        NSLayoutConstraint.activate(placement)
    }

    @objc private func restyle() {
        Motion.crossFade(view)
        dress()
        content.restyle()
        view.layoutSubtreeIfNeeded()
    }

    private func showContentView() {
        let mode = isSearching ? .list : viewMode
        let hadFocus = content.map { isFocused(in: $0.view) } ?? false
        cachedSelection = nil
        content?.view.removeFromSuperview()
        content?.removeFromParent()
        content = switch mode {
        case .icons: IconsViewController(pane: self)
        case .list: ListViewController(pane: self)
        case .columns: ColumnsViewController(pane: self)
        }
        addChild(content)
        content.view.frame = contentHolder.bounds
        content.view.autoresizingMask = [.width, .height]
        contentHolder.addSubview(content.view, positioned: .below, relativeTo: message)
        bar.showsSlider = mode == .icons
        content.reload(folder)
        if hadFocus { focus() }
    }

    private func isFocused(in view: NSView) -> Bool {
        (view.window?.firstResponder as? NSView)?.isDescendant(of: view) ?? false
    }

    func focus() { view.window?.makeFirstResponder(content.focusTarget) }

    /// Every icon on screen flies to its place in the new view, so you never
    /// lose sight of the files you were looking at.
    func setViewMode(_ mode: ViewMode) {
        guard mode != viewMode else { return }
        let selected = Set(selection.map(\.path))
        viewMode = mode
        Preferences.viewMode = mode
        // Search results are always a list; the choice shows once it is over.
        guard !isSearching else {
            host?.paneChanged(self)
            return
        }
        let before = content.visibleIcons()
        Motion.crossFade(contentHolder)
        showContentView()
        contentHolder.layoutSubtreeIfNeeded()
        if let first = before.first?.path, first != items.first?.path { content.scrollToTop(first) }
        content.select(selected, reveal: true)
        host?.paneChanged(self)
        contentHolder.layoutSubtreeIfNeeded()
        let after = Dictionary(content.visibleIcons().map { ($0.path, $0) }, uniquingKeysWith: { first, _ in first })
        let flying = Set(before.prefix(Motion.mostRows).map(\.path))
        content.forEachVisible { item, face in
            if flying.contains(item.path) { Motion.holdBack(face.iconView) }
        }
        Motion.fly(before.compactMap { old in
            guard let new = after[old.path] else { return nil }
            // Of the two pictures, the one from the larger icon has more to show.
            let image = new.frame.width > old.frame.width ? new.image : old.image
            return (.init(path: old.path, image: image, frame: old.frame), new.frame)
        }, over: view, fadesOut: false)
    }

    func setOrder(_ order: Core.Order) {
        guard order != store.order else { return }
        store.order = order
        Preferences.order = order
        isReordering = true
        if isSearching { fetchSearchResults() } else { store.loadedFolders.forEach { load($0) } }
    }

    @objc private func cutChanged() { content?.showCut() }

    /// Say in the bar what was just done here.
    func announce(_ text: String, symbol: String) { bar.announce(text, symbol: symbol) }

    /// Fly icons of these files, from where they are on screen, to `target`.
    func send(_ paths: Set<String>, to target: NSView) {
        let end = target.convert(target.bounds, to: nil)
        Motion.fly(content.visibleIcons(of: paths).map {
            ($0, CGRect(x: end.midX - 9, y: end.midY - 9, width: 18, height: 18))
        }, over: view, fadesOut: true, duration: 0.32)
    }

    func liftSelection(scale: CGFloat) {
        Motion.lift(content.visibleIcons(of: Set(selection.map(\.path))), over: view, scale: scale)
    }

    var contentArea: NSView { contentHolder }

    @objc private func preferencesChanged() {
        store.loadedFolders.forEach { load($0) }
        if isSearching { startSearch(searchText) }
        if Preferences.showFolderSizes { measure(folder) } else { measuring = [:] }
    }

    /// The pane just became wider or narrower in one step.
    func showNewWidth() {
        if !content.glidesToNewWidth { Motion.crossFade(view, duration: Motion.quick) }
    }

    // MARK: Going places

    enum HistoryStep { case new, back, forward }

    func go(to path: String, selecting: Set<String> = [], step: HistoryStep = .new) {
        let path = path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
        loading += 1
        let attempt = loading
        let signpostID = Perf.signposter.makeSignpostID()
        let openInterval = Perf.signposter.beginInterval("FolderOpen", id: signpostID)
        let t0 = Perf.logTiming ? CFAbsoluteTimeGetCurrent() : 0
        store.load(path) { [weak self] result in
            guard let self, attempt == self.loading else {
                Perf.signposter.endInterval("FolderOpen", openInterval)
                return
            }
            if Perf.logTiming {
                Perf.report("FolderOpen.bg(\(path.fileName))", ms: (CFAbsoluteTimeGetCurrent() - t0) * 1000)
            }
            Perf.measureMain("FolderOpen.main(\(path.fileName))") {
                self.arrive(at: path, result, selecting: selecting, step: step)
            }
            Perf.signposter.endInterval("FolderOpen", openInterval)
        }
    }

    private func arrive(
        at path: String, _ result: Result<FolderStore.LoadResult, Error>,
        selecting: Set<String>, step: HistoryStep
    ) {
        if path != folder {
            switch step {
            case .new:
                back.append(folder)
                forward = []
            case .back:
                back.removeLast()
                forward.append(folder)
            case .forward:
                forward.removeLast()
                back.append(folder)
            }
        }
        // The first folder of a window comes with the window.
        if path != folder, content.view.window != nil {
            let heading: Motion.Heading = step == .forward || path.isInside(folder) ? .inward
                : step == .back || folder.isInside(path) ? .outward : .elsewhere
            Motion.replace(content.movingPart, in: contentHolder, heading: heading)
        }
        folder = path
        Preferences.lastFolder = path
        measuring = [:]
        cachedSelection = nil
        store.forget(outside: path)
        watcher = FolderWatcher(root: path) { [weak self] in self?.changed($0) }
        if isSearching {
            endSearch()
        } else {
            content.reload(path)
        }
        content.select(selecting, reveal: true)
        if case .failure(let error) = result {
            message.show(error: error as! Core.Failure)
        } else {
            FrecencyStore.shared.recordVisit(path)
            showEmptyMessage()
        }
        if Preferences.showFolderSizes { measure(path) }
        bar.showFreeSpace(of: path)
        host?.paneChanged(self)
    }

    private func showEmptyMessage() {
        if !items.isEmpty {
            message.hide()
        } else if isSearching {
            search?.isFinished == true
                ? message.show(
                    L("No results for “%@”", searchText),
                    detail: L("Looked in “%@” and everything inside it.", FileItem.shown(folder.fileName)),
                    symbol: "magnifyingglass")
                : message.show(L("Searching…"), symbol: "magnifyingglass")
        } else {
            message.show(L("This folder is empty"), detail: L("Drop files here to add them."), symbol: "folder")
        }
    }

    /// Load a folder below this one, or refresh one already on show using row-level diffs.
    func load(_ path: String, then done: (() -> Void)? = nil) {
        let isNew = store.items(in: path) == nil
        let signpostID = Perf.signposter.makeSignpostID()
        let refreshInterval = Perf.signposter.beginInterval("FolderRefresh", id: signpostID)
        let t0 = Perf.logTiming ? CFAbsoluteTimeGetCurrent() : 0
        // Changing rows would end the editing, so the news waits for it. The
        // store must wait too, or it and the view would no longer agree.
        let postpone = { [weak self] in
            guard let self, self.isRenaming else { return false }
            Perf.signposter.endInterval("FolderRefresh", refreshInterval)
            self.changedWhileRenaming.insert(path)
            return true
        }
        store.load(path, postpone: postpone) { [weak self] result in
            defer { Perf.signposter.endInterval("FolderRefresh", refreshInterval) }
            guard let self, path.isInside(self.folder) else { return }
            guard case .success(let loaded) = result else { return }
            if Perf.logTiming {
                Perf.report("FolderRefresh.bg(\(path.fileName))", ms: (CFAbsoluteTimeGetCurrent() - t0) * 1000)
            }
            if !self.isSearching {
                self.cachedSelection = nil
                if self.isReordering, path == self.folder {
                    self.isReordering = false
                    if loaded.diff.shouldReloadAll { Motion.crossFade(self.contentHolder) }
                }
                Perf.measureMain("FolderRefresh.main(\(path.fileName), reloadAll=\(loaded.diff.shouldReloadAll))") {
                    self.content.apply(diff: loaded.diff, in: path, oldCount: loaded.oldCount)
                    if path == self.folder { self.showEmptyMessage() }
                }
            }
            done?()
            if Preferences.showFolderSizes, self.measuring[path] == nil,
               isNew || loaded.items.contains(where: { $0.entry.isDirectory && $0.entry.size == nil }) {
                self.measure(path)
            }
        }
    }

    private func changed(_ folders: Set<String>) {
        guard folder.isFolder else {
            var parent = folder
            while !parent.isFolder, parent != "/" { parent = parent.parentFolder }
            return go(to: parent)
        }
        store.loadedFolders.filter(folders.contains).forEach { load($0) }
    }

    /// Select items that an operation just made, wherever they are on show.
    func show(_ paths: [String], in folder: String) {
        guard !isSearching, store.items(in: folder) != nil else { return }
        load(folder) { [weak self] in self?.content.select(Set(paths), reveal: true) }
    }

    func select(_ paths: Set<String>) { content.select(paths, reveal: true) }

    // MARK: Folder sizes (push-notified from Rust, zero polling timers)

    private func measure(_ path: String) {
        let folders = (store.items(in: path) ?? []).filter(\.entry.isDirectory).map(\.path)
        guard !folders.isEmpty else { return }
        let job = Core.measure(folders)
        measuring[path] = job
        var done: UInt64 = 0
        job.observe { [weak self] in
            guard let self, self.measuring[path] === job else { return }
            let state = job.progress
            if state.items_done != done {
                done = state.items_done
                self.load(path)
            }
            if state.finished {
                self.measuring[path] = nil
            }
        }
    }

    // MARK: Searching (push-notified, sorted and diffed off the main thread)

    func setSearch(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard text != searchText else { return }
        text.isEmpty ? endSearch() : startSearch(text)
    }

    private func startSearch(_ text: String) {
        let wasSearching = isSearching
        if let state = searchSignpost {
            Perf.signposter.endInterval("Search", state)
            searchSignpost = nil
        }
        searchText = text
        searchGeneration += 1
        searchFetchInFlight = false
        searchNeedsRefetch = false
        results = []
        searchEntries = []
        searchItemsByPath = [:]
        cachedSelection = nil

        let signpostID = Perf.signposter.makeSignpostID()
        searchSignpost = Perf.signposter.beginInterval("Search", id: signpostID)

        let search = Core.Search(root: folder, query: text, showHidden: Preferences.showHidden)
        self.search = search
        if !wasSearching {
            Motion.crossFade(contentHolder)
            showContentView()
        } else {
            content.reload(folder)
        }

        var lastSeenCount = -1
        search.observe { [weak self] in
            guard let self, self.search === search else { return }
            let finished = search.isFinished
            let count = search.count
            if count != lastSeenCount {
                lastSeenCount = count
                self.fetchSearchResults()
            }
            if finished {
                if let state = self.searchSignpost {
                    Perf.signposter.endInterval("Search", state)
                    self.searchSignpost = nil
                }
                self.showEmptyMessage()
                self.selectionChanged()
            }
        }
        showEmptyMessage()
        selectionChanged()
    }

    /// Search again after an operation changed what was found.
    func refreshSearch() { startSearch(searchText) }

    private func fetchSearchResults() {
        guard let search else { return }
        if searchFetchInFlight {
            searchNeedsRefetch = true
            return
        }
        searchFetchInFlight = true
        searchNeedsRefetch = false
        let generation = searchGeneration
        let order = store.order
        let oldEntries = searchEntries
        let signpostID = Perf.signposter.makeSignpostID()
        let fetchInterval = Perf.signposter.beginInterval("SearchFetch", id: signpostID)

        PaneController.searchQueue.async { [weak self] in
            let newEntries = search.results(order: order)
            let diff = ListDiff.compute(
                old: oldEntries, new: newEntries,
                id: \.path, changed: { $0.differs(from: $1) })
            let inserted: [Int: FileItem]
            if diff.shouldReloadAll {
                inserted = [:]
            } else {
                var map: [Int: FileItem] = Dictionary(minimumCapacity: diff.insertions.count)
                for idx in diff.insertions { map[idx] = FileItem(newEntries[idx]) }
                inserted = map
            }
            Perf.signposter.endInterval("SearchFetch", fetchInterval)

            DispatchQueue.main.async {
                guard let self, self.searchGeneration == generation else { return }
                let oldCount = self.results.count
                if !diff.shouldReloadAll, oldCount == oldEntries.count {
                    var current = self.results
                    for idx in diff.removals.reversed() {
                        self.searchItemsByPath.removeValue(forKey: current[idx].path)
                        current.remove(at: idx)
                    }
                    for move in diff.tableMoves {
                        let item = current.remove(at: move.from)
                        current.insert(item, at: move.to)
                    }
                    for idx in diff.insertions {
                        let item = inserted[idx] ?? FileItem(newEntries[idx])
                        current.insert(item, at: idx)
                        self.searchItemsByPath[item.path] = item
                    }
                    for idx in diff.updates {
                        current[idx].update(newEntries[idx])
                    }
                    self.results = current
                    self.searchEntries = newEntries
                    self.cachedSelection = nil
                    self.content.apply(diff: diff, in: self.folder, oldCount: oldCount)
                } else {
                    let known = self.searchItemsByPath
                    var nextMap: [String: FileItem] = Dictionary(minimumCapacity: newEntries.count)
                    self.results = newEntries.map { entry in
                        let item = known[entry.path] ?? FileItem(entry)
                        item.update(entry)
                        nextMap[item.path] = item
                        return item
                    }
                    self.searchItemsByPath = nextMap
                    self.searchEntries = newEntries
                    self.cachedSelection = nil
                    self.content.reload(self.folder)
                }
                self.showEmptyMessage()
                self.searchFetchInFlight = false
                if self.searchNeedsRefetch {
                    self.fetchSearchResults()
                }
            }
        }
    }

    private func endSearch() {
        if let state = searchSignpost {
            Perf.signposter.endInterval("Search", state)
            searchSignpost = nil
        }
        searchGeneration += 1
        searchFetchInFlight = false
        searchNeedsRefetch = false
        search = nil
        results = []
        searchEntries = []
        searchItemsByPath = [:]
        searchText = ""
        cachedSelection = nil
        Motion.crossFade(contentHolder)
        showContentView()
        showEmptyMessage()
        host?.paneChanged(self)
    }

    // MARK: Selection

    func selectionChanged() {
        guard isViewLoaded, content != nil else { return }
        cachedSelection = nil
        let selCount = content.selectionCount
        let selected: [FileItem]
        if selCount == 0 {
            selected = []
            cachedSelection = []
            bar.status = isSearching && search?.isFinished == false
                ? L("Searching… %@", Format.count(items.count)) : Format.count(items.count)
        } else {
            selected = selection
            var totalBytes: Int64 = 0
            var allSized = true
            for item in selected {
                if let sz = item.entry.size {
                    totalBytes += sz
                } else {
                    allSized = false
                    break
                }
            }
            bar.status = L("%1$d of %2$d selected", selected.count, content.count)
                + (allSized ? " · " + Format.size(totalBytes) : "")
        }
        // Search results come from all over, so say where the chosen one is.
        bar.path = isSearching && selected.count == 1 ? selected[0].path : content.targetFolder
        host?.selectionChanged(in: self, selection: selected)
        if QLPreviewPanel.sharedPreviewPanelExists(), let panel = QLPreviewPanel.shared(),
           panel.isVisible, panel.dataSource === self { panel.reloadData() }
    }

    /// Keys that mean something here. Returns false to let the view have it.
    func handleKey(_ event: NSEvent) -> Bool {
        guard event.modifierFlags.isDisjoint(with: [.command, .control, .option, .shift]) else { return false }
        // A space in the middle of typing a name to jump to is part of the name.
        let isTyping = event.timestamp - lastTyped < 1
        if event.specialKey == nil { lastTyped = event.timestamp }
        switch event.charactersIgnoringModifiers {
        case " " where !isTyping:
            lastTyped = 0
            togglePreview(nil)
        case "\r", "\u{3}": renameSelection(nil)
        case "\u{1b}" where isSearching: endSearch()
        default: return false
        }
        return true
    }

    func beginRenaming(_ item: FileItem) {
        guard let field = content.nameField(for: item) else { return }
        isRenaming = true
        field.edit(name: FileItem.shown(item.entry.name)) { [weak self] name in
            guard let self else { return }
            self.isRenaming = false
            self.focus()
            let waiting = self.changedWhileRenaming
            self.changedWhileRenaming = []
            if let name, let renamed = FileOperations.shared.rename(item.path, to: name) {
                self.isSearching ? self.startSearch(self.searchText) : self.show([renamed], in: item.path.parentFolder)
            }
            waiting.forEach { self.load($0) }
        }
    }

    func beginBatchRenaming(_ items: [FileItem]) {
        guard items.count > 1, let window = view.window else { return }
        // Renaming a folder moves what is inside it, so those would not be found.
        let items = items.filter { item in !items.contains { $0 !== item && item.path.isInside($0.path) } }
        let controller = BatchRenameController(items: items) { [weak self] pairs in
            guard let self else { return }
            self.batchRenameSheet = nil
            guard let renamed = FileOperations.shared.batchRename(pairs) else { return }
            let affectedFolders = Set(pairs.map { $0.from.parentFolder })
            if self.isSearching {
                self.refreshSearch()
            } else if affectedFolders.count == 1, let folder = affectedFolders.first {
                self.show(renamed, in: folder)
            } else {
                affectedFolders.forEach { self.load($0) }
            }
        }
        batchRenameSheet = controller
        controller.beginSheet(for: window) { [weak self] in
            self?.batchRenameSheet = nil
            self?.focus()
        }
    }

    var target: String { content.targetFolder }
    /// Step through history, used by the pane's actions.
    func goBack() { if let last = back.last { go(to: last, selecting: [folder], step: .back) } }
    func goForward() { if let next = forward.last { go(to: next, step: .forward) } }
}

// MARK: - Quick Look

extension PaneController: QLPreviewPanelDataSource, QLPreviewPanelDelegate {
    override func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool { true }

    override func beginPreviewPanelControl(_ panel: QLPreviewPanel!) {
        panel.dataSource = self
        panel.delegate = self
    }

    override func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
        panel.dataSource = nil
        panel.delegate = nil
    }

    func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int { selectionCount }

    func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> QLPreviewItem! {
        let selected = selection
        return selected.indices.contains(index) ? selected[index].url as NSURL : nil
    }

    /// Arrow keys keep moving the selection while the preview is open.
    func previewPanel(_ panel: QLPreviewPanel!, handle event: NSEvent!) -> Bool {
        guard event.type == .keyDown, event.specialKey != nil else { return false }
        content.focusTarget.keyDown(with: event)
        return true
    }

    @objc func togglePreview(_ sender: Any?) {
        guard let panel = QLPreviewPanel.shared() else { return }
        if panel.isVisible {
            panel.orderOut(nil)
        } else if selectionCount > 0 {
            panel.makeKeyAndOrderFront(nil)
        }
    }
}
