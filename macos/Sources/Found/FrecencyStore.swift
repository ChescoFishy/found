import Foundation

/// Small persistent frecency history of folders visited in Found, powering the
/// command palette's instant folder jump.
final class FrecencyStore {
    static let shared = FrecencyStore()

    private struct Record: Codable {
        var visits: UInt32
        var lastVisited: TimeInterval
    }

    private static let key = "frecencyHistory"
    private static let maxEntries = 200
    private var records: [String: Record] = [:]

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
            let scored = records.map { path, rec in
                (path, Core.frecencyScore(visits: rec.visits, ageSeconds: Int64(max(0, now - rec.lastVisited))))
            }.sorted { $0.1 > $1.1 }
            let keep = Set(scored.prefix(FrecencyStore.maxEntries).map(\.0))
            records = records.filter { keep.contains($0.key) }
        }
        save()
    }

    /// Ranked folders currently in history with their Rust-computed frecency score.
    func rankedFolders() -> [(path: String, score: Int32)] {
        let now = Date().timeIntervalSince1970
        return records.compactMap { path, rec in
            guard path.itemExists else { return nil }
            let age = Int64(max(0, now - rec.lastVisited))
            return (path, Core.frecencyScore(visits: rec.visits, ageSeconds: age))
        }
    }

    private func save() {
        if let data = try? JSONEncoder().encode(records) {
            UserDefaults.standard.set(data, forKey: FrecencyStore.key)
        }
    }
}

private extension UInt32 {
    func saturatingAdd(_ rhs: UInt32) -> UInt32 {
        let (result, overflow) = addingReportingOverflow(rhs)
        return overflow ? UInt32.max : result
    }
}
