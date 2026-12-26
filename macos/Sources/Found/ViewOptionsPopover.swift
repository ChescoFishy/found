import AppKit

/// In the bar of a pane: opens the view options of its folder, and stands out
/// when the folder doesn't look like all others.
final class ViewOptionsButton: NSButton {
    private var popover: NSPopover?

    init() {
        super.init(frame: .zero)
        image = NSImage(systemSymbolName: "slider.horizontal.3", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .medium))
        isBordered = false
        setButtonType(.momentaryChange)
        setAccessibilityLabel(L("View options"))
        action = #selector(PaneController.showViewOptions)
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
        showSource()
    }

    required init?(coder: NSCoder) { fatalError() }

    var source = ViewSettings.Source.global { didSet { if source != oldValue { showSource() } } }

    /// The colors of the theme on show.
    func dress() { contentTintColor = source == .global ? Style.look.inkSoft : Style.look.accent }

    private func showSource() {
        dress()
        let words = ViewOptionsController.words(for: source)
        toolTip = L("View options") + "\n" + words
        setAccessibilityValue(words)
    }

    /// Open for this folder, or close if that is what was open.
    func showOptions(of folder: String) {
        if let popover, popover.isShown { return popover.performClose(nil) }
        let popover = NSPopover()
        popover.behavior = .transient
        popover.animates = !Motion.isReduced
        popover.contentViewController = ViewOptionsController(folder: folder)
        popover.show(relativeTo: bounds, of: self, preferredEdge: .minY)
        self.popover = popover
    }

    /// The pane went somewhere else.
    func closeOptions() {
        popover?.close()
        popover = nil
    }
}

/// How one folder is shown. Whatever is changed here holds for this folder,
/// also when changing the view elsewhere means all folders.
private final class ViewOptionsController: NSViewController {
    private let folder: String
    private let form = SettingsForm()
    private let detail = NSTextField(labelWithString: "")
    private lazy var asDefault = NSButton(
        title: L("Use as Default for All Folders"), target: self, action: #selector(useAsDefault))
    private lazy var asGlobal = NSButton(
        title: L("Back to Global Settings"), target: self, action: #selector(backToGlobal))

    static func words(for source: ViewSettings.Source) -> String {
        switch source {
        case .global: L("Follows the global settings")
        case .own: L("Has its own settings")
        case .enclosing(let folder): L("Follows the settings of “%@”", FileItem.shown(folder.fileName))
        }
    }

    init(folder: String) {
        self.folder = folder
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        let settings = ViewSettings.shared, folder = folder
        let title = NSTextField(labelWithString: FileItem.shown(folder.fileName))
        title.font = .systemFont(ofSize: NSFont.systemFontSize, weight: .semibold)
        title.lineBreakMode = .byTruncatingMiddle
        title.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        detail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        detail.textColor = .secondaryLabelColor
        detail.lineBreakMode = .byTruncatingMiddle
        detail.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        form.viewOptions(get: { settings.options(for: folder) }, set: { settings.set(folder, $0) })
        form.gap()
        form.checkbox(
            L("Also apply to folders inside"),
            get: { settings.appliesInside(folder) }, set: { settings.setAppliesInside($0, folder) })
        form.status("", {
            let count = settings.exceptions(inside: folder).count
            guard settings.appliesInside(folder), count > 0 else { return nil }
            return count == 1 ? L("1 folder inside keeps its own") : L("%d folders inside keep their own", count)
        }, button: L("Replace")) { settings.forgetExceptions(inside: folder) }

        let heading = NSStackView(views: [title, detail])
        heading.orientation = .vertical
        heading.alignment = .leading
        heading.spacing = 1
        let buttons = NSStackView(views: [asDefault, asGlobal])
        buttons.orientation = .vertical
        buttons.spacing = 6
        for button in [asDefault, asGlobal] {
            button.widthAnchor.constraint(equalTo: buttons.widthAnchor).isActive = true
        }
        let stack = NSStackView(views: [heading, form, buttons])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 14
        stack.edgeInsets = NSEdgeInsets(top: 14, left: 18, bottom: 16, right: 18)
        buttons.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -36).isActive = true
        form.widthAnchor.constraint(lessThanOrEqualTo: stack.widthAnchor, constant: -36).isActive = true
        view = stack
        form.onRefresh = { [weak self] in self?.showState() }
        showState()
    }

    private func showState() {
        let source = ViewSettings.shared.source(of: folder)
        detail.stringValue = ViewOptionsController.words(for: source)
        asGlobal.isEnabled = source != .global
        asDefault.isEnabled = ViewSettings.shared.options(for: folder) != ViewSettings.shared.defaults
        preferredContentSize = view.fittingSize
    }

    @objc private func useAsDefault() { ViewSettings.shared.useAsDefault(folder) }
    @objc private func backToGlobal() { ViewSettings.shared.backToGlobal(folder) }
}
