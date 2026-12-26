import Foundation

/// Settings shared by every window, saved between launches. The ones read for
/// every row are kept in memory. How folders are shown is in `ViewSettings`.
enum Preferences {
    static let changed = Notification.Name("FoundPreferencesChanged")
    private static let store = UserDefaults.standard

    // MARK: Folders

    /// What changing the view means for a folder without settings of its own.
    enum ViewChanges: Int { case thisFolder, everywhere }

    static var viewChanges: ViewChanges {
        get { ViewChanges(rawValue: store.integer(forKey: "viewChanges")) ?? .thisFolder }
        set { set(newValue.rawValue, "viewChanges") }
    }

    /// Storage for `ViewSettings.defaults`, which is what everyone reads.
    static var viewDefaults: ViewOptions {
        get {
            var options = ViewOptions()
            if let mode = (store.object(forKey: "viewMode") as? Int).flatMap(ViewMode.init) { options.mode = mode }
            options.order = Core.Order(
                key: .init(rawValue: UInt32(store.integer(forKey: "sortKey"))) ?? .name,
                ascending: !store.bool(forKey: "sortDescending"),
                foldersFirst: !store.bool(forKey: "foldersMixed"))
            if let size = store.object(forKey: "iconSize") as? CGFloat { options.iconSize = size }
            options.showsHidden = store.bool(forKey: "showHidden")
            if let data = store.data(forKey: "listColumns"),
               let columns = try? JSONDecoder().decode([ListColumn.Setup].self, from: data) {
                options.columns = ListColumn.complete(columns)
            }
            return options
        }
        set {
            store.set(newValue.mode.rawValue, forKey: "viewMode")
            store.set(Int(newValue.order.key.rawValue), forKey: "sortKey")
            store.set(!newValue.order.ascending, forKey: "sortDescending")
            store.set(!newValue.order.foldersFirst, forKey: "foldersMixed")
            store.set(newValue.iconSize, forKey: "iconSize")
            store.set(newValue.showsHidden, forKey: "showHidden")
            store.set(try? JSONEncoder().encode(newValue.columns), forKey: "listColumns")
        }
    }

    // MARK: Look

    /// Which of `Theme.all`; nil until one is picked.
    static var theme: String? {
        get { store.string(forKey: "theme") }
        set { store.set(newValue, forKey: "theme") }
    }

    // MARK: Files

    enum RowDensity: Int { case compact = -1, standard, comfortable }

    static var rowDensity = RowDensity(rawValue: store.integer(forKey: "rowDensity")) ?? .standard {
        didSet { set(rowDensity.rawValue, "rowDensity") }
    }

    /// The theme says how high a row is, the density makes it a little less or
    /// more. A theme may be as tight as its type allows already.
    static var rowHeight: CGFloat {
        switch rowDensity {
        case .compact: min(Style.rowHeight, max(Style.rowHeight - 4, Style.look.lowestRow))
        case .standard: Style.rowHeight
        case .comfortable: Style.rowHeight + 8
        }
    }

    enum DateStyle: Int, CaseIterable { case relative, short, long, sortable }

    static var dateStyle = DateStyle(rawValue: store.integer(forKey: "dateStyle")) ?? .relative {
        didSet { set(dateStyle.rawValue, "dateStyle") }
    }

    static var showsExtensions = !store.bool(forKey: "hideExtensions") {
        didSet { set(!showsExtensions, "hideExtensions") }
    }

    /// Off by default: measuring your home folder reads all of it, which makes
    /// macOS ask for access to Photos, Contacts and so on.
    static var showFolderSizes = store.bool(forKey: "showFolderSizes") {
        didSet { set(showFolderSizes, "showFolderSizes") }
    }

    // MARK: Windows

    /// Reduce Motion in System Settings is respected either way.
    static var animates = !store.bool(forKey: "animationsOff") {
        didSet { set(!animates, "animationsOff") }
    }

    static var lastFolder: String {
        get { store.string(forKey: "lastFolder") ?? NSHomeDirectory() }
        set { store.set(newValue, forKey: "lastFolder") }
    }

    /// Where new windows start; nil means where you last were.
    static var newWindowFolder: String? {
        get { store.string(forKey: "newWindowFolder") }
        set { set(newValue, "newWindowFolder") }
    }

    /// Whether new tabs start like new windows instead of in the folder on show.
    static var newTabsStartOver: Bool {
        get { store.bool(forKey: "newTabsStartOver") }
        set { set(newValue, "newTabsStartOver") }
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

    private static func set(_ value: Any?, _ key: String) {
        store.set(value, forKey: key)
        NotificationCenter.default.post(name: changed, object: nil)
    }
}
