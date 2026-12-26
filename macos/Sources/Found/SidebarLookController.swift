import AppKit

/// A popover to give a place in the sidebar another symbol and color. Every
/// click shows at once in the sidebar behind it.
final class SidebarLookController: NSViewController, NSTextFieldDelegate {
    private static let columns = 9
    private static let symbols = [
        "folder", "house", "star", "heart", "bookmark", "pin", "flag", "tag", "bolt",
        "briefcase", "building.2", "graduationcap", "book", "books.vertical", "newspaper", "doc", "doc.text", "note.text",
        "tray", "archivebox", "shippingbox", "cart", "creditcard", "dollarsign.circle", "chart.bar", "chart.pie", "calendar",
        "clock", "envelope", "bubble.left", "phone", "person", "person.2", "globe", "network", "server.rack",
        "photo", "camera", "film", "play.rectangle", "music.note", "mic", "headphones", "gamecontroller", "paintbrush",
        "paintpalette", "pencil", "scissors", "hammer", "wrench.and.screwdriver", "gearshape", "terminal", "curlybraces", "cpu",
        "desktopcomputer", "laptopcomputer", "externaldrive", "internaldrive", "icloud", "arrow.down.circle", "lock", "key", "trash",
        "airplane", "car", "map", "leaf", "pawprint", "cup.and.saucer", "gift", "lightbulb", "sparkles",
    ]

    private let path: String
    private var colorButtons: [NSButton] = []
    private var symbolButtons: [NSButton] = []
    private let nameField = NSTextField()

    static func show(for path: String, at rect: NSRect, of view: NSView) -> NSPopover {
        let popover = NSPopover()
        popover.behavior = .transient
        popover.contentViewController = SidebarLookController(path: path)
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxX)
        return popover
    }

    private init(path: String) {
        self.path = path
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        colorButtons = [colorButton(.controlAccentColor, L("Accent Color"))]
            + FinderTagColor.allCases.map { colorButton($0.color, $0.title, tag: $0.rawValue) }
        symbolButtons = SidebarLookController.symbols.enumerated().map { index, name in
            symbolButton(name, tag: index)
        }

        let colors = NSStackView(views: colorButtons)
        colors.spacing = 6
        let grid = NSGridView(views: stride(from: 0, to: symbolButtons.count, by: SidebarLookController.columns).map {
            Array(symbolButtons[$0..<min($0 + SidebarLookController.columns, symbolButtons.count)])
        })
        grid.rowSpacing = 4
        grid.columnSpacing = 4

        nameField.placeholderString = L("SF Symbol name")
        nameField.setAccessibilityLabel(L("SF Symbol name"))
        nameField.delegate = self
        let original = NSButton(title: L("Use Original"), target: self, action: #selector(useOriginal))
        let bottom = NSStackView(views: [nameField, original])

        let stack = NSStackView(views: [colors, grid, bottom])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        view = NSView()
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: view.topAnchor, constant: 14),
            stack.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -14),
            stack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 14),
            stack.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -14),
            bottom.widthAnchor.constraint(equalTo: grid.widthAnchor),
        ])
        showChoice()
    }

    /// Picking comes first, typing the name of a symbol is the exception.
    override func viewDidAppear() { view.window?.makeFirstResponder(nil) }

    private func colorButton(_ color: NSColor, _ name: String, tag: Int = 0) -> NSButton {
        let size = NSImage.SymbolConfiguration(pointSize: 17, weight: .regular)
        let image = { NSImage(systemSymbolName: $0, accessibilityDescription: name)?.withSymbolConfiguration(size) }
        let button = NSButton(image: image("circle.fill")!, target: self, action: #selector(pickColor))
        button.setButtonType(.toggle)
        button.alternateImage = image("checkmark.circle.fill")
        button.isBordered = false
        button.contentTintColor = color
        button.tag = tag
        button.toolTip = name
        button.setAccessibilityLabel(name)
        return button
    }

    private func symbolButton(_ name: String, tag: Int) -> NSButton {
        let image = NSImage(systemSymbolName: name, accessibilityDescription: nil) ?? NSImage()
        let button = NSButton(image: image, target: self, action: #selector(pickSymbol))
        button.setButtonType(.pushOnPushOff)
        button.bezelStyle = .accessoryBarAction
        button.showsBorderOnlyWhileMouseInside = true
        button.tag = tag
        button.widthAnchor.constraint(equalToConstant: 28).isActive = true
        button.heightAnchor.constraint(equalToConstant: 26).isActive = true
        return button
    }

    private func showChoice() {
        let item = SidebarStore.shared.layout.item(path)
        let symbol = SidebarStore.shared.symbol(at: path)
        for button in colorButtons { button.state = button.tag == item?.color ?? 0 ? .on : .off }
        for button in symbolButtons { mark(button, SidebarLookController.symbols[button.tag] == symbol) }
        nameField.stringValue = SidebarLookController.symbols.contains(symbol) ? "" : symbol
    }

    private func mark(_ button: NSButton, _ isChosen: Bool) {
        button.state = isChosen ? .on : .off
        // The border doubles as the mark of what is chosen.
        button.showsBorderOnlyWhileMouseInside = !isChosen
    }

    private func change(_ change: (inout SidebarLayout.Item) -> Void) {
        SidebarStore.shared.edit(L("Icon and Color")) { $0.change(path, change) }
        showChoice()
    }

    @objc private func pickColor(_ sender: NSButton) { change { $0.color = sender.tag == 0 ? nil : sender.tag } }
    @objc private func pickSymbol(_ sender: NSButton) { change { $0.symbol = SidebarLookController.symbols[sender.tag] } }
    @objc private func useOriginal(_ sender: Any?) {
        change {
            $0.symbol = nil
            $0.color = nil
        }
    }

    /// Shows a symbol as soon as what was typed is the name of one.
    func controlTextDidChange(_ notification: Notification) {
        let name = nameField.stringValue.trimmingCharacters(in: .whitespaces).lowercased()
        guard NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil else { return }
        SidebarStore.shared.edit(L("Icon and Color")) { $0.change(path) { $0.symbol = name } }
        for button in symbolButtons { mark(button, SidebarLookController.symbols[button.tag] == name) }
    }
}
