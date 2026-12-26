import AppKit

/// One page of the Settings window. A new page is one more entry in `all`, and
/// a new option is one more line in a page.
struct SettingsPage {
    let title: String
    let symbol: String
    let build: (SettingsForm) -> Void

    static var all: [SettingsPage] {
        [
            SettingsPage(title: L("General"), symbol: "gearshape", build: general),
            SettingsPage(title: L("Views"), symbol: "square.grid.2x2", build: views),
            SettingsPage(title: L("Files"), symbol: "doc", build: files),
            SettingsPage(title: L("Sidebar"), symbol: "sidebar.leading", build: sidebar),
            SettingsPage(title: L("Themes"), symbol: "paintpalette", build: { $0.wide(ThemePicker()) }),
        ]
    }

    private static func general(_ form: SettingsForm) {
        form.popUp(
            L("New windows open:"), startFolders,
            get: { Preferences.newWindowFolder }, set: { $0 == other ? chooseStartFolder() : (Preferences.newWindowFolder = $0) })
        form.popUp(
            L("New tabs open:"), { [(L("The folder on show"), false), (L("The same as new windows"), true)] },
            get: { Preferences.newTabsStartOver }, set: { Preferences.newTabsStartOver = $0 })
        form.checkbox(
            L("Reopen windows and tabs from last time"), label: L("At launch:"),
            get: { Preferences.restoresTabs }, set: { Preferences.restoresTabs = $0 })
        form.checkbox(
            L("Always show the tab bar"), label: L("Tabs:"),
            get: { Preferences.alwaysShowsTabBar }, set: { Preferences.alwaysShowsTabBar = $0 })
        form.gap()

        let settings = ViewSettings.shared
        form.popUp(
            L("When you change the view:"),
            { [(L("Remember it for that folder"), Preferences.ViewChanges.thisFolder), (L("Change it in all folders"), .everywhere)] },
            get: { Preferences.viewChanges }, set: { Preferences.viewChanges = $0 })
        form.note(L("Folders with their own settings always keep them. Press ⌘J in a folder to see and change them."))
        form.status("", {
            switch settings.folderCount {
            case 0: nil
            case 1: L("1 folder has its own settings")
            default: L("%d folders have their own settings", settings.folderCount)
            }
        }, button: L("Forget All")) { settings.forgetAllFolders() }
        form.gap()

        form.checkbox(
            L("Animate changes"), label: L("Motion:"),
            get: { Preferences.animates }, set: { Preferences.animates = $0 })
        form.status(L("Toolbar:"), { L("Buttons, order and labels") }, button: L("Customize…"), action: ToolbarController.customize)
    }

    private static func views(_ form: SettingsForm) {
        let settings = ViewSettings.shared
        form.viewOptions(get: { settings.defaults }, set: { settings.setDefaults($0) })
        form.gap()
        form.note(L("For all folders without their own settings."))
    }

    private static func files(_ form: SettingsForm) {
        form.popUp(
            L("Row height:"),
            { [(L("Compact"), Preferences.RowDensity.compact), (L("Standard"), .standard), (L("Comfortable"), .comfortable)] },
            get: { Preferences.rowDensity }, set: { Preferences.rowDensity = $0 })
        form.popUp(
            L("Dates:"), { Preferences.DateStyle.allCases.map { (Format.date(Date(), as: $0), $0) } },
            get: { Preferences.dateStyle }, set: { Preferences.dateStyle = $0 })
        form.gap()
        form.checkbox(
            L("Show name extensions"), label: L("Names:"),
            get: { Preferences.showsExtensions }, set: { Preferences.showsExtensions = $0 })
        form.checkbox(
            L("Show folder sizes"), label: L("Sizes:"),
            get: { Preferences.showFolderSizes }, set: { Preferences.showFolderSizes = $0 })
        form.note(L("Adding up a folder reads everything in it. macOS may ask for access to some of your folders."))
    }

    private static func sidebar(_ form: SettingsForm) {
        let store = SidebarStore.shared
        form.popUp(
            L("Icon size:"), { Style.SidebarSize.allCases.map { ($0.title, $0) } },
            get: { store.layout.iconSize }, set: { size in store.edit(L("Icon Size")) { $0.iconSize = size } })
        form.popUp(
            L("Most Used") + ":", { SidebarLayout.mostUsedCounts.map { (L("%d folders", $0), $0) } },
            get: { store.layout.mostUsedCount }, set: { count in store.edit(L("Number of Folders")) { $0.mostUsedCount = count } })
        form.gap()
        form.button(L("Edit Sidebar…"), label: L("Sections and folders:")) { SidebarEditor.show(on: $0) }
        form.note(L("You can also right-click anything in the sidebar, or drag it to another place."))
    }

    // MARK: Where windows start

    /// Stands for "ask me", which no path can be.
    private static let other = ""

    private static func startFolders() -> [(title: String, value: String?)] {
        let home = NSHomeDirectory()
        var folders: [(title: String, value: String?)] = [
            (L("The last folder used"), nil), (L("Home"), home), (L("Desktop"), home + "/Desktop"),
            (L("Documents"), home + "/Documents"), (L("Downloads"), home + "/Downloads"),
        ]
        if let chosen = Preferences.newWindowFolder, !folders.contains(where: { $0.value == chosen }) {
            folders.append((FileItem.shown(chosen.fileName), chosen))
        }
        return folders + [(L("Other…"), other)]
    }

    private static func chooseStartFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.prompt = L("Choose")
        let isChosen = panel.runModal() == .OK
        // Also when nothing was chosen: the menu must stop saying "Other…".
        let current = Preferences.newWindowFolder
        Preferences.newWindowFolder = isChosen ? panel.url?.path ?? current : current
    }
}
