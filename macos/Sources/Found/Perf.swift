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
    private let smallFileIcons = NSCache<NSString, CGImage>()
    private let smallWrappedIcons = NSCache<NSString, NSImage>()
    private var typeIcons: [String: NSImage] = [:]
    private var smallTypeIcons: [String: CGImage] = [:]
    private var smallTypeWrapped: [String: NSImage] = [:]
    private lazy var folderIcon: NSImage = NSWorkspace.shared.icon(for: .folder)
    private lazy var genericFileIcon: NSImage = NSWorkspace.shared.icon(for: .data)

    private init() {
        fileIcons.countLimit = 1000
        fileIcons.totalCostLimit = 32 * 1024 * 1024
        smallFileIcons.countLimit = 1000
        smallFileIcons.totalCostLimit = 8 * 1024 * 1024
        smallWrappedIcons.countLimit = 1000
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

    /// Pre-rasterized BGRA8 placeholder CGImage for list/column cells.
    /// Avoids IconServices/NSImageView main-thread placeholder lookups on every cell.
    func smallPlaceholderCGImage(for entry: Core.Entry, scale: CGFloat, isDark: Bool) -> CGImage? {
        let scaleKey = max(1, Int(scale.rounded()))
        let typeKey = (entry.isDirectory && !entry.isPackage) ? "\0dir" : entry.name.fileExtension.lowercased()
        let cacheKey = "\(smallKind(scaleKey, isDark: isDark))|\(typeKey)"
        if let cached = smallTypeIcons[cacheKey] { return cached }
        guard let cg = MetadataCache.rasterize(
            placeholderIcon(for: entry).settled(isDark: isDark), side: smallSide, scale: CGFloat(scaleKey)) else {
            return nil
        }
        smallTypeIcons[cacheKey] = cg
        return cg
    }

    /// Cached real 20pt CGImage if already rasterized, else nil.
    func cachedSmallCGImage(for item: FileItem, scale: CGFloat, isDark: Bool) -> CGImage? {
        let scaleKey = max(1, Int(scale.rounded()))
        let key = smallIconKey(for: item, scaleKey: scaleKey, isDark: isDark)
        if let cg = smallFileIcons.object(forKey: key) { return cg }
        if let icon = cachedIcon(for: item),
           let cg = MetadataCache.rasterize(icon.settled(isDark: isDark), side: smallSide, scale: CGFloat(scaleKey)) {
            smallFileIcons.setObject(cg, forKey: key, cost: smallCost(scaleKey))
            return cg
        }
        return nil
    }

    /// Cached CGImage-backed 20pt NSImage (never ISConcreteIcon) for Motion.fly and dragging.
    func smallNSImage(for item: FileItem, scale: CGFloat, isDark: Bool) -> NSImage {
        let scaleKey = max(1, Int(scale.rounded()))
        let key = smallIconKey(for: item, scaleKey: scaleKey, isDark: isDark)
        if let wrapped = smallWrappedIcons.object(forKey: key) { return wrapped }
        if let cg = cachedSmallCGImage(for: item, scale: CGFloat(scaleKey), isDark: isDark) {
            let img = NSImage(cgImage: cg, size: NSSize(width: smallSide, height: smallSide))
            smallWrappedIcons.setObject(img, forKey: key)
            return img
        }
        let typeKey = (item.entry.isDirectory && !item.entry.isPackage)
            ? "\0dir" : item.entry.name.fileExtension.lowercased()
        let cacheKey = "\(smallKind(scaleKey, isDark: isDark))|\(typeKey)"
        if let wrapped = smallTypeWrapped[cacheKey] { return wrapped }
        if let cg = smallPlaceholderCGImage(for: item.entry, scale: CGFloat(scaleKey), isDark: isDark) {
            let img = NSImage(cgImage: cg, size: NSSize(width: smallSide, height: smallSide))
            smallTypeWrapped[cacheKey] = img
            return img
        }
        return item.icon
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

    /// Load and pre-rasterize the real 20pt CGImage off the main thread for list/column cells.
    func loadSmallIcon(for item: FileItem, scale: CGFloat, isDark: Bool, completion: @escaping (CGImage) -> Void) {
        let scaleKey = max(1, Int(scale.rounded()))
        if let ready = cachedSmallCGImage(for: item, scale: CGFloat(scaleKey), isDark: isDark) {
            completion(ready)
            return
        }
        let path = item.path
        let fullKey = iconKey(for: item)
        let smallKey = smallIconKey(for: item, scaleKey: scaleKey, isDark: isDark)
        let (side, cost) = (smallSide, smallCost(scaleKey))
        let look = Style.look
        let isThemed = look.folder != nil && item.isFolder
        iconQueue.async { [weak self, weak item] in
            var image = NSWorkspace.shared.icon(forFile: path)
            if isThemed { image = FolderArt.picture(of: path, system: image, in: look) }
            guard let cg = MetadataCache.rasterize(image.settled(isDark: isDark), side: side, scale: CGFloat(scaleKey)) else { return }
            DispatchQueue.main.async {
                guard look === Style.look else { return }
                self?.fileIcons.setObject(image, forKey: fullKey, cost: 32 * 1024)
                self?.smallFileIcons.setObject(cg, forKey: smallKey, cost: cost)
                item?.cachedIcon = image
                completion(cg)
            }
        }
    }

    /// Rasterize an NSImage into a premultiplied BGRA8 CGImage at exact point size and scale
    /// so Core Animation uploads it directly without main-thread IconServices work.
    static func rasterize(_ image: NSImage, side: CGFloat, scale: CGFloat) -> CGImage? {
        let px = Int((side * scale).rounded())
        guard px > 0, let ctx = CGContext(
            data: nil, width: px, height: px, bitsPerComponent: 8, bytesPerRow: 0,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        ) else { return nil }
        ctx.interpolationQuality = .high
        ctx.scaleBy(x: scale, y: scale)
        let src = image.size
        let drawRect: NSRect
        if src.width > 0 && src.height > 0 && src.width != src.height {
            let ratio = min(side / src.width, side / src.height)
            let w = src.width * ratio
            let h = src.height * ratio
            drawRect = NSRect(x: (side - w) / 2, y: (side - h) / 2, width: w, height: h)
        } else {
            drawRect = NSRect(x: 0, y: 0, width: side, height: side)
        }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        image.draw(in: drawRect, from: .zero, operation: .copy, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        return ctx.makeImage()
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

    private func smallIconKey(for item: FileItem, scaleKey: Int, isDark: Bool) -> NSString {
        "\(item.path)|\(item.entry.modified.timeIntervalSince1970)|\(smallKind(scaleKey, isDark: isDark))" as NSString
    }

    /// Everything about a small icon that is not the file. Only a theme's
    /// folders are different at night.
    private func smallKind(_ scaleKey: Int, isDark: Bool) -> String {
        "\(scaleKey)|\(Style.look.version)|\(isDark && Style.look.folder != nil)"
    }

    /// How large icons are in lists and columns.
    private var smallSide: CGFloat { Style.look.theme.list.iconSize }
    private func smallCost(_ scaleKey: Int) -> Int { Int(smallSide * smallSide) * scaleKey * scaleKey * 4 }
}
