import AppKit

/// Compact strip where gathered files sit until copied or moved together into
/// the current folder. Automatically hidden when empty, and builds its controls
/// lazily on first open so empty panes pay no button/layout startup cost.
final class ShelfBar: NSView {
    var onCopyHere: (() -> Void)?
    var onMoveHere: (() -> Void)?
    var onClear: (() -> Void)?

    private var countLabel: NSTextField?
    private var chipsStack: NSStackView?
    private var row: NSStackView?
    private let topLine = NSBox()
    private var heightConstraint: NSLayoutConstraint!
    private var isOpen = false
    private var isTarget = false { didSet { if isTarget != oldValue { needsDisplay = true } } }
    private var chips: [String: ShelfChip] = [:]

    /// Off in a pane that is not where "here" is.
    var isWanted = true { didSet { if isWanted != oldValue { refresh() } } }
    /// Where files that join the shelf fly to.
    var landing: NSView { chipsStack?.arrangedSubviews.last ?? self }

    init() {
        super.init(frame: .zero)
        registerForDraggedTypes([.fileURL])
        wantsLayer = true
        layer?.masksToBounds = true
        heightConstraint = heightAnchor.constraint(equalToConstant: 0)
        heightConstraint.isActive = true

        NotificationCenter.default.addObserver(
            self, selector: #selector(refresh), name: ShelfStore.changed, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)
        refresh()
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func restyle() {
        topLine.dress()
        countLabel?.font = Style.look.font(11, .medium)
        countLabel?.textColor = Style.look.inkSoft
        chips.values.forEach { $0.restyle() }
    }

    private func buildUIIfNeeded() {
        guard row == nil else { return }
        let countLabel = NSTextField(labelWithString: "")
        countLabel.setContentHuggingPriority(.required, for: .horizontal)
        countLabel.setContentCompressionResistancePriority(.required, for: .horizontal)
        self.countLabel = countLabel

        let chipsStack = NSStackView()
        chipsStack.orientation = .horizontal
        chipsStack.spacing = 6
        chipsStack.alignment = .centerY
        chipsStack.edgeInsets = NSEdgeInsets(top: 0, left: 2, bottom: 0, right: 2)
        chipsStack.translatesAutoresizingMaskIntoConstraints = false
        self.chipsStack = chipsStack

        let doc = NSView()
        doc.translatesAutoresizingMaskIntoConstraints = false
        doc.addSubview(chipsStack)
        NSLayoutConstraint.activate([
            chipsStack.topAnchor.constraint(equalTo: doc.topAnchor),
            chipsStack.bottomAnchor.constraint(equalTo: doc.bottomAnchor),
            chipsStack.leadingAnchor.constraint(equalTo: doc.leadingAnchor),
            chipsStack.trailingAnchor.constraint(equalTo: doc.trailingAnchor),
            doc.heightAnchor.constraint(equalToConstant: 26),
        ])

        let chipsScroll = NSScrollView()
        chipsScroll.documentView = doc
        chipsScroll.drawsBackground = false
        chipsScroll.hasHorizontalScroller = false
        chipsScroll.hasVerticalScroller = false
        chipsScroll.setContentHuggingPriority(.defaultLow, for: .horizontal)
        chipsScroll.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let copyButton = NSButton(title: L("Copy Here"), target: self, action: #selector(copyClicked))
        let moveButton = NSButton(title: L("Move Here"), target: self, action: #selector(moveClicked))
        let clearButton = NSButton(title: L("Clear"), target: self, action: #selector(clearClicked))
        for button in [copyButton, moveButton, clearButton] {
            button.controlSize = .small
            button.bezelStyle = .accessoryBarAction
            button.setContentHuggingPriority(.required, for: .horizontal)
            button.setContentCompressionResistancePriority(.required, for: .horizontal)
        }

        let row = NSStackView(views: [countLabel, chipsScroll, copyButton, moveButton, clearButton])
        row.spacing = 8
        row.alignment = .centerY
        row.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        self.row = row

        for view in [topLine, row] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            topLine.topAnchor.constraint(equalTo: topAnchor),
            topLine.heightAnchor.constraint(equalToConstant: 1),
            topLine.leadingAnchor.constraint(equalTo: leadingAnchor),
            topLine.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
            row.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -10),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            chipsScroll.heightAnchor.constraint(equalToConstant: 26),
        ])
        restyle()
    }

    @objc func refresh() {
        let paths = isWanted ? ShelfStore.shared.paths : []
        guard !paths.isEmpty else { return close() }
        buildUIIfNeeded()
        countLabel?.stringValue = L("Shelf (%d)", paths.count)
        open()

        for (path, chip) in chips where !paths.contains(path) {
            chips[path] = nil
            Motion.leave(chip, scale: 0.8) { chip.removeFromSuperview() }
        }
        for path in paths where chips[path] == nil {
            let chip = ShelfChip(path: path) { ShelfStore.shared.remove(path) }
            chips[path] = chip
            chipsStack?.addArrangedSubview(chip)
            if window != nil { Motion.arrive(chip, scale: 0.8) }
        }
    }

    /// The files above make room at once; only the shelf itself travels.
    private func open() {
        guard !isOpen else { return }
        isOpen = true
        isHidden = false
        heightConstraint.constant = 38
        guard window != nil else { return }
        superview?.layoutSubtreeIfNeeded()
        if let row { Motion.arrive(row, from: CGVector(dx: 0, dy: -38)) }
    }

    private func close() {
        guard isOpen else { return isHidden = true }
        isOpen = false
        let finish = { [weak self] in
            guard let self, !self.isOpen else { return }
            self.isHidden = true
            self.heightConstraint.constant = 0
            self.chips = [:]
            self.chipsStack?.arrangedSubviews.forEach { $0.removeFromSuperview() }
        }
        if let row {
            Motion.leave(row, to: CGVector(dx: 0, dy: -38), then: finish)
        } else {
            finish()
        }
    }

    @objc private func copyClicked() { onCopyHere?() }
    @objc private func moveClicked() { onMoveHere?() }
    @objc private func clearClicked() { onClear?() }

    // MARK: Drag destination (drop files onto shelf to gather them)

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        let paths = FileViewController.paths(on: sender.draggingPasteboard)
        isTarget = !paths.isEmpty
        if isTarget { Motion.tap() }
        return paths.isEmpty ? [] : .copy
    }

    override func draggingExited(_ sender: NSDraggingInfo?) { isTarget = false }

    override func draw(_ dirtyRect: NSRect) {
        guard isTarget else { return }
        Style.look.accent.withAlphaComponent(0.18).setFill()
        bounds.fill()
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        isTarget = false
        let paths = FileViewController.paths(on: sender.draggingPasteboard)
        guard !paths.isEmpty else { return false }
        ShelfStore.shared.add(paths)
        return true
    }
}

/// One file on the shelf. Drag it out, or take it off with the cross.
private final class ShelfChip: NSView, NSDraggingSource {
    private let path: String
    private let onRemove: () -> Void
    private let icon = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private var isHovered = false { didSet { needsDisplay = true } }

    init(path: String, onRemove: @escaping () -> Void) {
        self.path = path
        self.onRemove = onRemove
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 6
        layer?.cornerCurve = .continuous

        label.stringValue = FileItem.shown(path.fileName)
        restyle()
        label.lineBreakMode = .byTruncatingMiddle
        label.maximumNumberOfLines = 1
        label.widthAnchor.constraint(lessThanOrEqualToConstant: 140).isActive = true

        let remove = NSButton(
            image: NSImage(systemSymbolName: "xmark", accessibilityDescription: L("Remove"))!
                .withSymbolConfiguration(.init(pointSize: 8, weight: .bold))!,
            target: self, action: #selector(removeClicked))
        remove.isBordered = false
        remove.contentTintColor = .secondaryLabelColor
        remove.toolTip = L("Remove from Shelf")

        let stack = NSStackView(views: [icon, label, remove])
        stack.spacing = 5
        stack.alignment = .centerY
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        toolTip = (path as NSString).abbreviatingWithTildeInPath

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 24),
            icon.widthAnchor.constraint(equalToConstant: 16),
            icon.heightAnchor.constraint(equalToConstant: 16),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 6),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            stack.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    required init?(coder: NSCoder) { fatalError() }

    func restyle() {
        label.font = Style.look.font(11)
        label.textColor = Style.look.ink
        loadIcon()
        needsDisplay = true
    }

    private func loadIcon() {
        let look = Style.look
        DispatchQueue.global(qos: .userInitiated).async { [path, weak self] in
            let image = FolderArt.picture(of: path, system: NSWorkspace.shared.icon(forFile: path), in: look)
            DispatchQueue.main.async { self?.icon.image = image }
        }
    }

    override func mouseEntered(with event: NSEvent) { isHovered = true }
    override func mouseExited(with event: NSEvent) { isHovered = false }

    override var wantsUpdateLayer: Bool { true }
    override func updateLayer() { layer?.backgroundColor = (isHovered ? Style.pressed : Style.hover).cgColor }

    @objc private func removeClicked() { onRemove() }

    override func mouseDragged(with event: NSEvent) {
        let item = NSDraggingItem(pasteboardWriter: path.fileURL as NSURL)
        item.setDraggingFrame(icon.frame, contents: icon.image)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    func draggingSession(
        _ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext
    ) -> NSDragOperation {
        [.copy, .move]
    }
}
