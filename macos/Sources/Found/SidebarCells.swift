import AppKit

/// A name in the sidebar, which can be typed over in place.
final class SidebarLabel: NSTextField {
    convenience init() {
        self.init(labelWithString: "")
        lineBreakMode = .byTruncatingTail
        cell?.usesSingleLineMode = true
        allowsExpansionToolTips = true
        translatesAutoresizingMaskIntoConstraints = false
    }

    /// Calls `finish` with what was typed, or nil if it was cancelled.
    func edit(finish: @escaping (String?) -> Void) {
        guard let row = superview, let window else { return finish(nil) }
        // A field of its own on top: the outline styles this one, and would not
        // do so again after it had been turned into something to type in.
        let field = SidebarNameEditor(stringValue)
        field.font = font
        let height = field.intrinsicContentSize.height
        field.frame = NSRect(
            x: frame.minX - 2, y: frame.midY - height / 2, width: max(row.bounds.maxX - frame.minX, 60), height: height)
        row.addSubview(field)
        isHidden = true
        field.begin(in: window) { [weak self] typed in
            self?.isHidden = false
            finish(typed)
        }
    }

    /// The outline offers its menu only to the mouse; this is for VoiceOver.
    override func accessibilityPerformShowMenu() -> Bool {
        var view = superview
        while let next = view, !(next is SidebarOutlineView) { view = next.superview }
        return (view as? SidebarOutlineView)?.showMenu(at: self) ?? super.accessibilityPerformShowMenu()
    }
}

/// The field a name is typed in, there for as long as that takes.
private final class SidebarNameEditor: NSTextField, NSTextFieldDelegate {
    private var finish: ((String?) -> Void)?
    private weak var previousResponder: NSResponder?

    convenience init(_ name: String) {
        self.init(string: name)
        isBezeled = false
        focusRingType = .exterior
        drawsBackground = true
        backgroundColor = .textBackgroundColor
        cell?.usesSingleLineMode = true
        cell?.isScrollable = true
        delegate = self
    }

    func begin(in window: NSWindow, finish: @escaping (String?) -> Void) {
        self.finish = finish
        // Typing starts from a menu while the files have the focus: they get it back.
        previousResponder = window.firstResponder is NSText ? nil : window.firstResponder
        window.makeFirstResponder(self)
        currentEditor()?.selectAll(nil)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
        guard selector == #selector(cancelOperation(_:)) else { return false }
        end(nil)
        return true
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        end(stringValue)
    }

    private func end(_ typed: String?) {
        guard let finish else { return }
        self.finish = nil
        let window = window
        // Return ends the typing; a click somewhere else already chose the next focus.
        let hadFocus = currentEditor() != nil
        abortEditing()
        removeFromSuperview()
        if hadFocus, let previousResponder { window?.makeFirstResponder(previousResponder) }
        finish(typed)
    }
}

/// A row of the sidebar: a title, or a symbol and a name.
final class SidebarCell: NSTableCellView, InkFollower {
    let label = SidebarLabel()
    private var symbolWidth: NSLayoutConstraint?
    private var color: NSColor? { didSet { tint() } }
    override var backgroundStyle: NSView.BackgroundStyle { didSet { tint() } }
    /// Told by the row of a theme; the system's rows use `backgroundStyle`.
    var isChosen = false { didSet { if isChosen != oldValue { tint() } } }
    private let isTitle: Bool
    private var trailing: NSLayoutConstraint!
    /// Only disks that can be taken out have one.
    private var ejectButton: NSButton?
    var onEject: (() -> Void)?

    init(_ identifier: NSUserInterfaceItemIdentifier, withSymbol: Bool) {
        isTitle = !withSymbol
        super.init(frame: .zero)
        self.identifier = identifier
        addSubview(label)
        // The system sets the type of what it knows about; a theme brings its own.
        if Style.look.isSystem { textField = label } else { label.font = Style.look.sidebarHeaderFont }
        var leading = leadingAnchor
        if withSymbol {
            let icon = Style.look.isSystem ? NSImageView() : PlainImageView()
            icon.translatesAutoresizingMaskIntoConstraints = false
            // The name says it all; VoiceOver need not read the drawing too.
            icon.cell?.setAccessibilityElement(false)
            addSubview(icon)
            imageView = icon
            let width = icon.widthAnchor.constraint(equalToConstant: 20)
            symbolWidth = width
            NSLayoutConstraint.activate([
                icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
                icon.centerYAnchor.constraint(equalTo: centerYAnchor),
                width,
            ])
            leading = icon.trailingAnchor
        }
        trailing = label.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -2)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leading, constant: withSymbol ? 6 : 2),
            trailing,
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        tint()
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ place: SidebarPlace, size: Style.SidebarSize) {
        label.stringValue = place.name
        let look = Style.look
        symbolWidth?.constant = size.symbolWidth
        if look.isSystem {
            label.font = size.font
            imageView?.symbolConfiguration = size.symbol
            imageView?.image = SidebarCell.image(of: place)
        } else {
            label.font = look.sidebarFont(size)
            imageView?.image = look.placeImage(place.symbol, size, place.color?.color)
        }
        showEject(place.isEjectable)
        color = place.color?.color
        toolTip = place.path
    }

    private func showEject(_ isEjectable: Bool) {
        ejectButton?.isHidden = !isEjectable
        trailing.constant = isEjectable ? -24 : -2
        guard isEjectable, ejectButton == nil else { return }
        let image = NSImage(systemSymbolName: "eject.fill", accessibilityDescription: L("Eject"))?
            .withSymbolConfiguration(.init(pointSize: 10, weight: .medium))
        let button = NSButton(image: image ?? NSImage(), target: self, action: #selector(eject))
        button.isBordered = false
        button.refusesFirstResponder = true
        button.toolTip = L("Eject")
        button.translatesAutoresizingMaskIntoConstraints = false
        addSubview(button)
        NSLayoutConstraint.activate([
            button.trailingAnchor.constraint(equalTo: trailingAnchor),
            button.centerYAnchor.constraint(equalTo: centerYAnchor),
            button.widthAnchor.constraint(equalToConstant: 22),
            button.heightAnchor.constraint(equalTo: heightAnchor),
        ])
        ejectButton = button
    }

    @objc private func eject() { onEject?() }

    /// On the strong selection color a symbol is white like the text beside it.
    /// In a theme, a color someone picked wins over the theme's, a little nearer
    /// to the ink where it could not be seen otherwise.
    private func tint() {
        let look = Style.look
        guard !look.isSystem else {
            imageView?.contentTintColor = backgroundStyle == .emphasized ? nil : color
            ejectButton?.contentTintColor = backgroundStyle == .emphasized ? .alternateSelectedControlTextColor : .secondaryLabelColor
            return
        }
        let ink = isChosen ? look.sidebarSelectionInk : isTitle ? look.sidebarInkSoft : look.sidebarInk
        label.textColor = ink
        ejectButton?.contentTintColor = isChosen ? ink : look.sidebarInkSoft
        let surface = isChosen ? look.sidebarSelection : look.sidebar ?? look.window
        imageView?.contentTintColor = color.map { look.legible($0, on: surface, toward: ink, ratio: 2.5) }
            ?? (isChosen ? ink : look.sidebarIcon)
    }

    static func image(of place: SidebarPlace) -> NSImage? {
        // A symbol picked on a newer macOS may not exist here.
        NSImage(systemSymbolName: place.symbol, accessibilityDescription: nil)
            ?? NSImage(systemSymbolName: "folder", accessibilityDescription: nil)
    }
}

/// A picture in exactly its tint: the sidebar's material would blend it away.
private final class PlainImageView: NSImageView {
    override var allowsVibrancy: Bool { false }
}

/// The sidebar's outline, which tells when the pointer or the keyboard leaves it.
final class SidebarOutlineView: NSOutlineView {
    var onLeave: (() -> Void)?

    /// Whether someone is pointing at the rows or going through them with the keyboard.
    var isInUse: Bool {
        guard let window, window.isVisible, window.occlusionState.contains(.visible) else { return false }
        if window.isKeyWindow, window.firstResponder === self { return true }
        guard let area = enclosingScrollView else { return false }
        return area.bounds.contains(area.convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    /// Open the menu of the row that `cell` is in, as a right click there would.
    func showMenu(at cell: NSView) -> Bool {
        guard let window, let event = NSEvent.mouseEvent(
            with: .rightMouseDown, location: cell.convert(NSPoint(x: 4, y: cell.bounds.midY), to: nil), modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber, context: nil,
            eventNumber: 0, clickCount: 1, pressure: 1) else { return false }
        // After the answer: a menu keeps the app busy until it closes.
        DispatchQueue.main.async { self.rightMouseDown(with: event) }
        return true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        guard !trackingAreas.contains(where: { $0.owner === self && $0.userInfo?["leave"] != nil }) else { return }
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self,
            userInfo: ["leave": true]))
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        onLeave?()
    }

    override func resignFirstResponder() -> Bool {
        let resigns = super.resignFirstResponder()
        // The next responder is known only once this one is done.
        if resigns { DispatchQueue.main.async { [weak self] in self?.onLeave?() } }
        return resigns
    }
}
