import AppKit
import UniformTypeIdentifiers

/// One file or folder as the views show it. The same instance is kept for a
/// path across refreshes, so views can hold on to it.
final class FileItem: NSObject {
    private(set) var entry: Core.Entry
    var path: String { entry.path }

    /// Populated asynchronously off the main thread for visible items only.
    var cachedIcon: NSImage? {
        // Folders look different in another theme.
        get { iconVersion == Style.look.version ? storedIcon : nil }
        set { (storedIcon, iconVersion) = (newValue, Style.look.version) }
    }
    private var storedIcon: NSImage?
    private var iconVersion = 0
    var resolvedDisplayName: String?
    var displayNameResolved = false
    var loadedTags: [FinderTag]?

    init(_ entry: Core.Entry) {
        self.entry = entry
    }

    @discardableResult
    func update(_ entry: Core.Entry) -> Bool {
        let changed = self.entry.differs(from: entry)
        if entry.modified != self.entry.modified {
            cachedIcon = nil
            loadedTags = nil
        } else if entry.changed != self.entry.changed {
            loadedTags = nil
        }
        self.entry = entry
        return changed
    }

    var url: URL { URL(fileURLWithPath: path, isDirectory: entry.isDirectory) }

    /// Something to go into, as opposed to an app or other package that opens.
    /// Package status comes straight from the Rust engine (zero main-thread I/O).
    var isFolder: Bool { entry.isDirectory && !entry.isPackage }
    var isPackage: Bool { entry.isPackage }
    /// Shown fainter: hidden, or cut and about to leave.
    var isFaded: Bool { entry.isHidden || Clipboard.isCut(path) }

    /// Fast, synchronous name with zero filesystem I/O. Localized folder names
    /// ("Desktop" -> "Escritorio") resolve asynchronously for visible cells.
    var displayName: String {
        if let resolvedDisplayName { return resolvedDisplayName }
        let shown = FileItem.shown(entry.name)
        let hides = entry.isPackage && shown.lowercased().hasSuffix(".app") || !Preferences.showsExtensions && !isFolder
        guard hides, FileItem.canHideExtension(of: shown) else { return shown }
        return String(shown.dropLast(shown.fileExtension.count + 1))
    }

    /// Whether the name ends in an extension to step back.
    var showsExtension: Bool {
        !entry.isDirectory && (Preferences.showsExtensions || !FileItem.canHideExtension(of: entry.name))
    }

    /// Only an extension that adds nothing to the icon can go. In "Notes 2.0"
    /// the end is part of the name, "invoice.pdf.app" must not pass for a PDF,
    /// and what runs something when opened should say so.
    private static func canHideExtension(of name: String) -> Bool {
        let ext = name.fileExtension
        guard !ext.isEmpty else { return false }
        let stem = name.dropLast(ext.count + 1)
        // Spaces and characters that can't be seen don't make it another ending.
        if let inner = stem.split(separator: ".", omittingEmptySubsequences: false).dropFirst().last,
           knows(String(String.UnicodeScalarView(inner.unicodeScalars.filter(CharacterSet.alphanumerics.contains)))) {
            return false
        }
        return ext.lowercased() == "app" || knows(ext) && !runs(ext)
    }

    private static var known: [String: Bool] = [:]
    private static func knows(_ ext: String) -> Bool {
        guard !ext.isEmpty else { return false }
        return remember(ext, in: &known) { UTType(filenameExtension: $0)?.isDynamic == false }
    }

    private static var running: [String: Bool] = [:]
    private static func runs(_ ext: String) -> Bool {
        remember(ext, in: &running) { ext in
            // These have types that don't say it.
            if ["command", "tool", "terminal", "workflow", "action", "pkg", "mpkg", "jar", "scpt", "scptd",
                "webloc", "inetloc", "fileloc", "url"].contains(ext) { return true }
            guard let type = UTType(filenameExtension: ext) else { return false }
            return [.executable, .script, .application, .internetLocation].contains(where: type.conforms)
        }
    }

    /// Asked for every row, and the answer never changes.
    private static func remember(_ ext: String, in answers: inout [String: Bool], _ ask: (String) -> Bool) -> Bool {
        let key = ext.lowercased()
        if let answer = answers[key] { return answer }
        let answer = ask(key)
        answers[key] = answer
        return answer
    }

    /// Instant cached or type-based icon; never blocks the main thread on disk I/O.
    var icon: NSImage {
        MetadataCache.shared.cachedIcon(for: self) ?? MetadataCache.shared.placeholderIcon(for: entry)
    }

    var kind: String {
        if entry.isSymlink { return L("Alias") }
        if isFolder { return L("Folder") }
        return FileItem.kind(forExtension: entry.name.fileExtension)
    }

    private static var kinds: [String: String] = [:]
    private static func kind(forExtension ext: String) -> String {
        if ext.isEmpty { return L("Document") }
        let key = ext.lowercased()
        if let known = kinds[key] { return known }
        let kind = UTType(filenameExtension: key)?.localizedDescription ?? L("%@ file", ext.uppercased())
        // Some of the system's own descriptions start in lowercase.
        kinds[key] = kind.prefix(1).localizedUppercase + kind.dropFirst()
        return kinds[key]!
    }

    /// The Mac swaps these two: a "/" typed in Finder is stored as ":".
    static func shown(_ name: String) -> String { name.replacingOccurrences(of: ":", with: "/") }
    static func stored(_ name: String) -> String { name.replacingOccurrences(of: "/", with: ":") }
}

enum Format {
    private static let byteFormatter: ByteCountFormatter = {
        let f = ByteCountFormatter()
        f.countStyle = .file
        return f
    }()

    static func size(_ bytes: Int64?) -> String {
        guard let bytes else { return "–" }
        return byteFormatter.string(fromByteCount: bytes)
    }

    private static let dates: [Preferences.DateStyle: DateFormatter] = {
        var all: [Preferences.DateStyle: DateFormatter] = [:]
        for style in Preferences.DateStyle.allCases {
            let formatter = DateFormatter()
            formatter.timeStyle = .short
            switch style {
            case .relative:
                formatter.dateStyle = .medium
                formatter.doesRelativeDateFormatting = true
            case .short: formatter.dateStyle = .short
            case .long: formatter.dateStyle = .medium
            case .sortable:
                // Digits in this order are a standard, not a matter of language.
                formatter.locale = Locale(identifier: "en_US_POSIX")
                formatter.dateFormat = "yyyy-MM-dd HH:mm"
            }
            all[style] = formatter
        }
        return all
    }()

    static func date(_ date: Date) -> String { self.date(date, as: Preferences.dateStyle) }
    static func date(_ date: Date, as style: Preferences.DateStyle) -> String { dates[style]!.string(from: date) }

    private static func dates(_ template: String) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.setLocalizedDateFormatFromTemplate(template)
        return formatter
    }
    private static let times = dates("jmm")
    private static let days = dates("dMMM")
    private static let years = dates("ddMMyy")

    /// As short as it can be and still say when: the time today, the day this
    /// year, the date before that.
    static func shortDate(_ date: Date) -> String {
        let calendar = Calendar.current
        if calendar.isDateInToday(date) { return times.string(from: date) }
        let isThisYear = calendar.isDate(date, equalTo: Date(), toGranularity: .year)
        return (isThisYear ? days : years).string(from: date)
    }

    static func count(_ count: Int) -> String {
        count == 1 ? L("1 item") : L("%d items", count)
    }
}
