import AppKit
import os
import Quartz

/// One browsing area: a folder, how you got there, and what is selected. A
/// window has one, or two side by side.
final class PaneController: NSViewController {
    weak var host: BrowserWindowController?
    let store: FolderStore
    private(set) var folder: String
    /// How this folder is shown. Always what `ViewSettings` says about it.
    private(set) var options: ViewOptions
    var viewMode: ViewMode { options.mode }
    private var look = Look()

    private var back: [String] = []
    private var forward: [String] = []
    private var watcher: FolderWatcher?
    private var loading = 0

    private var content: FileViewController!
    private var activeMode: ViewMode?
    /// Cached view controllers for the current folder so switching views stays instant.
    /// Evicted whenever the pane navigates to a different folder.
    private var cachedContent: [ViewMode: (controller: FileViewController, version: Int)] = [:]
    private var contentVersion = 0
    private let contentHolder = Surface()
    private let backdrop = Surface()
    private var glass: NSVisualEffectView?
    private var placement: [NSLayoutConstraint] = []
    let shelfBar = ShelfBar()
    let bar = PaneBar()
    private let message = MessageView()
    private var batchRenameSheet: BatchRenameController?

    private var search: Core.Search?
    private var pendingSearch: DispatchWorkItem?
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
    private(set) var isRenaming = false
    /// False while rows must appear in place. A row that slides in is put into
    /// another view when it lands, which would end the typing of its name.
    private(set) var movesRows = true
    private var lastTyped: TimeInterval = 0
    private var changedWhileRenaming: Set<String> = []
    /// A new order moves everything, so the list fades to it as a whole.
    private var isReordering = false

    /// Cached selection snapshot, invalidated whenever the view's selection changes.
    private var cachedSelection: [FileItem]?

    /// Set until the tab this is in has been looked at. Nothing is read before.
    private(set) var isAsleep = true

    init(_ state: TabState.Pane) {
        folder = state.folder
        back = state.back
        forward = state.forward
        options = ViewSettings.shared.options(for: folder)
        store = FolderStore(listing: options.listing)
        super.init(nibName: nil, bundle: nil)
    }

    var state: TabState.Pane {
        .init(folder: folder, back: back.suffix(PaneController.mostHistory), forward: forward.suffix(PaneController.mostHistory))
    }
    private static let mostHistory = 50

    func wake() {
        guard isAsleep else { return }
        isAsleep = false
        // It may have been closed for days, and the folder is gone since.
        let last = folder
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let place = PaneController.nearest(to: last)
            DispatchQueue.main.async {
                guard let self, self.loading == 0 else { return }
                self.folder = place
                self.go(to: place)
            }
        }
    }

    /// `folder`, or what is left of the way to it.
    private static func nearest(to folder: String) -> String {
        var place = folder
        while !place.isFolder, place != "/" { place = place.parentFolder }
        return place != folder && ["/", "/Volumes"].contains(place) ? NSHomeDirectory() : place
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
        bar.trail.onOpenTab = { [weak self] in self?.host?.openTab($0) }
        bar.trail.onEdit = { [weak self] in self?.editPath(nil) }
        bar.trail.onMenu = { [weak self] in self?.pathMenu(for: $0) }
        bar.onPaste = { [weak self] in self?.paste(nil) }
        bar.trail.onDrop = { [weak self] paths, folder, move in
            FileOperations.shared.transfer(paths, to: folder, move: move) { self?.show($0, in: folder) }
        }
        bar.onIconSize = { [weak self] size in self?.changeOptions { $0.iconSize = size } }
        bar.iconSize = options.iconSize
        bar.viewOptions.target = self
        shelfBar.onCopyHere = { [weak self] in self?.copyShelfHere(nil) }
        shelfBar.onMoveHere = { [weak self] in self?.moveShelfHere(nil) }
        shelfBar.onClear = { [weak self] in self?.clearShelf(nil) }
        showContentView()
        NotificationCenter.default.addObserver(
            self, selector: #selector(preferencesChanged), name: Preferences.changed, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(viewSettingsChanged), name: ViewSettings.changed, object: nil)
        NotificationCenter.default.addObserver(
            self, selector: #selector(cutChanged), name: Clipboard.cutChanged, object: nil)
    }

    /// Surfaces of the theme, and where it wants the files and the bar.
    private func dress() {
        let look = Style.look
        let (sheet, strip) = (look.theme.window, look.theme.bar)
        backdrop.isHidden = look.isSystem
        backdrop.fill = look.isSystem ? nil : look.window
        backdrop.fillMiddle = look.windowMiddle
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
        // Views kept for later still have the old look; make new ones when asked.
        evictInactiveContent()
        content.restyle()
        view.layoutSubtreeIfNeeded()
    }

    @discardableResult
    private func showContentView(selecting: Set<String>? = nil) -> (reused: Bool, synced: Bool, resized: Bool) {
        let mode: ViewMode = isSearching ? .list : viewMode
        let hadFocus = content.map { isFocused(in: $0.view) } ?? false
        cachedSelection = nil

        if content != nil, activeMode == mode {
            content.reload(folder)
            if hadFocus { focus() }
            return (true, false, false)
        }

        let previous = content
        let previousMode = activeMode
        let reused: Bool
        let synced: Bool
        var resized = false
        if !isSearching, let cached = cachedContent[mode] {
            content = cached.controller
            if content.view.frame != contentHolder.bounds {
                content.view.frame = contentHolder.bounds
                resized = true
            }
            content.view.isHidden = false
            reused = true
            if cached.version != contentVersion {
                // It may still show another folder, seen with other options.
                content.showOptions()
                if let selecting { content.reload(folder, selecting: selecting) } else { content.reload(folder) }
                cachedContent[mode] = (content, contentVersion)
                synced = false
            } else {
                synced = true
            }
        } else {
            let created: FileViewController = switch mode {
            case .icons: IconsViewController(pane: self)
            case .list: ListViewController(pane: self)
            case .columns: ColumnsViewController(pane: self)
            }
            content = created
            addChild(created)
            created.view.frame = contentHolder.bounds
            created.view.autoresizingMask = [.width, .height]
            contentHolder.addSubview(created.view, positioned: .below, relativeTo: message)
            created.reload(folder)
            if !isSearching {
                cachedContent[mode] = (created, contentVersion)
            }
            reused = false
            synced = false
        }

        activeMode = mode
        bar.showsSlider = mode == .icons
        // Move focus before hiding/removing the old view so AppKit does not walk
        // the entire window key-view loop searching for a replacement responder.
        if hadFocus { focus() }

        if let previous, previous !== content {
            if !isSearching, let oldMode = previousMode {
                cachedContent[oldMode] = (previous, contentVersion)
                previous.view.isHidden = true
            } else {
                previous.view.removeFromSuperview()
                previous.removeFromParent()
                if let oldMode = previousMode { cachedContent.removeValue(forKey: oldMode) }
            }
        }
        return (reused, synced, resized)
    }

    /// Let go of the views that are not on show. Another folder does not need
    /// that: one view of each kind stays and is filled again when its turn
    /// comes, which takes less than half as long as making a new one.
    private func evictInactiveContent() {
        let active = content
        for (mode, entry) in cachedContent where entry.controller !== active {
            entry.controller.view.removeFromSuperview()
            entry.controller.removeFromParent()
            cachedContent.removeValue(forKey: mode)
        }
    }

    private func isFocused(in view: NSView) -> Bool {
        (view.window?.firstResponder as? NSView)?.isDescendant(of: view) ?? false
    }

    func focus() { view.window?.makeFirstResponder(content.focusTarget) }

    // MARK: View options

    func setViewMode(_ mode: ViewMode) { changeOptions { $0.mode = mode } }
    func setOrder(_ order: Core.Order) { changeOptions { $0.order = order } }

    /// Someone changed the view while looking at this folder. The settings
    /// decide what that means; this pane follows them like all others.
    func changeOptions(_ edit: (inout ViewOptions) -> Void) {
        if let news = ViewSettings.shared.change(from: folder, edit) { announce(news, symbol: "checkmark.circle") }
    }

    @objc private func viewSettingsChanged() {
        if let expected = store.expected {
            store.expected?.listing = ViewSettings.shared.options(for: expected.folder).listing
        }
        bar.viewOptions.source = ViewSettings.shared.source(of: folder)
        let old = options
        options = ViewSettings.shared.options(for: folder)
        guard options != old else { return }
        if options.listing != old.listing { listAgain(hiddenChanged: options.showsHidden != old.showsHidden) }
        if options.mode != old.mode { showViewMode() }
        allContent.forEach { $0.showOptions() }
        bar.iconSize = options.iconSize
    }

    private func listAgain(hiddenChanged: Bool) {
        store.listing = options.listing
        contentVersion += 1
        isReordering = true
        // Also while searching, or the folder would be in its old order afterwards.
        store.loadedFolders.forEach { load($0) }
        if isSearching { hiddenChanged ? startSearch(searchText) : fetchSearchResults() }
    }

    /// The view on show and those kept for this folder.
    private var allContent: [FileViewController] {
        cachedContent.values.map(\.controller).filter { $0 !== content } + [content]
    }

    /// Settings about files that hold in every folder.
    private struct Look: Equatable {
        let density = Preferences.rowDensity
        let dates = Preferences.dateStyle
        let extensions = Preferences.showsExtensions
        let folderSizes = Preferences.showFolderSizes
    }

    @objc private func preferencesChanged() {
        let old = look
        look = Look()
        guard look != old else { return }
        allContent.forEach { $0.showLook() }
        guard look.folderSizes != old.folderSizes else { return }
        if look.folderSizes { store.loadedFolders.forEach { measure($0) } } else { measuring = [:] }
    }

    /// Every icon on screen flies to its place in the new view, so you never
    /// lose sight of the files you were looking at.
    private func showViewMode() {
        let selected = Set(selection.map(\.path))
        // Search results are always a list; the choice shows once it is over.
        guard !isSearching else {
            host?.paneChanged(self)
            return
        }
        let before = content.visibleIcons()
        Motion.crossFade(contentHolder)
        let state = showContentView()
        let firstBefore = before.first?.path
        let needsScroll: Bool
        if state.reused && state.synced {
            needsScroll = firstBefore != nil && firstBefore != content.visibleIcons().first?.path
        } else {
            needsScroll = firstBefore != nil && firstBefore != items.first?.path
        }
        var didChangeLayout = !state.reused || !state.synced || state.resized
        if needsScroll || !selected.isEmpty {
            if didChangeLayout { contentHolder.layoutSubtreeIfNeeded() }
            if let first = firstBefore, needsScroll {
                content.scrollToTop(first)
                didChangeLayout = true
            }
            if !selected.isEmpty {
                content.select(selected, reveal: true)
                didChangeLayout = true
            }
        } else if state.reused {
            let hadSelection = content.selectionCount > 0
            if hadSelection || viewMode == .columns {
                content.select([], reveal: false)
                if hadSelection { didChangeLayout = true }
            }
        }
        host?.paneChanged(self)
        if didChangeLayout { contentHolder.layoutSubtreeIfNeeded() }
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

    @objc private func cutChanged() {
        contentVersion += 1
        content?.showCut()
    }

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

    /// The pane just became wider or narrower in one step.
    func showNewWidth() {
        if !content.glidesToNewWidth { Motion.crossFade(view, duration: Motion.quick) }
    }

    // MARK: Going places

    /// `stay` is for a folder that has moved: the same one at another path.
    enum HistoryStep { case new, back, forward, stay }

    func go(to path: String, selecting: Set<String> = [], step: HistoryStep = .new) {
        let path = path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
        loading += 1
        let attempt = loading
        ViewSettings.shared.locate(path) { [weak self] in
            guard let self, attempt == self.loading else { return }
            self.open(path, selecting: selecting, step: step, attempt: attempt)
        }
    }

    private func open(_ path: String, selecting: Set<String>, step: HistoryStep, attempt: Int) {
        store.expected = (path, ViewSettings.shared.options(for: path).listing)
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
        let changedFolder = path != folder
        if changedFolder {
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
            case .stay: break
            }
        }
        let heading: Motion.Heading = step == .forward || path.isInside(folder) ? .inward
            : step == .back || folder.isInside(path) ? .outward : .elsewhere
        folder = path
        options = ViewSettings.shared.options(for: path)
        let isListedAnew = store.listing != options.listing
        store.listing = options.listing
        store.expected = nil
        bar.viewOptions.source = ViewSettings.shared.source(of: path)
        bar.iconSize = options.iconSize
        contentVersion += 1
        if changedFolder { bar.viewOptions.closeOptions() }
        Preferences.lastFolder = path
        measuring = [:]
        cachedSelection = nil
        store.forget(outside: path)
        watcher = FolderWatcher(root: path, since: try? result.get().asOf) { [weak self] in self?.changed($0) }
        if isSearching {
            content.showOptions()
            endSearch()
            content.select(selecting, reveal: true)
        } else if activeMode != viewMode {
            // This folder is shown another way than the one before it.
            showContentView(selecting: selecting)
            if !selecting.isEmpty {
                contentHolder.layoutSubtreeIfNeeded()
                content.select(selecting, reveal: true)
            }
        } else {
            content.showOptions()
            content.reload(path, selecting: selecting)
            if let mode = activeMode { cachedContent[mode] = (content, contentVersion) }
        }
        // The first folder of a window comes with the window.
        if changedFolder, content.view.window != nil {
            Motion.replace(content.movingPart, in: contentHolder, heading: heading)
        }
        // Folders below this one that stay loaded were listed the old way.
        if isListedAnew { store.loadedFolders.filter { $0 != path }.forEach { load($0) } }
        if case .failure(let error) = result {
            message.show(error: error as! Core.Failure)
        } else {
            FrecencyStore.shared.recordVisit(path)
            showEmptyMessage()
        }
        if Preferences.showFolderSizes { measure(path) }
        bar.folder = path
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
        updateSearchHorizontalScroller()
    }

    /// Load a folder below this one, or refresh one already on show using row-level diffs.
    func load(_ path: String, movingRows: Bool = true, then done: (() -> Void)? = nil) {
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
                if !loaded.diff.isEmpty { self.contentVersion += 1 }
                if self.isReordering, path == self.folder {
                    self.isReordering = false
                    if loaded.diff.shouldReloadAll { Motion.crossFade(self.contentHolder) }
                }
                Perf.measureMain("FolderRefresh.main(\(path.fileName), reloadAll=\(loaded.diff.shouldReloadAll))") {
                    self.movesRows = movingRows
                    self.content.apply(diff: loaded.diff, in: path, oldCount: loaded.oldCount)
                    self.movesRows = true
                    if path == self.folder { self.showEmptyMessage() }
                }
                if let mode = self.activeMode { self.cachedContent[mode] = (self.content, self.contentVersion) }
            }
            done?()
            if Preferences.showFolderSizes, self.measuring[path] == nil,
               isNew || loaded.items.contains(where: { $0.entry.isDirectory && $0.entry.size == nil }) {
                self.measure(path)
            }
        }
    }

    private func changed(_ folders: Set<String>) {
        SidebarStore.shared.filesChanged(in: folders)
        guard folder.isFolder else { return followFolder() }
        store.loadedFolders.filter(folders.contains).forEach { load($0) }
    }

    /// The folder is no longer here. If it was renamed or moved, go along with
    /// it; if it is gone, to what is left of the way to it.
    private func followFolder() {
        let (gone, attempt) = (folder, loading)
        watcher?.findFolder { [weak self] place in
            guard let self, self.folder == gone, self.loading == attempt, !gone.isFolder else { return }
            guard let place else { return self.go(to: PaneController.nearest(to: gone)) }
            self.back = self.back.map { $0.following(gone, to: place) }
            self.forward = self.forward.map { $0.following(gone, to: place) }
            self.go(to: place, selecting: Set(self.selection.map { $0.path.following(gone, to: place) }), step: .stay)
        }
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

    private func startSearch(_ text: String, immediate: Bool = false) {
        let wasSearching = isSearching
        let hadResults = !results.isEmpty
        pendingSearch?.cancel()
        pendingSearch = nil
        if let state = searchSignpost {
            Perf.signposter.endInterval("Search", state)
            searchSignpost = nil
        }
        searchText = text
        contentVersion += 1
        evictInactiveContent()
        searchGeneration += 1
        let generation = searchGeneration
        searchFetchInFlight = false
        searchNeedsRefetch = false
        let oldSearch = search
        let oldResults = results
        let oldEntries = searchEntries
        let oldMap = searchItemsByPath
        search = nil
        results = []
        searchEntries = []
        searchItemsByPath = [:]
        cachedSelection = nil
        if oldSearch != nil || !oldResults.isEmpty || !oldEntries.isEmpty || !oldMap.isEmpty {
            PaneController.searchQueue.async {
                _ = (oldSearch, oldResults, oldEntries, oldMap)
            }
        }

        let signpostID = Perf.signposter.makeSignpostID()
        searchSignpost = Perf.signposter.beginInterval("Search", id: signpostID)

        if !wasSearching {
            Motion.crossFade(contentHolder)
            if content is ListViewController {
                // Reload while empty first so unhiding the Location column touches zero rows.
                content.reload(folder)
                (content as? ListViewController)?.fitColumns()
            } else {
                showContentView()
                (content as? ListViewController)?.fitColumns()
            }
        } else if hadResults {
            content.reload(folder)
        }

        let launch = { [weak self] in
            guard let self, self.searchGeneration == generation, self.isSearching else { return }
            self.pendingSearch = nil
            let search = Core.Search(root: self.folder, query: text, showHidden: self.options.showsHidden)
            self.search = search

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
        }

        if immediate {
            launch()
        } else {
            // Brief coalesce during rapid typing avoids spawning redundant search threads per letter.
            let work = DispatchWorkItem(block: launch)
            pendingSearch = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.045, execute: work)
        }

        showEmptyMessage()
        selectionChanged()
    }

    /// Search again after an operation changed what was found.
    func refreshSearch() { startSearch(searchText, immediate: true) }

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
            let prebuiltItems: [FileItem]?
            let prebuiltMap: [String: FileItem]?
            if diff.shouldReloadAll {
                inserted = [:]
                if oldEntries.isEmpty {
                    var items: [FileItem] = []
                    var map: [String: FileItem] = Dictionary(minimumCapacity: newEntries.count)
                    items.reserveCapacity(newEntries.count)
                    for entry in newEntries {
                        let item = FileItem(entry)
                        items.append(item)
                        map[entry.path] = item
                    }
                    prebuiltItems = items
                    prebuiltMap = map
                } else {
                    prebuiltItems = nil
                    prebuiltMap = nil
                }
            } else {
                var map: [Int: FileItem] = Dictionary(minimumCapacity: diff.insertions.count)
                for idx in diff.insertions { map[idx] = FileItem(newEntries[idx]) }
                inserted = map
                prebuiltItems = nil
                prebuiltMap = nil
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
                    if let prebuiltItems, let prebuiltMap, self.searchItemsByPath.isEmpty {
                        self.results = prebuiltItems
                        self.searchItemsByPath = prebuiltMap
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
                    }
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
        pendingSearch?.cancel()
        pendingSearch = nil
        if let state = searchSignpost {
            Perf.signposter.endInterval("Search", state)
            searchSignpost = nil
        }
        searchGeneration += 1
        searchFetchInFlight = false
        searchNeedsRefetch = false
        let oldSearch = search
        let oldResults = results
        let oldEntries = searchEntries
        let oldMap = searchItemsByPath
        search = nil
        results = []
        searchEntries = []
        searchItemsByPath = [:]
        searchText = ""
        contentVersion += 1
        evictInactiveContent()
        cachedSelection = nil
        if oldSearch != nil || !oldResults.isEmpty || !oldEntries.isEmpty || !oldMap.isEmpty {
            PaneController.searchQueue.async {
                _ = (oldSearch, oldResults, oldEntries, oldMap)
            }
        }
        Motion.crossFade(contentHolder)
        if viewMode == .list, content is ListViewController {
            (content as? ListViewController)?.fitColumns()
            content.reload(folder)
            if let first = items.first { content.scrollToTop(first.path) }
        } else {
            // The list still holds what was found: it must not be kept as this
            // folder's list, or switching to the list later would show that.
            activeMode = nil
            cachedContent[.list] = nil
            showContentView()
        }
        showEmptyMessage()
        host?.paneChanged(self)
    }

    /// Hide the list's horizontal scroller when a search has no rows to scroll.
    private func updateSearchHorizontalScroller() {
        guard let scroll = content?.view as? NSScrollView, scroll.documentView is NSOutlineView else { return }
        let hide = isSearching && items.isEmpty
        if scroll.hasHorizontalScroller == hide {
            scroll.hasHorizontalScroller = !hide
        }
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
            bar.status = isSearching && search?.isFinished != true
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
        bar.isSearching = isSearching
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
