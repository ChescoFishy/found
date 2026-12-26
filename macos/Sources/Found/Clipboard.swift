import AppKit

/// Files on the pasteboard, and which of them were cut and will leave when pasted.
enum Clipboard {
    static let cutChanged = Notification.Name("FoundCutChanged")
    private static let cutMarker = NSPasteboard.PasteboardType("app.found.cut")
    private static var cut: Set<String> = []
    private static var cutCount = 0

    static func isCut(_ path: String) -> Bool { !cut.isEmpty && cut.contains(path) }

    static func put(_ items: [FileItem], cut isCut: Bool) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.writeObjects(items.map { $0.url as NSURL })
        if isCut { pasteboard.setData(Data(), forType: cutMarker) }
        setCut(isCut ? Set(items.map(\.path)) : [])
    }

    static func put(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        setCut([])
    }

    static var isMove: Bool { NSPasteboard.general.types?.contains(cutMarker) == true }
    static var paths: [String] { FileViewController.paths(on: .general) }

    /// Whether there is something to paste. The toolbar asks after every event,
    /// so the kinds of data are looked at once per copy, and never the data.
    static var hasFiles: Bool {
        let pasteboard = NSPasteboard.general
        let now = ProcessInfo.processInfo.systemUptime
        if seen.count != pasteboard.changeCount { seen = (pasteboard.changeCount, now, nil) }
        if let hasFiles = seen.hasFiles { return hasFiles }
        let hasFiles = pasteboard.canReadObject(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
        // Another app may still be busy copying: a no counts once that is over.
        if hasFiles || now - seen.since > 1 { seen.hasFiles = hasFiles }
        return hasFiles
    }
    private static var seen: (count: Int, since: TimeInterval, hasFiles: Bool?) = (-1, 0, nil)

    /// What was cut has gone from there, so it cannot be pasted again.
    static func finishMove() {
        NSPasteboard.general.clearContents()
        setCut([])
    }

    /// Another app may have copied something since; then nothing is cut any more.
    static func check() {
        if !cut.isEmpty, NSPasteboard.general.changeCount != cutCount { setCut([]) }
    }

    private static func setCut(_ paths: Set<String>) {
        cutCount = NSPasteboard.general.changeCount
        guard paths != cut else { return }
        cut = paths
        NotificationCenter.default.post(name: cutChanged, object: nil)
    }
}
