import AppKit

/// How folders are shown: the global settings, and what single folders do
/// differently. Every pane reads from here and follows `changed`.
///
/// Folders are known by path. Each also has the file system's own mark of its
/// identity, so its settings find it again after it was renamed or moved, by
/// whomever. Nothing is ever written into the folders themselves.
final class ViewSettings {
    static let shared = ViewSettings()
    static let changed = Notification.Name("FoundViewSettingsChanged")

    struct Folder: Codable, Equatable {
        var changes = ViewOptions.Changes()
        /// The folders inside follow this one instead of the global settings.
        var appliesInside = false
        /// Back to the global settings, although a folder around it says otherwise.
        var ignoresEnclosing = false
        fileprivate var identity: FolderIdentity?
        /// The folders used longest ago are the first to be forgotten.
        fileprivate var used = Date()

        fileprivate var says: Bool { !changes.isEmpty || appliesInside || ignoresEnclosing }
    }

    /// Where a folder gets its settings from.
    enum Source: Equatable { case global, own, enclosing(String) }

    private static let mostFolders = 300
    private static let key = "folderViews"
    private static let queue = DispatchQueue(label: "found.view-settings", qos: .userInitiated)

    private var folders: [String: Folder] = [:]
    private var pathsByIdentity: [FolderIdentity: String] = [:]
    private var pendingSave: DispatchWorkItem?

    /// How folders without settings of their own are shown.
    private(set) var defaults: ViewOptions

    private init() {
        defaults = Preferences.viewDefaults
        if let data = UserDefaults.standard.data(forKey: ViewSettings.key),
           let saved = try? PropertyListDecoder().decode([String: Folder].self, from: data) {
            folders = saved
            indexIdentities()
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(save), name: NSApplication.willTerminateNotification, object: nil)
    }

    // MARK: Reading

    /// How many folders have settings of their own.
    var folderCount: Int { folders.count }

    func options(for folder: String) -> ViewOptions {
        var options = inherited(by: folder)
        folders[folder]?.changes.apply(to: &options)
        return options
    }

    /// What the folder would look like without settings of its own.
    private func inherited(by folder: String) -> ViewOptions {
        var options = defaults
        if folders[folder]?.ignoresEnclosing == true { return options }
        for path in enclosing(folder).reversed() { folders[path]?.changes.apply(to: &options) }
        return options
    }

    /// The folders around this one that decide about it, nearest first.
    private func enclosing(_ folder: String) -> [String] {
        guard folder != "/", folders.values.contains(where: \.appliesInside) else { return [] }
        var found: [String] = []
        var path = folder
        repeat {
            path = path.parentFolder
            guard let settings = folders[path] else { continue }
            if settings.appliesInside { found.append(path) }
            if settings.ignoresEnclosing { break }
        } while path != "/" && !path.isEmpty
        return found
    }

    func source(of folder: String) -> Source {
        if let own = folders[folder], !own.changes.isEmpty || own.appliesInside { return .own }
        if folders[folder]?.ignoresEnclosing == true { return .global }
        return enclosing(folder).first.map(Source.enclosing) ?? .global
    }

    func appliesInside(_ folder: String) -> Bool { folders[folder]?.appliesInside == true }

    /// Folders below this one that keep settings of their own.
    func exceptions(inside folder: String) -> [String] {
        folders.keys.filter { $0 != folder && $0.isInside(folder) }
    }

    // MARK: Changing

    /// The view was changed while looking at `folder`. If that made the folder
    /// differ from others for the first time, returns words to say so.
    @discardableResult
    func change(from folder: String, _ edit: (inout ViewOptions) -> Void) -> String? {
        let before = source(of: folder)
        guard before == .global, Preferences.viewChanges == .everywhere else {
            return set(folder, edit) && before != .own && source(of: folder) == .own
                ? L("Remembered for “%@”", FileItem.shown(folder.fileName)) : nil
        }
        setDefaults(edit)
        return nil
    }

    @discardableResult
    func setDefaults(_ edit: (inout ViewOptions) -> Void) -> Bool {
        var options = defaults
        edit(&options)
        options.iconSize = min(max(options.iconSize, ViewOptions.iconSizes.lowerBound), ViewOptions.iconSizes.upperBound)
        guard options != defaults else { return false }
        defaults = options
        Preferences.viewDefaults = options
        announce()
        return true
    }

    /// Change how this one folder is shown. What ends up the same as in other
    /// folders is not kept, so a folder only counts as different while it is.
    @discardableResult
    func set(_ folder: String, _ edit: (inout ViewOptions) -> Void) -> Bool {
        let old = options(for: folder)
        var options = old
        edit(&options)
        options.iconSize = min(max(options.iconSize, ViewOptions.iconSizes.lowerBound), ViewOptions.iconSizes.upperBound)
        guard options != old else { return false }
        update(folder) { $0.changes = .init(from: inherited(by: folder), to: options) }
        announce()
        return true
    }

    /// Hidden files come and go everywhere at once, unless this folder has a say
    /// of its own: then the command would seem to do nothing here.
    func toggleHidden(in folder: String) {
        let isOwn = ([folder] + enclosing(folder)).contains { folders[$0]?.changes.hasHidden == true }
        if isOwn { set(folder) { $0.showsHidden.toggle() } } else { setDefaults { $0.showsHidden.toggle() } }
    }

    func setAppliesInside(_ applies: Bool, _ folder: String) {
        guard applies != appliesInside(folder) else { return }
        update(folder) { $0.appliesInside = applies }
        announce()
    }

    /// Make every folder without its own settings look like this one.
    func useAsDefault(_ folder: String) {
        undoable(L("Use as Default")) {
            let options = options(for: folder)
            setDefaults { $0 = options }
            guard folders[folder] != nil else { return }
            update(folder) {
                $0.changes = .init(from: inherited(by: folder), to: options)
                // The folders inside now look like this anyway.
                if enclosing(folder).isEmpty { $0.appliesInside = false }
            }
        }
    }

    func backToGlobal(_ folder: String) {
        undoable(L("Back to Global Settings")) {
            folders[folder] = nil
            if !enclosing(folder).isEmpty { update(folder) { $0.ignoresEnclosing = true } }
        }
    }

    func forgetExceptions(inside folder: String) {
        undoable(L("Apply to Folders Inside")) {
            exceptions(inside: folder).forEach { folders[$0] = nil }
        }
    }

    func forgetAllFolders() {
        undoable(L("Forget Folder Settings")) { folders = [:] }
    }

    private func update(_ folder: String, _ edit: (inout Folder) -> Void) {
        var settings = folders[folder] ?? Folder()
        edit(&settings)
        settings.used = Date()
        folders[folder] = settings.says ? settings : nil
        if settings.says, settings.identity == nil { identify(folder) }
        if folders.count > ViewSettings.mostFolders,
           let oldest = folders.min(by: { $0.value.used < $1.value.used })?.key { folders[oldest] = nil }
    }

    private func announce() {
        indexIdentities()
        saveSoon()
        NotificationCenter.default.post(name: ViewSettings.changed, object: self)
    }

    // MARK: Undo

    /// These throw away settings that took someone a while to make. Only what
    /// they touched is put back: other folders may have changed since.
    private func undoable(_ name: String, _ change: () -> Void) {
        let oldFolders = folders
        let oldDefaults = defaults
        change()
        let touched = Set(oldFolders.keys).union(folders.keys).filter { oldFolders[$0] != folders[$0] }
        guard !touched.isEmpty || oldDefaults != defaults else { return }
        let before = touched.map { ($0, oldFolders[$0]) }
        let restoresDefaults = oldDefaults != defaults
        let undo = FileOperations.shared.undoManager
        undo.registerUndo(withTarget: self) { settings in
            settings.undoable(name) {
                for (path, folder) in before { settings.folders[path] = folder }
                if restoresDefaults { settings.setDefaults { $0 = oldDefaults } }
            }
        }
        if !undo.isUndoing, !undo.isRedoing { undo.setActionName(name) }
        announce()
    }

    // MARK: Folders that were renamed or moved

    /// Calls `then` once the settings of the folder at `path` are where they
    /// belong. Only a path without settings needs a look at the disk, and only
    /// if there are any settings that could have lost their folder.
    func locate(_ path: String, then: @escaping () -> Void) {
        folders[path]?.used = Date()
        guard folders[path] == nil, !pathsByIdentity.isEmpty else { return then() }
        let known = pathsByIdentity
        ViewSettings.queue.async {
            var moved: (from: String, to: String)?
            // The folder that was renamed may also be one of those around it.
            var place = path
            while moved == nil, place != "/", !place.isEmpty {
                if let identity = FolderIdentity(of: place), let old = known[identity], old != place,
                   FolderIdentity(of: old) != identity { moved = (old, place) }
                place = place.parentFolder
            }
            DispatchQueue.main.async {
                if let moved { self.move(moved.from, to: moved.to) }
                then()
            }
        }
    }

    /// What is inside came along.
    private func move(_ old: String, to new: String) {
        for path in folders.keys.filter({ $0.isInside(old) }) {
            let moved = new + path.dropFirst(old.count)
            if folders[moved] == nil { folders[moved] = folders[path] }
            folders[path] = nil
        }
        indexIdentities()
        saveSoon()
    }

    private func identify(_ folder: String) {
        ViewSettings.queue.async {
            guard let identity = FolderIdentity(of: folder) else { return }
            DispatchQueue.main.async {
                guard self.folders[folder] != nil else { return }
                self.folders[folder]?.identity = identity
                self.pathsByIdentity[identity] = folder
                self.saveSoon()
            }
        }
    }

    private func indexIdentities() {
        pathsByIdentity = Dictionary(
            folders.compactMap { path, folder in folder.identity.map { ($0, path) } }, uniquingKeysWith: { first, _ in first })
    }

    // MARK: Saving

    /// A pinch or a dragged column changes these many times a second.
    private func saveSoon() {
        guard pendingSave == nil else { return }
        let work = DispatchWorkItem { [weak self] in self?.save() }
        pendingSave = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5, execute: work)
    }

    @objc private func save() {
        pendingSave?.cancel()
        pendingSave = nil
        let encoder = PropertyListEncoder()
        encoder.outputFormat = .binary
        guard let data = try? encoder.encode(folders) else { return }
        UserDefaults.standard.set(data, forKey: ViewSettings.key)
    }
}

/// Stays the same when a folder is renamed or moved on its volume, and is not
/// given to another folder later: a number can be used again, but not with the
/// same moment of birth.
struct FolderIdentity: Codable, Hashable {
    private let number: UInt64
    private let born: Int64

    /// Reads the disk: not for the main thread.
    init?(of path: String) {
        var info = stat()
        guard stat(path, &info) == 0 else { return nil }
        number = info.st_ino
        born = Int64(info.st_birthtimespec.tv_sec) * 1_000_000_000 + Int64(info.st_birthtimespec.tv_nsec)
    }
}
