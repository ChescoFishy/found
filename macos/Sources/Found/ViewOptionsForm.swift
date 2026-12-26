import AppKit

extension SettingsForm {
    /// Everything that can differ between folders, for all of them or for one.
    func viewOptions(get: @escaping () -> ViewOptions, set: @escaping ((inout ViewOptions) -> Void) -> Void) {
        symbols(L("View:"), [
            (L("as Icons"), "square.grid.2x2", ViewMode.icons),
            (L("as List"), "list.bullet", .list),
            (L("as Columns"), "rectangle.split.3x1", .columns),
        ], get: { get().mode }, set: { mode in set { $0.mode = mode } })
        gap()

        popUp(L("Sort by:"), { [
            (L("Name"), Core.Order.Key.name), (L("Kind"), .kind), (L("Date Modified"), .modified),
            (L("Date Created"), .created), (L("Size"), .size),
        ] }, get: { get().order.key }, set: { key in set { $0.order.key = key } })
        popUp("", { SettingsForm.directions(of: get().order.key) },
              get: { get().order.ascending }, set: { ascending in set { $0.order.ascending = ascending } })
        checkbox(L("Folders first"), get: { get().order.foldersFirst }, set: { first in set { $0.order.foldersFirst = first } })
        checkbox(L("Show hidden files"), get: { get().showsHidden }, set: { shows in set { $0.showsHidden = shows } })
        gap()

        slider(L("Icon size:"), ViewOptions.iconSizes, get: { get().iconSize }, set: { size in set { $0.iconSize = size } })
        for column in ListColumn.optional {
            checkbox(
                column.title, label: column == ListColumn.optional[0] ? L("List columns:") : "",
                get: { get().columns.isOn(column) },
                set: { isOn in set { if $0.columns.isOn(column) != isOn { $0.columns.toggle(column) } } })
        }
    }

    /// "Ascending" takes a moment to think about; what comes first does not.
    private static func directions(of key: Core.Order.Key) -> [(title: String, value: Bool)] {
        switch key {
        case .name, .kind: [(L("A to Z"), true), (L("Z to A"), false)]
        case .modified, .created: [(L("Newest first"), false), (L("Oldest first"), true)]
        case .size: [(L("Largest first"), false), (L("Smallest first"), true)]
        }
    }
}
