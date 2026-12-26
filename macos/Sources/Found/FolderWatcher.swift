import CoreServices
import Foundation
import os

/// Reports which folders below `root` had something change in them.
/// Stream creation, start, and teardown run on a serial background queue so
/// switching folders never blocks the main thread on FSEvents IPC.
final class FolderWatcher {
    private static let queue = DispatchQueue(label: "found.watcher", qos: .userInitiated)

    private final class State {
        let root: String
        /// The system reports real paths; this undoes links such as /tmp.
        private var realRoot: String
        private var stream: FSEventStreamRef?
        private var stopped = false
        private let handler: OSAllocatedUnfairLock<((Set<String>) -> Void)?>

        init(root: String, onChange: @escaping (Set<String>) -> Void) {
            self.root = root
            self.realRoot = root
            self.handler = OSAllocatedUnfairLock(initialState: onChange)
        }

        func cancel() {
            handler.withLock { $0 = nil }
        }

        /// Runs exclusively on `FolderWatcher.queue`.
        func start() {
            guard !stopped, handler.withLock({ $0 != nil }) else { return }
            realRoot = realpath(root, nil).map { pointer in
                defer { free(pointer) }
                return String(cString: pointer)
            } ?? root

            var context = FSEventStreamContext()
            context.info = Unmanaged.passUnretained(self).toOpaque()
            let callback: FSEventStreamCallback = { _, info, count, paths, _, _ in
                let state = Unmanaged<State>.fromOpaque(info!).takeUnretainedValue()
                let paths = Unmanaged<CFArray>.fromOpaque(paths).takeUnretainedValue() as! [String]
                state.report(paths.prefix(count))
            }
            let created = FSEventStreamCreate(
                nil, callback, &context, [root] as CFArray,
                FSEventStreamEventId(kFSEventStreamEventIdSinceNow), 0.25,
                FSEventStreamCreateFlags(
                    kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagNoDefer
                        | kFSEventStreamCreateFlagWatchRoot))
            guard let created else { return }
            stream = created
            FSEventStreamSetDispatchQueue(created, FolderWatcher.queue)
            FSEventStreamStart(created)
        }

        /// Runs exclusively on `FolderWatcher.queue`.
        func stop() {
            stopped = true
            guard let stream else { return }
            self.stream = nil
            FSEventStreamStop(stream)
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
        }

        /// Runs on `FolderWatcher.queue`; normalizes paths off-main and forwards to main.
        private func report(_ paths: ArraySlice<String>) {
            guard !stopped else { return }
            let mapped = Set(paths.map { path in
                let path = path.count > 1 && path.hasSuffix("/") ? String(path.dropLast()) : path
                guard realRoot != root, path.isInside(realRoot) else { return path }
                return root + path.dropFirst(realRoot.count)
            })
            DispatchQueue.main.async { [weak self] in
                guard let onChange = self?.handler.withLock({ $0 }) else { return }
                onChange(mapped)
            }
        }
    }

    private let state: State

    init(root: String, onChange: @escaping (Set<String>) -> Void) {
        let state = State(root: root, onChange: onChange)
        self.state = state
        FolderWatcher.queue.async { state.start() }
    }

    deinit {
        let state = self.state
        state.cancel()
        FolderWatcher.queue.async { state.stop() }
    }
}
