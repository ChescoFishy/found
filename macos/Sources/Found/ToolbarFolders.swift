import AppKit

/// The folders behind the toolbar's "Folder Shortcut" buttons, the same in
/// every window and saved between launches.
enum ToolbarFolders {
    static let changed = Notification.Name("FoundToolbarFoldersChanged")
    static let ids: [NSToolbarItem.Identifier] = [.init("folder1"), .init("folder2")]
    private static let key = "toolbarFolders"

    private static var paths: [String: String] {
        get { UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:] }
        set {
            UserDefaults.standard.set(newValue, forKey: key)
            NotificationCenter.default.post(name: changed, object: nil)
        }
    }

    static func path(for id: NSToolbarItem.Identifier) -> String? { paths[id.rawValue] }
    static var all: [String] { Array(paths.values) }
    static func follow(_ old: String, to new: String) {
        if all.contains(old) { paths = paths.mapValues { $0 == old ? new : $0 } }
    }
    static func set(_ path: String?, for id: NSToolbarItem.Identifier) { paths[id.rawValue] = path }

    /// Folders macOS makes have a symbol of their own. Any other shows the first
    /// letter of its name, so two shortcuts can be told apart without labels.
    static func symbol(for path: String) -> String {
        let home = NSHomeDirectory()
        switch path {
        case home: return "house"
        case "/Applications": return "square.grid.2x2"
        case home + "/Desktop": return "menubar.dock.rectangle"
        case home + "/Documents": return "doc"
        case home + "/Downloads": return "arrow.down.circle"
        case home + "/Pictures": return "photo"
        case home + "/Movies": return "film"
        case home + "/Music": return "music.note"
        default: break
        }
        let letter = path.fileName.first { $0.isLetter || $0.isNumber }
            .map { String($0).folding(options: [.diacriticInsensitive, .caseInsensitive], locale: nil) }
        let symbol = "\(letter ?? "").square"
        return NSImage(systemSymbolName: symbol, accessibilityDescription: nil) == nil ? "folder" : symbol
    }
}
