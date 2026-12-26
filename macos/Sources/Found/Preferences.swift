import Foundation

enum ViewMode: Int {
    case icons, list, columns
}

/// Settings shared by every window, saved between launches.
enum Preferences {
    static let changed = Notification.Name("FoundPreferencesChanged")
    private static let store = UserDefaults.standard

    /// The view and order that new windows and tabs start with.
    static var viewMode: ViewMode {
        get { ViewMode(rawValue: store.object(forKey: "viewMode") as? Int ?? 1) ?? .list }
        set { store.set(newValue.rawValue, forKey: "viewMode") }
    }

    static var order: Core.Order {
        get {
            Core.Order(
                key: .init(rawValue: UInt32(store.integer(forKey: "sortKey"))) ?? .name,
                ascending: !store.bool(forKey: "sortDescending"))
        }
        set {
            store.set(Int(newValue.key.rawValue), forKey: "sortKey")
            store.set(!newValue.ascending, forKey: "sortDescending")
        }
    }

    /// Which of `Theme.all`; nil until one is picked.
    static var theme: String? {
        get { store.string(forKey: "theme") }
        set { store.set(newValue, forKey: "theme") }
    }

    static var lastFolder: String {
        get { store.string(forKey: "lastFolder") ?? NSHomeDirectory() }
        set { store.set(newValue, forKey: "lastFolder") }
    }

    static let iconSizes: ClosedRange<CGFloat> = 40...200
    static let iconSizeChanged = Notification.Name("FoundIconSizeChanged")
    static var iconSize: CGFloat {
        get { store.object(forKey: "iconSize") as? CGFloat ?? 72 }
        set {
            let size = min(max(newValue, iconSizes.lowerBound), iconSizes.upperBound)
            guard size != iconSize else { return }
            store.set(size, forKey: "iconSize")
            NotificationCenter.default.post(name: iconSizeChanged, object: nil)
        }
    }

    static var showHidden: Bool {
        get { store.bool(forKey: "showHidden") }
        set { set(newValue, "showHidden") }
    }

    /// Off by default: measuring your home folder reads all of it, which makes
    /// macOS ask for access to Photos, Contacts and so on.
    static var showFolderSizes: Bool {
        get { store.bool(forKey: "showFolderSizes") }
        set { set(newValue, "showFolderSizes") }
    }

    static var favorites: [String] {
        get {
            store.stringArray(forKey: "favorites")
                ?? ["/Applications"] + ["", "Desktop", "Documents", "Downloads", "Pictures"].map {
                    NSHomeDirectory().appending(name: $0)
                }
        }
        set { set(newValue, "favorites") }
    }

    private static func set(_ value: Any, _ key: String) {
        store.set(value, forKey: key)
        NotificationCenter.default.post(name: changed, object: nil)
    }
}
