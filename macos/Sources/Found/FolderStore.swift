import Foundation

/// The folders one pane has loaded. All views of the pane read from here, so
/// switching between them costs nothing. Listings and diffs run off the main
/// thread so opening or refreshing a 10,000-file folder never stalls a frame.
final class FolderStore {
    struct LoadResult {
        let items: [FileItem]
        let diff: ListDiff
        let oldCount: Int
    }

    var order = Preferences.order
    private var folders: [String: [FileItem]] = [:]
    private var entriesByFolder: [String: [Core.Entry]] = [:]
    private var indexByFolder: [String: [String: Int]] = [:]
    /// Which load each folder's contents came from. Loads of one folder overlap
    /// (an operation asks for one, the file system reports the same change), and
    /// a diff is only valid against the contents it was computed from.
    private var landedLoad: [String: Int] = [:]
    private var lastLoad = 0
    private static let queue = DispatchQueue(label: "found.listing", qos: .userInitiated, attributes: .concurrent)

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
        folders = folders.filter { $0.key.isInside(root) }
        entriesByFolder = entriesByFolder.filter { $0.key.isInside(root) }
        indexByFolder = indexByFolder.filter { $0.key.isInside(root) }
        landedLoad = landedLoad.filter { $0.key.isInside(root) }
    }

    /// `postpone` is asked just before the new contents replace the old; if it
    /// returns true they are dropped and `done` is not called.
    func load(
        _ folder: String, postpone: @escaping () -> Bool = { false },
        then done: @escaping (Result<LoadResult, Error>) -> Void
    ) {
        lastLoad += 1
        let thisLoad = lastLoad
        let basedOn = landedLoad[folder]
        let order = order
        let showHidden = Preferences.showHidden
        let oldEntries = entriesByFolder[folder]
        let signpostID = Perf.signposter.makeSignpostID()
        let state = Perf.signposter.beginInterval("CoreList", id: signpostID)

        FolderStore.queue.async {
            do {
                let newEntries = try Core.list(folder, showHidden: showHidden, order: order)

                if let oldEntries {
                    // Refresh: compute minimal diff and build only inserted FileItems off-main.
                    let diff = ListDiff.compute(
                        old: oldEntries, new: newEntries,
                        id: \.path, changed: { $0.differs(from: $1) })
                    let inserted: [Int: FileItem]
                    let newIndex: [String: Int]?
                    if diff.shouldReloadAll {
                        inserted = [:]
                        newIndex = FolderStore.makeIndex(newEntries)
                    } else {
                        var map: [Int: FileItem] = Dictionary(minimumCapacity: diff.insertions.count)
                        for idx in diff.insertions {
                            map[idx] = FileItem(newEntries[idx])
                        }
                        inserted = map
                        // Only rebuild the full index map when indices actually shifted.
                        let indicesShifted = !diff.removals.isEmpty || !diff.insertions.isEmpty || !diff.tableMoves.isEmpty
                        newIndex = indicesShifted ? FolderStore.makeIndex(newEntries) : nil
                    }
                    Perf.signposter.endInterval("CoreList", state)
                    DispatchQueue.main.async {
                        if postpone() { return }
                        if let unchanged = self.keepIfNewer(than: thisLoad, in: folder) {
                            return done(.success(unchanged))
                        }
                        // Another load landed meanwhile: compare with what it left.
                        let isStale = self.landedLoad[folder] != basedOn
                        let current = isStale ? self.entriesByFolder[folder] ?? [] : oldEntries
                        let applied = self.applyRefresh(
                            folder: folder, newEntries: newEntries,
                            newIndex: isStale ? FolderStore.makeIndex(newEntries) : newIndex,
                            expectedOldCount: current.count,
                            precomputedDiff: isStale
                                ? ListDiff.compute(
                                    old: current, new: newEntries,
                                    id: \.path, changed: { $0.differs(from: $1) })
                                : diff,
                            prebuiltInserts: isStale ? [:] : inserted)
                        self.landedLoad[folder] = thisLoad
                        done(.success(applied))
                    }
                } else {
                    // Initial open: build all FileItems + index map completely off the main thread!
                    let built = newEntries.map(FileItem.init)
                    let newIndex = FolderStore.makeIndex(newEntries)
                    Perf.signposter.endInterval("CoreList", state)
                    DispatchQueue.main.async {
                        if postpone() { return }
                        if let unchanged = self.keepIfNewer(than: thisLoad, in: folder) {
                            return done(.success(unchanged))
                        }
                        self.landedLoad[folder] = thisLoad
                        let oldCount = self.folders[folder]?.count ?? 0
                        if self.folders[folder] != nil {
                            // Another load landed first; reuse existing instances cleanly.
                            let applied = self.applyRefresh(
                                folder: folder, newEntries: newEntries, newIndex: newIndex,
                                expectedOldCount: -1, precomputedDiff: .reloadAll,
                                prebuiltInserts: [:])
                            done(.success(applied))
                        } else {
                            self.folders[folder] = built
                            self.entriesByFolder[folder] = newEntries
                            self.indexByFolder[folder] = newIndex
                            done(.success(LoadResult(items: built, diff: .reloadAll, oldCount: oldCount)))
                        }
                    }
                }
            } catch {
                Perf.signposter.endInterval("CoreList", state)
                DispatchQueue.main.async {
                    done(.failure(error))
                }
            }
        }
    }

    /// What is there already, if it is from a more recent load than this one.
    private func keepIfNewer(than load: Int, in folder: String) -> LoadResult? {
        guard let landed = landedLoad[folder], landed > load, let items = folders[folder] else { return nil }
        return LoadResult(items: items, diff: .unchanged, oldCount: items.count)
    }

    private static func makeIndex(_ entries: [Core.Entry]) -> [String: Int] {
        var map: [String: Int] = Dictionary(minimumCapacity: entries.count)
        for (i, e) in entries.enumerated() {
            map[e.path] = i
        }
        return map
    }

    private func applyRefresh(
        folder: String,
        newEntries: [Core.Entry],
        newIndex: [String: Int]?,
        expectedOldCount: Int,
        precomputedDiff: ListDiff,
        prebuiltInserts: [Int: FileItem]
    ) -> LoadResult {
        let oldItems = folders[folder] ?? []
        let oldCount = oldItems.count

        // Fast incremental path: reuse existing FileItems in place with O(diff) work on main thread.
        if !precomputedDiff.shouldReloadAll, oldCount == expectedOldCount {
            var current = oldItems
            // 1. Remove in descending order
            for idx in precomputedDiff.removals.reversed() {
                current.remove(at: idx)
            }
            // 2. Apply sequential moves
            for move in precomputedDiff.tableMoves {
                let item = current.remove(at: move.from)
                current.insert(item, at: move.to)
            }
            // 3. Insert new items at their final indices
            for idx in precomputedDiff.insertions {
                let item = prebuiltInserts[idx] ?? FileItem(newEntries[idx])
                current.insert(item, at: idx)
            }
            // 4. Update metadata on surviving changed items only.
            // If any path flipped between file and directory, fall back so NSOutlineView refreshes expandability.
            var typeFlipped = false
            for idx in precomputedDiff.updates {
                if current[idx].entry.isDirectory != newEntries[idx].isDirectory {
                    typeFlipped = true
                    break
                }
            }
            if !typeFlipped {
                for idx in precomputedDiff.updates {
                    current[idx].update(newEntries[idx])
                }
                folders[folder] = current
                entriesByFolder[folder] = newEntries
                if let newIndex { indexByFolder[folder] = newIndex }
                return LoadResult(items: current, diff: precomputedDiff, oldCount: oldCount)
            }
        }

        // Full reload path: still preserve FileItem identities for matching paths/types.
        var known: [String: FileItem] = Dictionary(minimumCapacity: oldItems.count)
        for item in oldItems { known[item.path] = item }
        let items = newEntries.map { entry -> FileItem in
            if let existing = known[entry.path], existing.entry.isDirectory == entry.isDirectory {
                existing.update(entry)
                return existing
            }
            return FileItem(entry)
        }
        folders[folder] = items
        entriesByFolder[folder] = newEntries
        indexByFolder[folder] = newIndex ?? FolderStore.makeIndex(newEntries)
        return LoadResult(items: items, diff: .reloadAll, oldCount: oldCount)
    }
}
