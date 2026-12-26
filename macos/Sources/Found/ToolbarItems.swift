import AppKit

/// Toolbar items that find out by themselves whether they can be used now.
/// Those in the customization sheet have no controller and always look usable.

final class ToolbarCommandItem: NSToolbarItem {
    private let command: ToolbarCommand
    private weak var controller: ToolbarController?
    private var isOn = false

    init(_ command: ToolbarCommand, controller: ToolbarController?) {
        self.command = command
        self.controller = controller
        super.init(itemIdentifier: command.id)
        label = command.label
        paletteLabel = command.fullName
        toolTip = command.fullName
        isBordered = true
        showSymbol()
        target = controller
        action = #selector(ToolbarController.runCommand(_:))
        // Stands in for the button in the overflow menu and in text-only mode.
        let form = NSMenuItem(title: command.label, action: action, keyEquivalent: "")
        form.target = controller
        form.identifier = .init(command.id.rawValue)
        menuFormRepresentation = form
    }

    override func validate() {
        guard let state = controller?.state(of: command) else { return }
        // Setting the same value again would still redraw the button.
        if isEnabled != state.isEnabled { isEnabled = state.isEnabled }
        if isOn != state.isOn {
            isOn = state.isOn
            showSymbol()
        }
    }

    private func showSymbol() {
        image = NSImage(
            systemSymbolName: isOn ? command.symbolWhenOn ?? command.symbol : command.symbol,
            accessibilityDescription: command.fullName)
    }
}

final class ToolbarMenuItem: NSMenuToolbarItem {
    private let kind: ToolbarMenu
    private weak var controller: ToolbarController?

    init(_ kind: ToolbarMenu, controller: ToolbarController?) {
        self.kind = kind
        self.controller = controller
        super.init(itemIdentifier: kind.id)
        label = kind.label
        paletteLabel = kind.label
        toolTip = kind.label
        isBordered = true
        image = NSImage(systemSymbolName: kind.symbol, accessibilityDescription: kind.label)
        menu = NSMenu(title: kind.label)
        menu.identifier = .init(kind.id.rawValue)
        menu.delegate = controller
    }

    override func validate() {
        guard let pane = controller?.host?.activePane else { return }
        let isUseful = kind.isUseful(pane)
        if isEnabled != isUseful { isEnabled = isUseful }
    }
}

/// Goes to a folder of the user's choice; its menu changes which one.
final class ToolbarFolderItem: NSMenuToolbarItem {
    init(_ id: NSToolbarItem.Identifier, controller: ToolbarController?) {
        super.init(itemIdentifier: id)
        paletteLabel = L("Folder Shortcut")
        isBordered = true
        target = controller
        action = #selector(ToolbarController.openFolderShortcut(_:))
        menu = NSMenu()
        menu.identifier = .init(id.rawValue)
        menu.delegate = controller
        showFolder()
    }

    func showFolder() {
        let path = ToolbarFolders.path(for: itemIdentifier)
        label = path.map(SidebarController.quickName) ?? L("Choose Folder")
        toolTip = path.map { ($0 as NSString).abbreviatingWithTildeInPath } ?? L("Choose a folder for this button")
        image = NSImage(
            systemSymbolName: path.map(ToolbarFolders.symbol) ?? "folder.badge.questionmark",
            accessibilityDescription: label)
        menu.title = label
    }

    private weak var button: NSSegmentedControl?

    /// Always of use: without a folder it asks for one.
    override func validate() { nameArrow() }

    /// The arrow that opens the menu comes without a name for VoiceOver. AppKit
    /// draws both halves in one control, which only its target tells apart.
    private func nameArrow() {
        guard button == nil, let controller = target as? ToolbarController else { return }
        func find(in view: NSView) -> NSSegmentedControl? {
            if let control = view as? NSSegmentedControl { return control.target === self ? control : nil }
            return view.subviews.lazy.compactMap(find).first
        }
        guard let control = controller.host?.window?.contentView?.superview.flatMap(find), control.segmentCount == 2 else { return }
        button = control
        control.setToolTip(L("Options for This Folder"), forSegment: 1)
    }
}

final class ToolbarShareItem: NSSharingServicePickerToolbarItem {
    static let id = NSToolbarItem.Identifier("share")
    private weak var controller: ToolbarController?

    init(controller: ToolbarController?) {
        self.controller = controller
        super.init(itemIdentifier: ToolbarShareItem.id)
        label = L("Share")
        paletteLabel = L("Share")
        toolTip = L("Share")
        delegate = controller
    }

    override func validate() {
        guard let pane = controller?.host?.activePane else { return }
        let canShare = pane.selectionCount > 0
        if isEnabled != canShare { isEnabled = canShare }
    }
}
