import AppKit

/// One macOS Finder tag, compatible with `com.apple.metadata:_kMDItemUserTags`
/// and legacy `com.apple.FinderInfo` label bits.
struct FinderTag: Equatable, Hashable {
    let name: String
    /// Finder color index: 0=none, 1=gray, 2=green, 3=purple, 4=blue, 5=yellow, 6=red, 7=orange.
    let colorIndex: Int

    var color: NSColor? { FinderTagColor(rawValue: colorIndex)?.color }

    /// Serialized format used by Finder inside `_kMDItemUserTags`.
    var serialized: String {
        colorIndex > 0 ? "\(name)\n\(colorIndex)" : name
    }

    static func parse(_ raw: String) -> FinderTag {
        if let newline = raw.firstIndex(of: "\n") {
            let name = String(raw[..<newline])
            let idx = Int(raw[raw.index(after: newline)...].trimmingCharacters(in: .whitespaces)) ?? 0
            return FinderTag(name: name, colorIndex: (0...7).contains(idx) ? idx : 0)
        }
        let inferred = FinderTagColor.infer(fromName: raw)?.rawValue ?? 0
        return FinderTag(name: raw, colorIndex: inferred)
    }
}

/// The 7 standard Finder tag colors, ordered as Finder shows them.
enum FinderTagColor: Int, CaseIterable {
    case red = 6
    case orange = 7
    case yellow = 5
    case green = 2
    case blue = 4
    case purple = 3
    case gray = 1

    var title: String {
        switch self {
        case .red: L("Red")
        case .orange: L("Orange")
        case .yellow: L("Yellow")
        case .green: L("Green")
        case .blue: L("Blue")
        case .purple: L("Purple")
        case .gray: L("Gray")
        }
    }

    var color: NSColor {
        switch self {
        case .red: .systemRed
        case .orange: .systemOrange
        case .yellow: .systemYellow
        case .green: .systemGreen
        case .blue: .systemBlue
        case .purple: .systemPurple
        case .gray: .systemGray
        }
    }

    var defaultTag: FinderTag { FinderTag(name: title, colorIndex: rawValue) }

    private static let cachedDefaultDots: [FinderTagColor: NSImage] = Dictionary(
        uniqueKeysWithValues: FinderTagColor.allCases.map { ($0, $0.makeDotImage(diameter: 10)) }
    )

    /// Small colored dot image suitable for menu items.
    func dotImage(diameter: CGFloat = 10) -> NSImage {
        if diameter == 10, let cached = FinderTagColor.cachedDefaultDots[self] { return cached }
        return makeDotImage(diameter: diameter)
    }

    private func makeDotImage(diameter: CGFloat) -> NSImage {
        let size = NSSize(width: diameter + 2, height: diameter + 2)
        return NSImage(size: size, flipped: false) { _ in
            let rect = NSRect(x: 1, y: 1, width: diameter, height: diameter)
            let path = NSBezierPath(ovalIn: rect)
            self.color.setFill()
            path.fill()
            NSColor.labelColor.withAlphaComponent(0.2).setStroke()
            path.lineWidth = 0.5
            path.stroke()
            return true
        }
    }

    static func infer(fromName name: String) -> FinderTagColor? {
        switch name.lowercased() {
        case "red", "rojo": .red
        case "orange", "naranja": .orange
        case "yellow", "amarillo": .yellow
        case "green", "verde": .green
        case "blue", "azul": .blue
        case "purple", "morado", "púrpura", "purpura": .purple
        case "gray", "grey", "gris": .gray
        default: nil
        }
    }
}

/// Reads and writes Finder-compatible tags off the main thread.
/// Tags are ONLY read on demand for items actually on screen (never during
/// directory listing or at launch), keeping both listing fast and macOS
/// permission prompts untouched.
final class FinderTags {
    static let shared = FinderTags()
    static let didChange = Notification.Name("FoundFinderTagsDidChange")
    static let pathsUserInfoKey = "paths"

    private static let userTagsAttr = "com.apple.metadata:_kMDItemUserTags"
    private static let finderInfoAttr = "com.apple.FinderInfo"

    /// Concurrent queue so a slow or permission-gated path never stalls other visible rows.
    private let queue = DispatchQueue(label: "found.tags", qos: .utility, attributes: .concurrent)
    private let cache = NSCache<NSString, TagBox>()

    private final class TagBox {
        let tags: [FinderTag]
        let modified: Date
        let changed: Int64
        init(_ tags: [FinderTag], modified: Date, changed: Int64) {
            self.tags = tags
            self.modified = modified
            self.changed = changed
        }
    }

    private init() {
        cache.countLimit = 4000
    }

    func cached(for item: FileItem) -> [FinderTag]? {
        if let loaded = item.loadedTags { return loaded }
        if let box = cache.object(forKey: item.path as NSString),
           box.changed == item.entry.changed, box.modified == item.entry.modified {
            item.loadedTags = box.tags
            return box.tags
        }
        return nil
    }

    /// Load tags asynchronously for one visible item.
    func load(for item: FileItem, completion: @escaping ([FinderTag]) -> Void) {
        if let ready = cached(for: item) {
            completion(ready)
            return
        }
        let path = item.path
        let modified = item.entry.modified
        let changed = item.entry.changed
        let key = path as NSString
        queue.async { [weak self, weak item] in
            guard item != nil else { return }
            let tags = FinderTags.readSync(at: path)
            DispatchQueue.main.async {
                let previous = self?.cache.object(forKey: key)
                self?.cache.setObject(TagBox(tags, modified: modified, changed: changed), forKey: key)
                item?.loadedTags = tags
                completion(tags)
                // If Finder changed a file's tags externally, notify listeners (e.g. Inspector).
                if let previous, previous.tags != tags {
                    NotificationCenter.default.post(
                        name: FinderTags.didChange, object: nil,
                        userInfo: [FinderTags.pathsUserInfoKey: Set([path]), "tags": [path: tags]])
                }
            }
        }
    }

    /// Synchronous read (call only on background queue or during an explicit user tag edit).
    static func readSync(at path: String) -> [FinderTag] {
        if let data = Core.getXattr(path, name: userTagsAttr),
           let rawList = try? PropertyListSerialization.propertyList(from: data, options: [], format: nil) as? [String] {
            return rawList.map(FinderTag.parse)
        }
        // Fall back to legacy FinderInfo label color when _kMDItemUserTags is absent.
        if let info = Core.getXattr(path, name: finderInfoAttr), info.count >= 10 {
            let label = Int((info[9] & 0x0E) >> 1)
            if let standard = FinderTagColor(rawValue: label) {
                return [standard.defaultTag]
            }
        }
        return []
    }

    /// Write Finder-compatible tags to disk and update the in-memory cache.
    func writeSync(_ tags: [FinderTag], at path: String) throws {
        if tags.isEmpty {
            try Core.removeXattr(path, name: FinderTags.userTagsAttr)
        } else {
            let raw = tags.map(\.serialized)
            let data = try PropertyListSerialization.data(fromPropertyList: raw, format: .binary, options: 0)
            try Core.setXattr(path, name: FinderTags.userTagsAttr, data: data)
        }
        // Keep FinderInfo label bits in sync with the primary colored tag (Finder convention).
        let primaryColor = tags.last(where: { $0.colorIndex > 0 })?.colorIndex ?? 0
        if var info = Core.getXattr(path, name: FinderTags.finderInfoAttr), info.count >= 32 {
            info[9] = (info[9] & ~0x0E) | UInt8((primaryColor & 0x07) << 1)
            try? Core.setXattr(path, name: FinderTags.finderInfoAttr, data: info)
        } else if primaryColor > 0 {
            var info = Data(count: 32)
            info[9] = UInt8((primaryColor & 0x07) << 1)
            try? Core.setXattr(path, name: FinderTags.finderInfoAttr, data: info)
        }
    }

    static func fileStamp(at path: String) -> (modified: Date, changed: Int64)? {
        var st = stat()
        guard lstat(path, &st) == 0 else { return nil }
        let sec = Int64(st.st_mtimespec.tv_sec)
        let nsec = Int64(st.st_mtimespec.tv_nsec)
        let modMs: Int64 = if sec >= 0 {
            sec &* 1000 &+ nsec / 1_000_000
        } else if nsec == 0 {
            sec &* 1000
        } else {
            (sec &+ 1) &* 1000 &- (1_000_000_000 - nsec) / 1_000_000
        }
        let chgNs = Int64(st.st_ctimespec.tv_sec) &* 1_000_000_000 &+ Int64(st.st_ctimespec.tv_nsec)
        return (Date(timeIntervalSince1970: Double(modMs) / 1000), chgNs)
    }

    func invalidate(
        paths: [String],
        newTags: [String: [FinderTag]]? = nil,
        stamps: [String: (modified: Date, changed: Int64)]? = nil
    ) {
        for path in paths {
            let key = path as NSString
            if let tags = newTags?[path], let stamp = stamps?[path] {
                cache.setObject(TagBox(tags, modified: stamp.modified, changed: stamp.changed), forKey: key)
            } else {
                cache.removeObject(forKey: key)
            }
        }
        NotificationCenter.default.post(
            name: FinderTags.didChange, object: nil,
            userInfo: [FinderTags.pathsUserInfoKey: Set(paths), "tags": newTags ?? [:]])
    }
}

/// Compact row of colored Finder tag dots (up to 3 visible dots).
final class TagDotsView: NSView {
    private var colors: [NSColor] = [] {
        didSet {
            let hidden = colors.isEmpty
            if isHidden != hidden { isHidden = hidden }
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    var dotSize: CGFloat = 8
    var overlap: CGFloat = 2

    override init(frame: NSRect) {
        super.init(frame: frame)
        isHidden = true
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ tags: [FinderTag]) {
        let next = TagDotsView.colors(of: tags)
        if next != colors { colors = next }
    }

    static func colors(of tags: [FinderTag]) -> [NSColor] { Array(tags.compactMap(\.color).prefix(3)) }

    /// The same dots, to set inside a line of text.
    static func image(of colors: [NSColor]) -> NSImage {
        let size = NSSize(width: 9 + CGFloat(colors.count - 1) * 5.5, height: 8)
        return NSImage(size: size, flipped: false) { _ in
            draw(colors, dotSize: 7, step: 5.5, y: 0)
            return true
        }
    }

    override var intrinsicContentSize: NSSize {
        guard !colors.isEmpty else { return .zero }
        let step = dotSize - overlap
        let width = dotSize + CGFloat(colors.count - 1) * step + 2
        return NSSize(width: width, height: dotSize + 2)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard !colors.isEmpty else { return }
        TagDotsView.draw(colors, dotSize: dotSize, step: dotSize - overlap, y: (bounds.height - dotSize) / 2)
    }

    private static func draw(_ colors: [NSColor], dotSize: CGFloat, step: CGFloat, y: CGFloat) {
        for (i, color) in colors.enumerated() {
            let x = 1 + CGFloat(i) * step
            let path = NSBezierPath(ovalIn: NSRect(x: x, y: y, width: dotSize, height: dotSize))
            color.setFill()
            path.fill()
            NSColor.controlBackgroundColor.setStroke()
            path.lineWidth = 0.75
            path.stroke()
        }
    }
}
