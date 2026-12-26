import Foundation

/// Shared staging shelf where files gathered from multiple folders wait to be
/// copied or moved together into any destination folder.
final class ShelfStore {
    static let shared = ShelfStore()
    static let changed = Notification.Name("FoundShelfChanged")

    private(set) var paths: [String] = []
    var isEmpty: Bool { paths.isEmpty }
    var count: Int { paths.count }

    func add(_ newPaths: [String]) {
        var existing = Set(paths)
        var added = false
        for path in newPaths where !existing.contains(path) && path.itemExists {
            paths.append(path)
            existing.insert(path)
            added = true
        }
        if added { notify() }
    }

    func remove(_ path: String) {
        let before = paths.count
        paths.removeAll { $0 == path }
        if paths.count != before { notify() }
    }

    func remove(paths toRemove: Set<String>) {
        let before = paths.count
        paths.removeAll { toRemove.contains($0) }
        if paths.count != before { notify() }
    }

    func clear() {
        guard !paths.isEmpty else { return }
        paths.removeAll()
        notify()
    }

    /// Drop items that were deleted or moved elsewhere while sitting on the shelf.
    func pruneMissing() {
        let before = paths.count
        paths.removeAll { !$0.itemExists }
        if paths.count != before { notify() }
    }

    private func notify() {
        NotificationCenter.default.post(name: ShelfStore.changed, object: nil)
    }
}
