import Foundation

/// Small persistent history of the folders visited in Found and how often. It
/// powers the command palette's folder jump and the sidebar's Most Used.
final class FrecencyStore {
    static let shared = FrecencyStore()
    static let changed = Notification.Name("FoundFrecencyChanged")

    struct Record: Codable {
        var visits: UInt32
        var lastVisited: TimeInterval

        func score(at now: TimeInterval) -> Int32 {
            Core.frecencyScore(visits: visits, ageSeconds: Int64(max(0, now - lastVisited)))
        }
    }

    private static let key = "frecencyHistory"
    private static let maxEntries = 200
    /// Every visit is saved, but nobody should wait for that.
    private static let saving = DispatchQueue(label: "found.frecency.save", qos: .utility)
    private(set) var records: [String: Record] = [:]

    private init() {
        if let data = UserDefaults.standard.data(forKey: FrecencyStore.key),
           let decoded = try? JSONDecoder().decode([String: Record].self, from: data) {
            records = decoded
        }
    }

    func recordVisit(_ folder: String) {
        let now = Date().timeIntervalSince1970
        var entry = records[folder] ?? Record(visits: 0, lastVisited: now)
        entry.visits = entry.visits.saturatingAdd(1)
        entry.lastVisited = now
        records[folder] = entry

        if records.count > FrecencyStore.maxEntries {
            let scored = records.map { ($0.key, $0.value.score(at: now)) }.sorted { $0.1 > $1.1 }
            let keep = Set(scored.prefix(FrecencyStore.maxEntries).map(\.0))
            records = records.filter { keep.contains($0.key) }
        }
        save()
    }

    /// Ranked folders currently in history with their Rust-computed frecency score.
    func rankedFolders() -> [(path: String, score: Int32)] {
        let now = Date().timeIntervalSince1970
        return records.compactMap { path, record in
            path.itemExists ? (path, record.score(at: now)) : nil
        }
    }

    /// Folders from most to least used. One visit doesn't make a folder used
    /// often, and equal scores always come out in the same order. Works on a
    /// copy of the history, so it can run away from the main thread.
    static func mostUsed(in records: [String: Record]) -> [String] {
        let now = Date().timeIntervalSince1970
        return records.filter { $0.value.visits > 1 }
            .map { (path: $0.key, record: $0.value, score: $0.value.score(at: now)) }
            .sorted {
                ($0.score, $0.record.visits, $0.record.lastVisited, $1.path)
                    > ($1.score, $1.record.visits, $1.record.lastVisited, $0.path)
            }
            .map(\.path)
    }

    /// Forget every visit. Returns the old history, for undo.
    func clear() -> [String: Record] {
        let old = records
        records = [:]
        save()
        return old
    }

    /// Bring back a cleared history; what was visited since then stays.
    func restore(_ old: [String: Record]) {
        records.merge(old) { new, old in
            Record(visits: old.visits.saturatingAdd(new.visits), lastVisited: new.lastVisited)
        }
        save()
    }

    /// A folder was renamed or moved, and what is inside it came along.
    func follow(_ old: String, to new: String) {
        let affected = records.filter { $0.key.isInside(old) }
        guard !affected.isEmpty else { return }
        for (path, record) in affected {
            records[path] = nil
            let place = path.following(old, to: new)
            let known = records[place]
            records[place] = Record(
                visits: record.visits.saturatingAdd(known?.visits ?? 0),
                lastVisited: max(record.lastVisited, known?.lastVisited ?? 0))
        }
        save()
    }

    private func save() {
        FrecencyStore.saving.async { [records] in
            if let data = try? JSONEncoder().encode(records) {
                UserDefaults.standard.set(data, forKey: FrecencyStore.key)
            }
        }
        NotificationCenter.default.post(name: FrecencyStore.changed, object: nil)
    }
}

private extension UInt32 {
    func saturatingAdd(_ rhs: UInt32) -> UInt32 {
        let (result, overflow) = addingReportingOverflow(rhs)
        return overflow ? UInt32.max : result
    }
}
