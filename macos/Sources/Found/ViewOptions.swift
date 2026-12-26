import Foundation

enum ViewMode: Int, Codable {
    case icons, list, columns
}

/// Everything about how a folder is shown that can differ between folders.
struct ViewOptions: Equatable {
    var mode = ViewMode.list
    var order = Core.Order()
    var iconSize: CGFloat = 72
    var showsHidden = false
    var columns = ListColumn.standard

    static let iconSizes: ClosedRange<CGFloat> = 40...200

    /// What decides which entries a listing has, and in which order.
    struct Listing: Equatable {
        var order: Core.Order
        var showsHidden: Bool
    }
    var listing: Listing { Listing(order: order, showsHidden: showsHidden) }

    /// Only what one folder does differently. Everything else keeps following
    /// the global settings, also when those change later.
    struct Changes: Codable, Equatable {
        private var mode: ViewMode?
        private var sortKey: UInt32?
        private var ascending: Bool?
        private var foldersFirst: Bool?
        private var iconSize: CGFloat?
        private var showsHidden: Bool?
        private var columns: [ListColumn.Setup]?

        init() {}

        init(from base: ViewOptions, to options: ViewOptions) {
            if options.mode != base.mode { mode = options.mode }
            // A direction means nothing without what is being ordered.
            if options.order.key != base.order.key || options.order.ascending != base.order.ascending {
                sortKey = options.order.key.rawValue
                ascending = options.order.ascending
            }
            if options.order.foldersFirst != base.order.foldersFirst { foldersFirst = options.order.foldersFirst }
            if options.iconSize != base.iconSize { iconSize = options.iconSize }
            if options.showsHidden != base.showsHidden { showsHidden = options.showsHidden }
            if options.columns != base.columns { columns = options.columns }
        }

        var isEmpty: Bool { self == Changes() }
        var hasHidden: Bool { showsHidden != nil }

        func apply(to options: inout ViewOptions) {
            if let mode { options.mode = mode }
            if let key = sortKey.flatMap(Core.Order.Key.init), let ascending {
                options.order.key = key
                options.order.ascending = ascending
            }
            if let foldersFirst { options.order.foldersFirst = foldersFirst }
            if let iconSize { options.iconSize = iconSize }
            if let showsHidden { options.showsHidden = showsHidden }
            if let columns { options.columns = ListColumn.complete(columns) }
        }
    }
}
