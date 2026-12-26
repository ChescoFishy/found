import CoreServices
import Foundation

/// The folders one pane has loaded. All views of the pane read from here, so
/// switching between them costs nothing. Listings and diffs run off the main
/// thread so opening or refreshing a 10,000-file folder never stalls a frame.
final class FolderStore {
    struct LoadResult {
        let items: [FileItem]
        let diff: ListDiff
        let oldCount: Int
        /// Changes in the file system after this one may not be in here.
        let asOf: FSEventStreamEventId
    }

    private struct Request {
        let postpone: () -> Bool
        let done: (Result<LoadResult, Error>) -> Void
    }

    private struct Prepared {
        let asOf: FSEventStreamEventId
        let newEntries: [Core.Entry]
        /// Non-nil whenever items changed structurally (or on first load); matches `newEntries` 1:1.
        let builtItems: [FileItem]?
        /// Surviving items whose metadata changed, applied on main before delivery.
        let updates: [(Int, Core.Entry)]
        let diff: ListDiff
        let newIndex: [String: Int]?
    }

    /// What is listed of the folder on show and those below it, and in which order.
    var listing: ViewOptions.Listing
    /// The folder about to be shown may be listed another way. Until it is
    /// there, the one still on show must not change.
    var expected: (folder: String, listing: ViewOptions.Listing)?

    init(listing: ViewOptions.Listing) { self.listing = listing }

    private func listing(for folder: String) -> ViewOptions.Listing {
        if let expected, expected.folder == folder { return expected.listing }
        return listing
    }

    var order: Core.Order { listing.order }

    private var folders: [String: [FileItem]] = [:]
    private var entriesByFolder: [String: [Core.Entry]] = [:]
    private var indexByFolder: [String: [String: Int]] = [:]
    /// Which load each folder's contents came from. Loads of one folder overlap
    /// (an operation asks for one, the file system reports the same change), and
    /// a diff is only valid against the contents it was computed from.
    private var landedLoad: [String: Int] = [:]
    private var lastLoad = 0
    /// At most one listing runs per folder at a time; bursts coalesce into one
    /// follow-up load so concurrent scans never race or force full reloads.
    private var inFlight: Set<String> = []
    private var pending: [String: [Request]] = [:]
    private static let queue = DispatchQueue(label: "found.listing", qos: .userInitiated, attributes: .concurrent)
    /// Releases large evicted arrays/dictionaries off the main thread.
    private static let disposalQueue = DispatchQueue(label: "found.dispose", qos: .utility)

    private static func dispose(_ value: Any) {
        disposalQueue.async { _ = value }
    }

    func items(in folder: String) -> [FileItem]? { folders[folder] }

    func index(of path: String, in folder: String) -> Int? { indexByFolder[folder]?[path] }

    func item(atPath path: String) -> FileItem? {
        let parent = path.parentFolder
        guard let idx = indexByFolder[parent]?[path],
              let list = folders[parent], list.indices.contains(idx) else { return nil }
        return list[idx]
    }

    var loadedFolders: [String] { Array(folders.keys) }

    func forget(outside root: String) {
        let evicted = folders.keys.filter { !$0.isInside(root) }
        guard !evicted.isEmpty else { return }
        var trash: [Any] = []
        trash.reserveCapacity(evicted.count * 3)
        for key in evicted {
            if let v = folders.removeValue(forKey: key) { trash.append(v) }
            if let v = entriesByFolder.removeValue(forKey: key) { trash.append(v) }
            if let v = indexByFolder.removeValue(forKey: key) { trash.append(v) }
            landedLoad.removeValue(forKey: key)
        }
        FolderStore.dispose(trash)
    }

    /// `postpone` is asked just before the new contents replace the old; if it
    /// returns true they are dropped and `done` is not called.
    func load(
        _ folder: String, postpone: @escaping () -> Bool = { false },
        then done: @escaping (Result<LoadResult, Error>) -> Void
    ) {
        let request = Request(postpone: postpone, done: done)
        if inFlight.contains(folder) {
            pending[folder, default: []].append(request)
            return
        }
        startLoad(folder, requests: [request])
    }

    private func startLoad(_ folder: String, requests: [Request]) {
        inFlight.insert(folder)
        lastLoad += 1
        let thisLoad = lastLoad
        let basedOn = landedLoad[folder]
        let listing = listing(for: folder)
        let oldEntries = entriesByFolder[folder]
        let oldItems = folders[folder]
        let oldIndex = indexByFolder[folder]
        let signpostID = Perf.signposter.makeSignpostID()
        let state = Perf.signposter.beginInterval("CoreList", id: signpostID)

        FolderStore.queue.async { [weak self] in
            do {
                let asOf = FSEventsGetCurrentEventId()
                let newEntries = try Core.list(folder, showHidden: listing.showsHidden, order: listing.order)
                let prepared = FolderStore.prepare(
                    asOf: asOf,
                    newEntries: newEntries,
                    oldEntries: oldEntries,
                    oldItems: oldItems,
                    oldIndex: oldIndex)
                Perf.signposter.endInterval("CoreList", state)
                DispatchQueue.main.async {
                    guard let self else {
                        FolderStore.dispose(prepared)
                        return
                    }
                    self.finishLoad(
                        folder: folder, thisLoad: thisLoad, basedOn: basedOn,
                        listing: listing,
                        prepared: prepared, requests: requests)
                }
            } catch {
                Perf.signposter.endInterval("CoreList", state)
                DispatchQueue.main.async {
                    guard let self else { return }
                    for req in requests { req.done(.failure(error)) }
                    self.drainPending(folder)
                }
            }
        }
    }

    /// Computes the diff, rebuilds the new item array while preserving `FileItem`
    /// identities, and builds the path index — all off the main thread without
    /// mutating any existing `FileItem`.
    private static func prepare(
        asOf: FSEventStreamEventId,
        newEntries: [Core.Entry],
        oldEntries: [Core.Entry]?,
        oldItems: [FileItem]?,
        oldIndex: [String: Int]?
    ) -> Prepared {
        guard let oldEntries, let oldItems, let oldIndex, oldEntries.count == oldItems.count else {
            return Prepared(
                asOf: asOf,
                newEntries: newEntries,
                builtItems: newEntries.map(FileItem.init),
                updates: [],
                diff: .reloadAll,
                newIndex: makeIndex(newEntries))
        }

        var diff = ListDiff.compute(
            old: oldEntries, new: newEntries,
            id: \.path, changed: { $0.differs(from: $1) })

        if diff.isEmpty {
            return Prepared(asOf: asOf, newEntries: newEntries, builtItems: nil, updates: [], diff: .unchanged, newIndex: nil)
        }

        let hasStructure = diff.shouldReloadAll
            || !diff.removals.isEmpty || !diff.insertions.isEmpty || !diff.tableMoves.isEmpty
        if !hasStructure {
            var updates: [(Int, Core.Entry)] = []
            updates.reserveCapacity(diff.updates.count)
            var typeFlipped = false
            for idx in diff.updates {
                if oldEntries[idx].isDirectory != newEntries[idx].isDirectory {
                    typeFlipped = true
                    break
                }
                updates.append((idx, newEntries[idx]))
            }
            if !typeFlipped {
                return Prepared(asOf: asOf, newEntries: newEntries, builtItems: nil, updates: updates, diff: diff, newIndex: nil)
            }
            diff = .reloadAll
        }

        var rebuilt: [FileItem] = []
        rebuilt.reserveCapacity(newEntries.count)
        var updates: [(Int, Core.Entry)] = []
        var typeFlipped = false
        for (idx, entry) in newEntries.enumerated() {
            if let oi = oldIndex[entry.path] {
                if oldEntries[oi].isDirectory == entry.isDirectory {
                    rebuilt.append(oldItems[oi])
                    if oldEntries[oi].differs(from: entry) {
                        updates.append((idx, entry))
                    }
                } else {
                    typeFlipped = true
                    rebuilt.append(FileItem(entry))
                }
            } else {
                rebuilt.append(FileItem(entry))
            }
        }
        if typeFlipped { diff = .reloadAll }
        return Prepared(
            asOf: asOf,
            newEntries: newEntries,
            builtItems: rebuilt,
            updates: updates,
            diff: diff,
            newIndex: makeIndex(newEntries))
    }

    private func finishLoad(
        folder: String,
        thisLoad: Int,
        basedOn: Int?,
        listing: ViewOptions.Listing,
        prepared: Prepared,
        requests: [Request]
    ) {
        // Re-scan if sort order or hidden filter changed while this listing ran.
        if self.listing(for: folder) != listing {
            restart(folder, merging: requests, disposing: prepared)
            return
        }

        // Only requests that did not postpone proceed; if all postponed, drop without mutating.
        let active = requests.filter { !$0.postpone() }
        guard !active.isEmpty else {
            FolderStore.dispose(prepared)
            drainPending(folder)
            return
        }

        if let unchanged = keepIfNewer(than: thisLoad, in: folder, asOf: prepared.asOf) {
            FolderStore.dispose(prepared)
            deliver(unchanged, to: active)
            drainPending(folder)
            return
        }

        // If `forget(outside:)` evicted this folder while loading, re-scan cleanly
        // against the current state so diff and stored rows always agree.
        guard landedLoad[folder] == basedOn else {
            restart(folder, merging: active, disposing: prepared)
            return
        }

        let result: LoadResult
        if prepared.diff.isEmpty, let existing = folders[folder] {
            landedLoad[folder] = thisLoad
            result = LoadResult(items: existing, diff: .unchanged, oldCount: existing.count, asOf: prepared.asOf)
            FolderStore.dispose(prepared)
        } else if let built = prepared.builtItems {
            for (idx, entry) in prepared.updates { built[idx].update(entry) }
            let oldItems = folders[folder]
            let oldEntries = entriesByFolder[folder]
            let oldIndex = indexByFolder[folder]
            let oldCount = oldItems?.count ?? 0
            folders[folder] = built
            entriesByFolder[folder] = prepared.newEntries
            if let newIndex = prepared.newIndex { indexByFolder[folder] = newIndex }
            landedLoad[folder] = thisLoad
            result = LoadResult(items: built, diff: prepared.diff, oldCount: oldCount, asOf: prepared.asOf)
            FolderStore.dispose((oldItems, oldEntries, oldIndex))
        } else if let existing = folders[folder] {
            for (idx, entry) in prepared.updates { existing[idx].update(entry) }
            let oldEntries = entriesByFolder[folder]
            entriesByFolder[folder] = prepared.newEntries
            landedLoad[folder] = thisLoad
            result = LoadResult(items: existing, diff: prepared.diff, oldCount: existing.count, asOf: prepared.asOf)
            if let oldEntries { FolderStore.dispose(oldEntries) }
        } else {
            restart(folder, merging: active, disposing: prepared)
            return
        }

        deliver(result, to: active)
        drainPending(folder)
    }

    private func restart(_ folder: String, merging requests: [Request], disposing value: Any) {
        var merged = requests
        if let queued = pending.removeValue(forKey: folder) {
            merged.append(contentsOf: queued)
        }
        FolderStore.dispose(value)
        inFlight.remove(folder)
        startLoad(folder, requests: merged)
    }

    private func deliver(_ result: LoadResult, to requests: [Request]) {
        guard let first = requests.first else { return }
        first.done(.success(result))
        if requests.count > 1 {
            // The view already applied `result.diff` in the first callback; any
            // coalesced waiters only need the settled state (e.g. to select files).
            let settled = LoadResult(items: result.items, diff: .unchanged, oldCount: result.items.count, asOf: result.asOf)
            for req in requests.dropFirst() {
                req.done(.success(settled))
            }
        }
    }

    private func drainPending(_ folder: String) {
        inFlight.remove(folder)
        if let next = pending.removeValue(forKey: folder) {
            startLoad(folder, requests: next)
        }
    }

    /// What is there already, if it is from a more recent load than this one.
    private func keepIfNewer(than load: Int, in folder: String, asOf: FSEventStreamEventId) -> LoadResult? {
        guard let landed = landedLoad[folder], landed > load, let items = folders[folder] else { return nil }
        return LoadResult(items: items, diff: .unchanged, oldCount: items.count, asOf: asOf)
    }

    private static func makeIndex(_ entries: [Core.Entry]) -> [String: Int] {
        var map: [String: Int] = Dictionary(minimumCapacity: entries.count)
        for (i, e) in entries.enumerated() {
            map[e.path] = i
        }
        return map
    }
}
