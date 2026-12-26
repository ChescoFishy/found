import AppKit

/// Files on the pasteboard, and which of them were cut and will leave when pasted.
///
/// macOS warns when an app reads what another one copied without being asked to
/// paste. So this looks only when Found comes to the front or a menu opens, only
/// if something was copied since, and then only at what kind of thing it is.
enum Clipboard {
    static let cutChanged = Notification.Name("FoundCutChanged")
    static let changed = Notification.Name("FoundClipboardChanged")
    private static let cutMarker = NSPasteboard.PasteboardType("app.found.cut")
    private static var cut: Set<String> = []
    /// The change count of what is described below.
    private static var seen = -1
    private static var seenSince: TimeInterval = -10

    struct Files: Equatable {
        let count: Int
        /// The path of a single file, if it can be known without a warning.
        let only: String?
        let isMove: Bool
    }

    private(set) static var files: Files?

    enum CopiedPath {
        case none
        /// There is text, and only reading it would tell. That waits for a click.
        case perhaps
        case known(PathText.Place)
    }
    private static var knownPath: CopiedPath?

    static func isCut(_ path: String) -> Bool { !cut.isEmpty && cut.contains(path) }

    static func put(_ items: [FileItem], cut isCut: Bool) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.writeObjects(items.map { $0.url as NSURL })
        if isCut { pasteboard.setData(Data(), forType: cutMarker) }
        setCut(isCut ? Set(items.map(\.path)) : [])
        nowHolds(Files(count: items.count, only: items.count == 1 ? items[0].path : nil, isMove: isCut))
    }

    static func put(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        setCut([])
        nowHolds(nil)
    }

    static var isMove: Bool { NSPasteboard.general.types?.contains(cutMarker) == true }
    static var paths: [String] { FileViewController.paths(on: .general) }
    static var text: String? { NSPasteboard.general.string(forType: .string) }

    /// Which copy this is. It is another one as soon as anything is copied.
    static var current: Int { NSPasteboard.general.changeCount }

    /// What was cut has gone from there, so it cannot be pasted again. Moving
    /// can take a while; what was copied since is not ours to throw away.
    static func finishMove(of pasted: Int) {
        guard pasted == current else { return }
        NSPasteboard.general.clearContents()
        setCut([])
        nowHolds(nil)
    }

    /// Another app may have copied something since; then nothing is cut any more.
    static func check() {
        let pasteboard = NSPasteboard.general
        let now = ProcessInfo.processInfo.systemUptime
        if pasteboard.changeCount != seen {
            seenSince = now
        } else if files != nil || now - seenSince > 1 {
            // Another app may still be busy copying: a no counts once that is over.
            return
        }
        setCut([])
        guard pasteboard.types?.contains(.fileURL) == true else { return nowHolds(nil) }
        let count = pasteboard.pasteboardItems?.count ?? 1
        let only = count == 1 && mayRead ? paths.first : nil
        nowHolds(Files(count: count, only: only, isMove: isMove))
    }

    /// Whether the text that was copied is the path of something. Asked for
    /// when a menu opens.
    static var copiedPath: CopiedPath {
        check()
        if let knownPath { return knownPath }
        let found = lookForPath()
        knownPath = found
        return found
    }

    private static func lookForPath() -> CopiedPath {
        guard files == nil, NSPasteboard.general.types?.contains(.string) == true else { return .none }
        guard mayRead else { return .perhaps }
        guard let text, let first = PathText.candidates(in: text).first else { return .none }
        // A disk that is far away could keep the menu waiting.
        if first.isInside("/Volumes") { return .perhaps }
        return PathText.place(in: text).map(CopiedPath.known) ?? .none
    }

    private static var mayRead: Bool {
        if #available(macOS 15.4, *) { return NSPasteboard.general.accessBehavior == .alwaysAllow }
        return true
    }

    private static func nowHolds(_ new: Files?) {
        seen = NSPasteboard.general.changeCount
        knownPath = nil
        guard new != files else { return }
        files = new
        NotificationCenter.default.post(name: changed, object: nil)
    }

    private static func setCut(_ paths: Set<String>) {
        guard paths != cut else { return }
        cut = paths
        NotificationCenter.default.post(name: cutChanged, object: nil)
    }

    // MARK: In words

    /// What pasting would do, such as “Paste “Photos””.
    static var pasteTitle: String {
        guard let files else { return L("Paste") }
        if let only = files.only {
            return L(files.isMove ? "Move “%@” Here" : "Paste “%@”", shortened(SidebarController.quickName(for: only)))
        }
        return L(files.isMove ? "Move %@ Here" : "Paste %@", Format.count(files.count))
    }

    static func shortened(_ name: String) -> String {
        name.count > 32 ? name.prefix(20) + "…" + name.suffix(10) : name
    }
}
