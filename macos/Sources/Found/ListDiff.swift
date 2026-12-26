import Foundation

/// Row-level difference between two ordered lists of entries, identified by path.
/// Computed off the main thread so refreshes of large folders only insert,
/// remove, move or update the rows that actually changed.
struct ListDiff {
    /// Indices in the OLD array that were removed.
    let removals: IndexSet
    /// Indices in the NEW array that were inserted.
    let insertions: IndexSet
    /// Sequential moves to apply AFTER `removals` and BEFORE `insertions`
    /// (matches NSTableView / NSOutlineView `moveRow` / `moveItem`).
    let tableMoves: [(from: Int, to: Int)]
    /// Direct pre-update -> post-update moves (matches NSCollectionView `moveItem`).
    let collectionMoves: [(from: Int, to: Int)]
    /// Indices in the NEW array whose surviving item changed metadata (size, date, flags).
    let updates: IndexSet
    /// True when the change is large enough that a full `reloadData()` is faster.
    let shouldReloadAll: Bool

    static let reloadAll = ListDiff(
        removals: [], insertions: [], tableMoves: [], collectionMoves: [],
        updates: [], shouldReloadAll: true)

    static let unchanged = ListDiff(
        removals: [], insertions: [], tableMoves: [], collectionMoves: [],
        updates: [], shouldReloadAll: false)

    var isEmpty: Bool {
        !shouldReloadAll && removals.isEmpty && insertions.isEmpty
            && tableMoves.isEmpty && updates.isEmpty
    }

    /// Few enough changes for each to be followed by eye.
    var isSmall: Bool {
        !shouldReloadAll && removals.count + insertions.count + tableMoves.count <= Motion.mostRows
    }

    /// Compute the minimal diff from `old` to `new`.
    /// `changed`: returns true when two entries with the same path differ in any
    /// displayed field (e.g. size, modified date, hidden state).
    static func compute<T>(
        old: [T],
        new: [T],
        id: (T) -> String,
        changed: (T, T) -> Bool
    ) -> ListDiff {
        if old.isEmpty || new.isEmpty {
            return .reloadAll
        }

        let oldCount = old.count
        let newCount = new.count
        var updates = IndexSet()

        // Fast prefix/suffix trim: handles single-file add, remove, or in-place
        // metadata updates on 10k-file folders in O(N) with zero hashing.
        var prefix = 0
        let minLen = min(oldCount, newCount)
        while prefix < minLen && id(old[prefix]) == id(new[prefix]) {
            if changed(old[prefix], new[prefix]) {
                updates.insert(prefix)
            }
            prefix += 1
        }
        var oldEnd = oldCount
        var newEnd = newCount
        while oldEnd > prefix && newEnd > prefix && id(old[oldEnd - 1]) == id(new[newEnd - 1]) {
            oldEnd -= 1
            newEnd -= 1
            if changed(old[oldEnd], new[newEnd]) {
                updates.insert(newEnd)
            }
        }

        // Pure metadata update (zero structural changes).
        if prefix == oldEnd && prefix == newEnd {
            return ListDiff(
                removals: [], insertions: [],
                tableMoves: [], collectionMoves: [],
                updates: updates, shouldReloadAll: false)
        }
        // Pure contiguous insertion (e.g. 1 file or a burst of files created).
        if prefix == oldEnd {
            let inserted = IndexSet(integersIn: prefix..<newEnd)
            if shouldFallBack(changes: inserted.count, maxCount: max(oldCount, newCount), hasMoves: false) {
                return .reloadAll
            }
            return ListDiff(
                removals: [], insertions: inserted,
                tableMoves: [], collectionMoves: [],
                updates: updates, shouldReloadAll: false)
        }
        // Pure contiguous removal (e.g. 1 file or a burst of files deleted).
        if prefix == newEnd {
            let removed = IndexSet(integersIn: prefix..<oldEnd)
            if shouldFallBack(changes: removed.count, maxCount: max(oldCount, newCount), hasMoves: false) {
                return .reloadAll
            }
            return ListDiff(
                removals: removed, insertions: [],
                tableMoves: [], collectionMoves: [],
                updates: updates, shouldReloadAll: false)
        }

        // General diff only on the changed middle window [prefix..<oldEnd] vs [prefix..<newEnd].
        let midOldCount = oldEnd - prefix
        let midNewCount = newEnd - prefix
        var oldIndex: [String: Int] = Dictionary(minimumCapacity: midOldCount)
        for i in prefix..<oldEnd {
            oldIndex[id(old[i])] = i
        }
        var newIndex: [String: Int] = Dictionary(minimumCapacity: midNewCount)
        for i in prefix..<newEnd {
            newIndex[id(new[i])] = i
        }

        var removals = IndexSet()
        var survivingOld: [(oldIdx: Int, newIdx: Int)] = []
        survivingOld.reserveCapacity(min(midOldCount, midNewCount))
        for i in prefix..<oldEnd {
            if let ni = newIndex[id(old[i])] {
                survivingOld.append((i, ni))
            } else {
                removals.insert(i)
            }
        }

        var insertions = IndexSet()
        for i in prefix..<newEnd {
            if let oi = oldIndex[id(new[i])] {
                if changed(old[oi], new[i]) {
                    updates.insert(i)
                }
            } else {
                insertions.insert(i)
            }
        }

        let maxCount = max(oldCount, newCount)
        let structuralBase = removals.count + insertions.count
        if shouldFallBack(changes: structuralBase, maxCount: maxCount, hasMoves: false) {
            return .reloadAll
        }

        // Fast check: surviving items in the middle window stay in relative order.
        var inOrder = true
        if survivingOld.count > 1 {
            for k in 1..<survivingOld.count {
                if survivingOld[k].newIdx < survivingOld[k - 1].newIdx {
                    inOrder = false
                    break
                }
            }
        }
        if inOrder {
            return ListDiff(
                removals: removals, insertions: insertions,
                tableMoves: [], collectionMoves: [],
                updates: updates, shouldReloadAll: false)
        }

        // Compute the Longest Increasing Subsequence of `newIdx` so only the
        // minimum number of out-of-order items are moved.
        let lisMask = longestIncreasingSubsequenceMask(survivingOld.map(\.newIdx))
        let moveCount = survivingOld.count - lisMask.reduce(0) { $0 + ($1 ? 1 : 0) }
        if shouldFallBack(changes: structuralBase + moveCount, maxCount: maxCount, hasMoves: true) {
            return .reloadAll
        }

        // Assign each surviving middle item a dense rank 0..<M in the target surviving order.
        let sortedByNew = survivingOld.enumerated().sorted { $0.element.newIdx < $1.element.newIdx }
        var rankOfSurviving = [Int](repeating: 0, count: survivingOld.count)
        for (rank, entry) in sortedByNew.enumerated() {
            rankOfSurviving[entry.offset] = rank
        }

        // Collection view moves: direct oldIdx -> newIdx for each non-LIS item.
        var collectionMoves: [(from: Int, to: Int)] = []
        collectionMoves.reserveCapacity(moveCount)
        var nonLISRanks: [Int] = []
        nonLISRanks.reserveCapacity(moveCount)
        for i in 0..<survivingOld.count where !lisMask[i] {
            collectionMoves.append((from: survivingOld[i].oldIdx, to: survivingOld[i].newIdx))
            nonLISRanks.append(rankOfSurviving[i])
        }
        nonLISRanks.sort()

        // Table/Outline view moves: offset by `prefix` because the prefix survived untouched.
        var current = rankOfSurviving
        var placed = [Bool](repeating: false, count: survivingOld.count)
        for i in 0..<survivingOld.count where lisMask[i] {
            placed[rankOfSurviving[i]] = true
        }
        var tableMoves: [(from: Int, to: Int)] = []
        tableMoves.reserveCapacity(moveCount)
        for rank in nonLISRanks {
            guard let from = current.firstIndex(of: rank) else { continue }
            current.remove(at: from)
            let to = current.firstIndex(where: { placed[$0] && $0 > rank }) ?? current.count
            current.insert(rank, at: to)
            placed[rank] = true
            if from != to {
                tableMoves.append((from: prefix + from, to: prefix + to))
            }
        }

        return ListDiff(
            removals: removals, insertions: insertions,
            tableMoves: tableMoves, collectionMoves: collectionMoves,
            updates: updates, shouldReloadAll: false)
    }

    /// Unanimated batch inserts/removals without moves stay far faster than a
    /// full `reloadData()` on 10k-row tables, which tears down every visible row.
    private static func shouldFallBack(changes: Int, maxCount: Int, hasMoves: Bool) -> Bool {
        if changes > (hasMoves ? 200 : 2000) { return true }
        if maxCount > 20 && changes * 2 > maxCount { return true }
        return false
    }

    /// O(N log N) patience-sorting LIS returning a boolean mask of kept indices.
    private static func longestIncreasingSubsequenceMask(_ values: [Int]) -> [Bool] {
        let n = values.count
        guard n > 0 else { return [] }
        var tails: [Int] = []       // index in `values` of tail of length k+1
        var prev = [Int](repeating: -1, count: n)
        for i in 0..<n {
            let v = values[i]
            var lo = 0
            var hi = tails.count
            while lo < hi {
                let mid = (lo + hi) >> 1
                if values[tails[mid]] < v { lo = mid + 1 } else { hi = mid }
            }
            if lo > 0 { prev[i] = tails[lo - 1] }
            if lo == tails.count {
                tails.append(i)
            } else {
                tails[lo] = i
            }
        }
        var mask = [Bool](repeating: false, count: n)
        var k = tails.last ?? -1
        while k >= 0 {
            mask[k] = true
            k = prev[k]
        }
        return mask
    }
}
