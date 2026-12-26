import CoreServices
import Foundation

/// Reports which folders below `root` had something change in them.
final class FolderWatcher {
    private var stream: FSEventStreamRef?
    private let root: String
    /// The system reports real paths; this undoes links such as /tmp.
    private let realRoot: String
    private let onChange: (Set<String>) -> Void

    init(root: String, onChange: @escaping (Set<String>) -> Void) {
        self.root = root
        realRoot = realpath(root, nil).map { pointer in
            defer { free(pointer) }
            return String(cString: pointer)
        } ?? root
        self.onChange = onChange

        var context = FSEventStreamContext()
        context.info = Unmanaged.passUnretained(self).toOpaque()
        let callback: FSEventStreamCallback = { _, info, count, paths, _, _ in
            let watcher = Unmanaged<FolderWatcher>.fromOpaque(info!).takeUnretainedValue()
            let paths = Unmanaged<CFArray>.fromOpaque(paths).takeUnretainedValue() as! [String]
            watcher.report(paths.prefix(count))
        }
        stream = FSEventStreamCreate(
            nil, callback, &context, [root] as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0.25,
            FSEventStreamCreateFlags(
                kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagNoDefer
                    | kFSEventStreamCreateFlagWatchRoot))
        if let stream {
            FSEventStreamSetDispatchQueue(stream, .main)
            FSEventStreamStart(stream)
        }
    }

    deinit {
        guard let stream else { return }
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        FSEventStreamRelease(stream)
    }

    private func report(_ paths: ArraySlice<String>) {
        onChange(Set(paths.map { path in
            let path = path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
            guard realRoot != root, path.isInside(realRoot) else { return path }
            return root + path.dropFirst(realRoot.count)
        }))
    }
}
