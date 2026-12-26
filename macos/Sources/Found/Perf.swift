import AppKit
import os
import UniformTypeIdentifiers

/// Performance instrumentation (Instruments signposts) and off-main-thread
/// icon / display-name caches so opening large folders never stalls a frame.
enum Perf {
    static let log = OSLog(subsystem: "app.found.Found", category: "Performance")
    static let signposter = OSSignposter(logHandle: log)
    static let logTiming = ProcessInfo.processInfo.environment["FOUND_TIMING"] != nil

    private static var processStart: CFAbsoluteTime = 0
    private static var turnStart: CFAbsoluteTime = 0
    private static var turnCpuStart: UInt64 = 0
    private static var commitStart: CFAbsoluteTime = 0
    private static var reportedFirstWindow = false
    private static var observersInstalled = false

    private static let minTurnMs: Double = {
        guard let raw = ProcessInfo.processInfo.environment["FOUND_TIMING"],
              let value = Double(raw), raw != "1" else { return 0.5 }
        return value
    }()

    /// Opt-in main-thread run-loop turn observer (includes layout, display and
    /// Core Animation commit). Installs nothing unless `FOUND_TIMING` is set.
    static func startIfEnabled() {
        guard logTiming, !observersInstalled else { return }
        observersInstalled = true
        processStart = CFAbsoluteTimeGetCurrent()
        turnStart = processStart
        turnCpuStart = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)

        let loop = CFRunLoopGetMain()
        let wake = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.afterWaiting.rawValue
                | CFRunLoopActivity.beforeTimers.rawValue
                | CFRunLoopActivity.beforeSources.rawValue,
            true,
            -1_000_000_000
        ) { _, _ in
            if turnStart == 0 {
                turnStart = CFAbsoluteTimeGetCurrent()
                turnCpuStart = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
                commitStart = 0
            }
        }
        let preCommit = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.beforeWaiting.rawValue,
            true,
            -1_000_000_000
        ) { _, _ in
            if turnStart > 0 {
                commitStart = CFAbsoluteTimeGetCurrent()
            }
        }
        let postCommit = CFRunLoopObserverCreateWithHandler(
            nil,
            CFRunLoopActivity.beforeWaiting.rawValue,
            true,
            1_000_000_000
        ) { _, _ in
            let now = CFAbsoluteTimeGetCurrent()
            let cpuNow = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            if turnStart > 0 {
                let totalMs = (now - turnStart) * 1000
                let cpuMs = Double(cpuNow &- turnCpuStart) / 1_000_000
                let commitMs = commitStart > 0 ? (now - commitStart) * 1000 : 0
                let workMs = max(0, totalMs - commitMs)
                if totalMs >= minTurnMs {
                    let epoch = now + kCFAbsoluteTimeIntervalSince1970
                    fputs(String(
                        format: "[timing] @%.4f turn: %.2f ms (cpu=%.2f work=%.2f commit=%.2f)\n",
                        epoch, totalMs, cpuMs, workMs, commitMs
                    ), stderr)
                }
                turnStart = 0
                commitStart = 0
            }
            if !reportedFirstWindow,
               NSApp.windows.contains(where: { $0.isVisible && $0.frame.width > 200 }) {
                reportedFirstWindow = true
                let launchMs = (now - processStart) * 1000
                let epoch = now + kCFAbsoluteTimeIntervalSince1970
                fputs(String(format: "[timing] @%.4f LaunchToFirstWindow: %.2f ms\n", epoch, launchMs), stderr)
            }
        }
        if let wake { CFRunLoopAddObserver(loop, wake, .commonModes) }
        if let preCommit { CFRunLoopAddObserver(loop, preCommit, .commonModes) }
        if let postCommit { CFRunLoopAddObserver(loop, postCommit, .commonModes) }
    }

    static func measureMain(_ label: String, _ work: () -> Void) {
        guard logTiming else { return work() }
        let start = CFAbsoluteTimeGetCurrent()
        work()
        let now = CFAbsoluteTimeGetCurrent()
        let ms = (now - start) * 1000
        let epoch = now + kCFAbsoluteTimeIntervalSince1970
        fputs(String(format: "[timing] @%.4f %@: %.2f ms\n", epoch, label, ms), stderr)
    }

    static func report(_ label: String, ms: Double) {
        guard logTiming else { return }
        let epoch = CFAbsoluteTimeGetCurrent() + kCFAbsoluteTimeIntervalSince1970
        fputs(String(format: "[timing] @%.4f %@: %.2f ms\n", epoch, label, ms), stderr)
    }
}

/// Resolves per-file icons and localized folder names off the main thread,
/// serving instant cached placeholders synchronously on the main thread.
final class MetadataCache {
    static let shared = MetadataCache()

    private let iconQueue = DispatchQueue(label: "found.icons", qos: .userInitiated, attributes: .concurrent)
    private let nameQueue = DispatchQueue(label: "found.names", qos: .utility, attributes: .concurrent)
    private let fileIcons = NSCache<NSString, NSImage>()
    private var typeIcons: [String: NSImage] = [:]
    private lazy var folderIcon: NSImage = NSWorkspace.shared.icon(for: .folder)
    private lazy var genericFileIcon: NSImage = NSWorkspace.shared.icon(for: .data)

    private init() {
        fileIcons.countLimit = 1000
        fileIcons.totalCostLimit = 32 * 1024 * 1024
    }

    /// Instant, zero-I/O placeholder icon suitable for synchronous cell setup.
    func placeholderIcon(for entry: Core.Entry) -> NSImage {
        if entry.isDirectory && !entry.isPackage {
            return Style.look.folder ?? folderIcon
        }
        let ext = entry.name.fileExtension.lowercased()
        if ext.isEmpty { return genericFileIcon }
        if let cached = typeIcons[ext] { return cached }
        let icon: NSImage
        if let type = UTType(filenameExtension: ext) {
            icon = NSWorkspace.shared.icon(for: type)
        } else {
            icon = genericFileIcon
        }
        typeIcons[ext] = icon
        return icon
    }

    /// Cached real file icon if already loaded, else nil (caller shows placeholder).
    func cachedIcon(for item: FileItem) -> NSImage? {
        if let icon = item.cachedIcon { return icon }
        let key = iconKey(for: item)
        if let icon = fileIcons.object(forKey: key) {
            item.cachedIcon = icon
            return icon
        }
        return nil
    }

    /// Load the real macOS icon off the main thread (for visible items only).
    func loadIcon(for item: FileItem, completion: @escaping (NSImage) -> Void) {
        if let ready = cachedIcon(for: item) {
            completion(ready)
            return
        }
        let path = item.path
        let key = iconKey(for: item)
        let look = Style.look
        let isThemed = look.folder != nil && item.isFolder
        iconQueue.async { [weak self, weak item] in
            var image = NSWorkspace.shared.icon(forFile: path)
            if isThemed { image = FolderArt.picture(of: path, system: image, in: look) }
            DispatchQueue.main.async {
                guard look === Style.look else { return }
                self?.fileIcons.setObject(image, forKey: key, cost: 32 * 1024)
                item?.cachedIcon = image
                completion(image)
            }
        }
    }

    /// Resolve localized folder/app display name off the main thread (for visible
    /// items only — never called across all 10k rows or at launch).
    func loadDisplayName(for item: FileItem, completion: @escaping (String) -> Void) {
        guard !item.displayNameResolved else { return }
        let ext = item.entry.name.fileExtension
        guard item.entry.isDirectory, ext.isEmpty || ext.caseInsensitiveCompare("app") == .orderedSame else {
            item.displayNameResolved = true
            return
        }
        let path = item.path
        let fallback = item.displayName
        nameQueue.async { [weak item] in
            let localized = FileManager.default.displayName(atPath: path)
            DispatchQueue.main.async {
                guard let item else { return }
                item.displayNameResolved = true
                if localized != fallback {
                    item.resolvedDisplayName = localized
                    completion(localized)
                }
            }
        }
    }

    private func iconKey(for item: FileItem) -> NSString {
        "\(item.path)|\(item.entry.modified.timeIntervalSince1970)|\(Style.look.version)" as NSString
    }
}
