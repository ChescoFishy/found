import CFound
import Foundation

/// Swift's view of the Rust engine. This is the only file that touches C.
enum Core {
    struct Entry {
        let path: String
        let name: String
        /// Negative when unmeasured (avoids 16-byte Optional<Int64> padding).
        private let rawSize: Int64
        var size: Int64? { rawSize < 0 ? nil : rawSize }
        let modified: Date
        let created: Date
        /// Inode status change time (ctime, ns) so xattr/tag edits are detected.
        let changed: Int64
        let isDirectory: Bool
        let isSymlink: Bool
        let isHidden: Bool
        let isPackage: Bool

        fileprivate init(_ raw: FdEntry, parentPrefixBytes: [UInt8]?) {
            let decodedName = Core.decodeUTF8(raw.name, count: Int(raw.name_len))
            name = decodedName
            if let parentPrefixBytes {
                path = Core.joinUTF8(prefix: parentPrefixBytes, name: decodedName)
            } else if let rawPath = raw.path {
                path = Core.decodeUTF8(rawPath, count: Int(raw.path_len))
            } else {
                path = decodedName
            }
            rawSize = raw.size
            modified = Date(timeIntervalSince1970: Double(raw.modified) / 1000)
            created = Date(timeIntervalSince1970: Double(raw.created) / 1000)
            changed = raw.changed
            isDirectory = raw.is_dir
            isSymlink = raw.is_symlink
            isHidden = raw.is_hidden
            isPackage = raw.is_package
        }

        /// True if any displayed field or inode metadata changed between snapshots.
        func differs(from other: Entry) -> Bool {
            rawSize != other.rawSize || modified != other.modified || created != other.created
                || changed != other.changed
                || isDirectory != other.isDirectory || isSymlink != other.isSymlink
                || isHidden != other.isHidden || isPackage != other.isPackage
                || name != other.name
        }
    }

    struct Order: Equatable {
        enum Key: UInt32, CaseIterable {
            case name, modified, created, size, kind
        }

        var key = Key.name
        var ascending = true
        var foldersFirst = true

        fileprivate var raw: FdOrder {
            FdOrder(by: key.rawValue, ascending: ascending, folders_first: foldersFirst)
        }
    }

    struct Failure: LocalizedError {
        let code: Int32
        let path: String

        var errorDescription: String? {
            switch code {
            case FD_ERROR_INTO_ITSELF: L("A folder can’t be placed inside itself.")
            case FD_ERROR_REPLACES_SOURCE: L("This would replace the folder that contains the item.")
            case FD_ERROR_UNSUPPORTED_FILE: L("This kind of file can’t be copied.")
            case FD_ERROR_CHANGED: L("Something else is there now, so it was left alone.")
            case let code where code > 0: String(cString: strerror(code))
            default: L("Something unexpected went wrong.")
            }
        }
    }

    static func list(_ folder: String, showHidden: Bool, order: Order) throws -> [Entry] {
        var code: Int32 = 0
        guard let listing = fd_list(folder, showHidden, order.raw, &code) else {
            throw Failure(code: code, path: folder)
        }
        let prefix = folder == "/" ? "/" : folder + "/"
        return take(listing, parentPrefix: prefix)
    }

    static func rename(_ from: String, to: String) throws {
        let code = fd_rename(from, to)
        if code != 0 { throw Failure(code: code, path: from) }
    }

    /// Returns the path actually created: `wanted` or the next free name.
    static func create(_ wanted: String, folder: Bool) throws -> String {
        var created: UnsafeMutablePointer<CChar>?
        let code = fd_create(wanted, folder, &created)
        guard code == 0, let created else { throw Failure(code: code, path: wanted) }
        return take(created)
    }

    static func measuredSize(_ folder: String) -> Int64? {
        let size = fd_measured_size(folder)
        return size < 0 ? nil : size
    }

    // MARK: Extended attributes (used off-main-thread for Finder tags)

    static func getXattr(_ path: String, name: String) -> Data? {
        let length = getxattr(path, name, nil, 0, 0, XATTR_NOFOLLOW)
        guard length > 0 else { return nil }
        var data = Data(count: length)
        let read = data.withUnsafeMutableBytes { buf in
            getxattr(path, name, buf.baseAddress, length, 0, XATTR_NOFOLLOW)
        }
        guard read >= 0 else { return nil }
        if read < length { data.count = read }
        return data
    }

    static func setXattr(_ path: String, name: String, data: Data) throws {
        let rc = data.withUnsafeBytes { buf in
            setxattr(path, name, buf.baseAddress, buf.count, 0, XATTR_NOFOLLOW)
        }
        if rc != 0 { throw Failure(code: errno, path: path) }
    }

    static func removeXattr(_ path: String, name: String) throws {
        let rc = removexattr(path, name, XATTR_NOFOLLOW)
        if rc != 0 && errno != ENOATTR { throw Failure(code: errno, path: path) }
    }

    enum Action: UInt32 { case copy, move }
    enum Conflict: UInt32 { case keepBoth, replace, skip, merge }

    static func transfer(_ action: Action, _ items: [(from: String, to: String)], conflict: Conflict) -> Job {
        withCStrings(items.map(\.from)) { from in
            withCStrings(items.map(\.to)) { to in
                Job(fd_transfer(action.rawValue, from, to, items.count, conflict.rawValue, L("copy")))
            }
        }
    }

    static func delete(_ paths: [String]) -> Job {
        withCStrings(paths) { Job(fd_delete($0, paths.count)) }
    }

    static func measure(_ folders: [String]) -> Job {
        withCStrings(folders) { Job(fd_measure($0, folders.count)) }
    }

    /// Reference-counted bridge that coalesces push notifications from Rust worker
    /// threads onto the main queue without any polling timers.
    private final class NotifyBridge {
        let source: DispatchSourceUserDataOr
        var handler: (() -> Void)?

        init(_ onUpdate: @escaping () -> Void) {
            handler = onUpdate
            source = DispatchSource.makeUserDataOrSource(queue: .main)
            source.setEventHandler { [weak self] in
                self?.handler?()
            }
            source.resume()
        }

        func cancel() {
            handler = nil
            source.cancel()
        }

        deinit {
            if !source.isCancelled { source.cancel() }
        }
    }

    private static let notifyTrampoline: @convention(c) (UnsafeMutableRawPointer?) -> Void = { ctx in
        guard let ctx else { return }
        let bridge = Unmanaged<NotifyBridge>.fromOpaque(ctx).takeUnretainedValue()
        bridge.source.or(data: 1)
    }

    private static let releaseTrampoline: @convention(c) (UnsafeMutableRawPointer?) -> Void = { ctx in
        guard let ctx else { return }
        Unmanaged<NotifyBridge>.fromOpaque(ctx).release()
    }

    /// Background work in the engine. Letting go of it cancels it.
    final class Job {
        struct Result {
            let from: String
            let to: String
            let replaced: Bool
        }

        private let raw: OpaquePointer
        private var bridge: NotifyBridge?

        fileprivate init(_ raw: OpaquePointer) { self.raw = raw }
        deinit {
            bridge?.cancel()
            fd_job_free(raw)
        }

        /// Subscribe to coalesced push notifications on the main queue (zero polling).
        func observe(onUpdate: @escaping () -> Void) {
            bridge?.cancel()
            let next = NotifyBridge(onUpdate)
            bridge = next
            let ctx = Unmanaged.passRetained(next).toOpaque()
            fd_job_set_callback(raw, Core.notifyTrampoline, Core.releaseTrampoline, ctx)
        }

        var progress: FdProgress { fd_job_progress(raw) }
        var currentPath: String { Core.take(fd_job_current(raw)) }
        func cancel() { fd_job_cancel(raw) }

        var failures: [Failure] {
            (0..<progress.failures).map { index in
                var code: Int32 = 0
                let path = Core.take(fd_job_failure(raw, index, &code))
                return Failure(code: code, path: path)
            }
        }

        var results: [Result] {
            (0..<progress.results).map { index in
                var from: UnsafeMutablePointer<CChar>?
                var replaced = false
                let to = Core.take(fd_job_result(raw, index, &from, &replaced))
                return Result(from: Core.take(from!), to: to, replaced: replaced)
            }
        }
    }

    /// A search that is running or done. Letting go of it stops it.
    final class Search {
        private let raw: OpaquePointer
        private var bridge: NotifyBridge?

        init(root: String, query: String, showHidden: Bool) {
            raw = fd_search_start(root, query, showHidden)
        }

        deinit {
            bridge?.cancel()
            fd_search_free(raw)
        }

        /// Subscribe to coalesced push notifications on the main queue (zero polling).
        func observe(onUpdate: @escaping () -> Void) {
            bridge?.cancel()
            let next = NotifyBridge(onUpdate)
            bridge = next
            let ctx = Unmanaged.passRetained(next).toOpaque()
            fd_search_set_callback(raw, Core.notifyTrampoline, Core.releaseTrampoline, ctx)
        }

        var isFinished: Bool { fd_search_finished(raw) }
        var count: Int { fd_search_count(raw) }
        func results(order: Order) -> [Entry] { Core.take(fd_search_results(raw, order.raw), parentPrefix: nil) }
    }

    // MARK: Fuzzy matching & frecency (Command Palette)

    struct FuzzyMatch {
        let index: Int
        let score: Int32
        /// Sorted UTF-8 byte offsets of matched characters in the original candidate.
        let positions: [Int]
    }

    static func fuzzyRank(
        query: String, candidates: [String], baseScores: [Int32], maxResults: Int = 60
    ) -> [FuzzyMatch] {
        guard !candidates.isEmpty else { return [] }
        return withCStrings(candidates) { cCandidates in
            baseScores.withUnsafeBufferPointer { scoresBuf in
                guard let raw = fd_fuzzy_rank(
                    query, cCandidates, scoresBuf.baseAddress, candidates.count, maxResults
                ) else { return [] }
                defer { fd_fuzzy_results_free(raw) }
                var count = 0
                let entries = fd_fuzzy_results_entries(raw, &count)
                guard count > 0, let entries else { return [] }
                var out: [FuzzyMatch] = []
                out.reserveCapacity(count)
                for i in 0..<count {
                    let m = entries[i]
                    let pos: [Int]
                    if m.positions_len > 0, let ptr = m.positions {
                        pos = (0..<m.positions_len).map { Int(ptr[$0]) }
                    } else {
                        pos = []
                    }
                    out.append(FuzzyMatch(index: Int(m.index), score: m.score, positions: pos))
                }
                return out
            }
        }
    }

    static func frecencyScore(visits: UInt32, ageSeconds: Int64) -> Int32 {
        fd_frecency_score(visits, ageSeconds)
    }

    // MARK: Batch rename

    enum BatchRenameMode {
        case replace(find: String, replace: String, caseSensitive: Bool)
        case add(text: String, afterName: Bool)
        case format(baseName: String, startNumber: Int64, padding: UInt32, afterName: Bool)
    }

    enum BatchRenameConflict: UInt32 {
        case none = 0
        case invalidName = 1
        case duplicateTarget = 2
        case alreadyExists = 3
    }

    struct PlannedRename {
        let from: String
        let to: String
        let newName: String
        let unchanged: Bool
        let conflict: BatchRenameConflict
    }

    static func planBatchRename(
        items: [(path: String, isDirectory: Bool)], mode: BatchRenameMode
    ) -> [PlannedRename] {
        guard !items.isEmpty else { return [] }
        let paths = items.map(\.path)
        let dirs = items.map(\.isDirectory)
        return withCStrings(paths) { cPaths in
            dirs.withUnsafeBufferPointer { dirsBuf in
                let modeTag: UInt32
                let primary: String
                let secondary: String
                var startNumber: Int64 = 1
                var padding: UInt32 = 1
                var afterName = true
                var caseSensitive = false

                switch mode {
                case let .replace(find, replace, cs):
                    modeTag = 0; primary = find; secondary = replace; caseSensitive = cs
                case let .add(text, after):
                    modeTag = 1; primary = text; secondary = ""; afterName = after
                case let .format(baseName, start, pad, after):
                    modeTag = 2; primary = baseName; secondary = ""
                    startNumber = start; padding = pad; afterName = after
                }

                return primary.withCString { cPrimary in
                    secondary.withCString { cSecondary in
                        let opts = FdBatchRenameOptions(
                            mode: modeTag, primary: cPrimary, secondary: cSecondary,
                            start_number: startNumber, padding: padding,
                            after_name: afterName, case_sensitive: caseSensitive)
                        guard let plan = fd_batch_rename_plan(
                            cPaths, dirsBuf.baseAddress, items.count, opts
                        ) else { return [] }
                        defer { fd_batch_plan_free(plan) }
                        var count = 0
                        let entries = fd_batch_plan_entries(plan, &count)
                        guard count > 0, let entries else { return [] }
                        return (0..<count).map { i in
                            let e = entries[i]
                            return PlannedRename(
                                from: String(cString: e.from),
                                to: String(cString: e.to),
                                newName: String(cString: e.new_name),
                                unchanged: e.unchanged,
                                conflict: BatchRenameConflict(rawValue: e.conflict) ?? .invalidName)
                        }
                    }
                }
            }
        }
    }

    static func applyBatchRename(_ pairs: [(from: String, to: String)]) throws {
        guard !pairs.isEmpty else { return }
        try withCStrings(pairs.map(\.from)) { cFrom in
            try withCStrings(pairs.map(\.to)) { cTo in
                var failedPath: UnsafeMutablePointer<CChar>?
                let code = fd_batch_rename_apply(cFrom, cTo, pairs.count, &failedPath)
                if code != 0 {
                    let path = failedPath.map { Core.take($0) } ?? pairs[0].from
                    throw Failure(code: code, path: path)
                }
            }
        }
    }

    private static func decodeUTF8(_ ptr: UnsafePointer<CChar>, count: Int) -> String {
        ptr.withMemoryRebound(to: UInt8.self, capacity: count) { bytes in
            String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
        }
    }

    /// Build `prefix + name` with exact UTF-8 capacity so Swift's String
    /// concatenation does not over-allocate into the next power-of-two bucket.
    private static func joinUTF8(prefix: [UInt8], name: String) -> String {
        let nameLen = name.utf8.count
        let total = prefix.count + nameLen
        return String(unsafeUninitializedCapacity: total) { dst in
            guard let base = dst.baseAddress else { return 0 }
            if !prefix.isEmpty {
                prefix.withUnsafeBytes { src in
                    if let srcBase = src.baseAddress { memcpy(base, srcBase, prefix.count) }
                }
            }
            if nameLen > 0 {
                let copied = name.utf8.withContiguousStorageIfAvailable { src -> Bool in
                    if let srcBase = src.baseAddress {
                        memcpy(base.advanced(by: prefix.count), srcBase, nameLen)
                    }
                    return true
                } ?? false
                if !copied {
                    var offset = prefix.count
                    for byte in name.utf8 {
                        base[offset] = byte
                        offset += 1
                    }
                }
            }
            return total
        }
    }

    private static func take(_ listing: OpaquePointer, parentPrefix: String?) -> [Entry] {
        defer { fd_listing_free(listing) }
        var count = 0
        let entries = fd_listing_entries(listing, &count)
        guard count > 0, let entries else { return [] }
        let prefixBytes = parentPrefix.map { Array($0.utf8) }
        var out: [Entry] = []
        out.reserveCapacity(count)
        for i in 0..<count {
            out.append(Entry(entries[i], parentPrefixBytes: prefixBytes))
        }
        return out
    }

    private static func take(_ string: UnsafeMutablePointer<CChar>) -> String {
        defer { fd_string_free(string) }
        return String(cString: string)
    }

    private static func withCStrings<T>(
        _ strings: [String], _ body: (UnsafePointer<UnsafePointer<CChar>?>) throws -> T
    ) rethrows -> T {
        guard !strings.isEmpty else {
            // An empty array has no address, and the engine reads nothing then.
            var none: UnsafePointer<CChar>?
            return try body(&none)
        }
        var totalBytes = strings.count
        for s in strings { totalBytes += s.utf8.count }
        var arena: [UInt8] = []
        arena.reserveCapacity(totalBytes)
        var offsets: [Int] = []
        offsets.reserveCapacity(strings.count)
        for s in strings {
            offsets.append(arena.count)
            arena.append(contentsOf: s.utf8)
            arena.append(0)
        }
        return try arena.withUnsafeBytes { raw in
            let base = raw.bindMemory(to: CChar.self).baseAddress!
            var ptrs: [UnsafePointer<CChar>?] = []
            ptrs.reserveCapacity(offsets.count)
            for off in offsets { ptrs.append(base.advanced(by: off)) }
            return try ptrs.withUnsafeBufferPointer { try body($0.baseAddress!) }
        }
    }
}

/// A user-facing string in the user's language. English is the key.
func L(_ key: String) -> String { NSLocalizedString(key, comment: "") }

func L(_ key: String, _ arguments: CVarArg...) -> String {
    String(format: L(key), locale: .current, arguments: arguments)
}

extension String {
    var parentFolder: String { (self as NSString).deletingLastPathComponent }
    var fileName: String { (self as NSString).lastPathComponent }
    var fileExtension: String { (self as NSString).pathExtension }
    func appending(name: String) -> String { (self as NSString).appendingPathComponent(name) }

    /// Is this path `folder` or anywhere below it?
    func isInside(_ folder: String) -> Bool {
        self == folder || hasPrefix(folder == "/" ? "/" : folder + "/")
    }

    var fileURL: URL { URL(fileURLWithPath: self) }
    /// Plain `lstat`: FileManager also reads extended attributes, which for the
    /// Desktop and Documents makes macOS stop the app and ask for permission.
    var itemExists: Bool {
        var info = stat()
        return lstat(self, &info) == 0
    }
    var isFolder: Bool {
        var info = stat()
        guard stat(self, &info) == 0 else { return false }
        return (info.st_mode & S_IFMT) == S_IFDIR
    }
    /// True only for an actual directory (not a symlink to one), matching Rust `symlink_metadata().is_dir()`.
    var isRealDirectory: Bool {
        var info = stat()
        guard lstat(self, &info) == 0 else { return false }
        return (info.st_mode & S_IFMT) == S_IFDIR
    }
}
