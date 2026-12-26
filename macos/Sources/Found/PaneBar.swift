import AppKit

/// The strip below a pane: where you are, what is selected, and icon size.
final class PaneBar: NSView {
    /// With two panes, one of them is where commands go.
    enum Role { case only, active, waiting }

    let trail = PathTrail()
    /// Pasting without knowing a shortcut. There only when there is something to paste.
    private let pasteButton = NSButton(title: "", target: nil, action: nil)
    var onPaste: (() -> Void)?
    private var editor: PathEditor?
    let viewOptions = ViewOptionsButton()
    private let label = NSTextField(labelWithString: "")
    private let stack: NSStackView
    /// Built lazily when icons view is shown so list/columns panes pay zero slider cost.
    private var slider: NSSlider?
    private let line = NSBox()
    private let activeLine = NSBox()
    private let plate = Surface()
    private var height: NSLayoutConstraint!
    private var lineAbove: [NSLayoutConstraint] = []
    private var lineBelow: [NSLayoutConstraint] = []
    private var freeSpace = ""
    private var announcement: NSAttributedString?
    private var endOfAnnouncement: DispatchWorkItem?

    init() {
        stack = NSStackView(views: [trail, pasteButton, label, viewOptions])
        super.init(frame: .zero)
        pasteButton.bezelStyle = .accessoryBarAction
        pasteButton.controlSize = .small
        pasteButton.image = NSImage(systemSymbolName: "doc.on.clipboard", accessibilityDescription: nil)
        pasteButton.target = self
        pasteButton.action = #selector(paste)
        pasteButton.wantsLayer = true
        pasteButton.isHidden = true
        pasteButton.setContentCompressionResistancePriority(PaneBar.yielding, for: .horizontal)
        NotificationCenter.default.addObserver(
            self, selector: #selector(showPaste), name: Clipboard.changed, object: nil)
        registerForDraggedTypes([.fileURL])
        label.lineBreakMode = .byTruncatingTail
        label.wantsLayer = true
        // The path gives way first, as it can fold, but not to nothing.
        label.setContentCompressionResistancePriority(PaneBar.yielding - 2, for: .horizontal)
        let pathWidth = trail.widthAnchor.constraint(greaterThanOrEqualToConstant: 84)
        pathWidth.priority = PaneBar.yielding - 1
        pathWidth.isActive = true
        activeLine.boxType = .custom
        activeLine.borderWidth = 0
        activeLine.isHidden = true
        stack.spacing = 12
        for view in [plate, line, activeLine, stack] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        height = heightAnchor.constraint(equalToConstant: 30)
        lineAbove = [line, activeLine].map { $0.topAnchor.constraint(equalTo: topAnchor) }
        lineBelow = [line, activeLine].map { $0.bottomAnchor.constraint(equalTo: bottomAnchor) }
        NSLayoutConstraint.activate([
            height,
            line.heightAnchor.constraint(equalToConstant: 1),
            plate.topAnchor.constraint(equalTo: topAnchor),
            plate.bottomAnchor.constraint(equalTo: bottomAnchor),
            plate.leadingAnchor.constraint(equalTo: leadingAnchor),
            plate.trailingAnchor.constraint(equalTo: trailingAnchor),
            line.leadingAnchor.constraint(equalTo: leadingAnchor),
            line.trailingAnchor.constraint(equalTo: trailingAnchor),
            activeLine.leadingAnchor.constraint(equalTo: leadingAnchor),
            activeLine.trailingAnchor.constraint(equalTo: trailingAnchor),
            activeLine.heightAnchor.constraint(equalToConstant: 2),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -14),
            stack.topAnchor.constraint(equalTo: topAnchor, constant: 1),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        showPaste()
        restyle()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)
    }

    @objc private func restyle() {
        let (look, strip) = (Style.look, Style.look.theme.bar)
        label.font = look.barFont
        label.textColor = look.inkSoft
        plate.isHidden = look.isSystem
        plate.fill = look.bar
        plate.corner = strip.corner
        line.dress()
        line.isHidden = !strip.hasLine
        activeLine.fillColor = look.accent
        slider?.trackFillColor = look.isSystem ? nil : look.accent
        height.constant = strip.height
        // The line is between the bar and the files.
        NSLayoutConstraint.deactivate(strip.edge == .top ? lineAbove : lineBelow)
        NSLayoutConstraint.activate(strip.edge == .top ? lineBelow : lineAbove)
        showRole()
        trail.restyle()
        viewOptions.dress()
        pasteButton.font = look.isSystem ? .systemFont(ofSize: 11) : look.font(11, .medium)
        dressPaste()
        editor?.dress()
    }

    /// A line along the bar of the active pane, or around it if it has round ends.
    private func showRole() {
        let (look, strip) = (Style.look, Style.look.theme.bar)
        let isRing = strip.corner > 0
        activeLine.isHidden = role != .active || isRing
        plate.outline = role == .active && isRing ? look.accent : strip.isOutlined ? look.line : nil
    }

    required init?(coder: NSCoder) { fatalError() }

    /// Weaker than what holds the divider between two panes in place, or words
    /// that come and go down here would move it.
    private static let yielding = NSLayoutConstraint.Priority.defaultLow - 1

    var role = Role.only {
        didSet {
            showRole()
            trail.isQuiet = role == .waiting
        }
    }
    var onIconSize: ((CGFloat) -> Void)?
    var iconSize: CGFloat = 0 {
        didSet {
            if let slider, slider.doubleValue.rounded() != iconSize { slider.doubleValue = iconSize }
        }
    }
    var showsSlider = false {
        didSet {
            if showsSlider {
                if slider == nil {
                    let s = NSSlider(
                        value: iconSize, minValue: ViewOptions.iconSizes.lowerBound,
                        maxValue: ViewOptions.iconSizes.upperBound, target: self, action: #selector(resized))
                    s.controlSize = .small
                    s.toolTip = L("Icon size")
                    s.setAccessibilityLabel(L("Icon size"))
                    s.widthAnchor.constraint(equalToConstant: 90).isActive = true
                    stack.addArrangedSubview(s)
                    s.trackFillColor = Style.look.isSystem ? nil : Style.look.accent
                    slider = s
                }
                slider?.doubleValue = iconSize
            }
            fitSlider()
        }
    }
    var status = "" { didSet { showLabel() } }

    var path: String {
        get { trail.path }
        set {
            guard newValue != trail.path else { return }
            trail.path = newValue
            showPaste()
        }
    }

    /// The folder on show in the pane.
    var folder = "" { didSet { trail.folder = folder } }
    /// Results of a search come from all over: there is no “here” to paste into.
    var isSearching = false { didSet { if isSearching != oldValue { showPaste() } } }

    // MARK: Pasting

    @objc private func paste() { onPaste?() }

    @objc private func showPaste() {
        let wasHidden = pasteButton.isHidden
        guard let files = Clipboard.files, !isSearching else { return pasteButton.isHidden = true }
        pasteButton.isHidden = false
        pasteButton.title = Clipboard.pasteTitle
        dressPaste()
        let place = files.only == path ? path.parentFolder : path
        pasteButton.toolTip = L("Paste into “%@”", SidebarController.quickName(for: place))
        pasteButton.setAccessibilityLabel(Clipboard.pasteTitle)
        fitPaste()
        if wasHidden { Motion.arrive(pasteButton, duration: Motion.quick) }
    }

    /// The words and the picture in the theme's ink; the system does its own.
    private func dressPaste() {
        let look = Style.look
        pasteButton.contentTintColor = look.isSystem ? nil : look.accent
        guard !look.isSystem else { return pasteButton.title = pasteButton.title }
        pasteButton.attributedTitle = NSAttributedString(
            string: pasteButton.title, attributes: [.font: look.font(11, .medium), .foregroundColor: look.ink])
    }

    /// In a narrow pane the path needs the room more than the words do.
    private func fitPaste() {
        let position: NSControl.ImagePosition = bounds.width < 460 ? .imageOnly : .imageLeading
        if pasteButton.imagePosition != position { pasteButton.imagePosition = position }
    }

    /// The view options next to it have the same slider.
    private func fitSlider() {
        guard let slider else { return }
        let isHidden = !showsSlider || bounds.width < 400
        if slider.isHidden != isHidden { slider.isHidden = isHidden }
    }

    // MARK: The path as text

    /// Calls `go` with where to go to, and `end` once the steps are back.
    func editPath(go: @escaping (PathText.Place) -> Void, end: @escaping (_ hadFocus: Bool) -> Void) {
        if let editor { return editor.begin() }
        let editor = PathEditor(folder: folder)
        self.editor = editor
        editor.frame = bounds.insetBy(dx: 8, dy: 0).offsetBy(dx: 0, dy: -0.5)
        editor.autoresizingMask = [.width, .height]
        editor.onGo = go
        editor.onEnd = { [weak self] hadFocus in
            guard let self else { return }
            self.stack.isHidden = false
            self.editor?.removeFromSuperview()
            self.editor = nil
            end(hadFocus)
        }
        addSubview(editor)
        stack.isHidden = true
        editor.wantsLayer = true
        Motion.arrive(editor, duration: Motion.quick)
        editor.begin()
    }

    func showFreeSpace(of folder: String) {
        DispatchQueue.global(qos: .utility).async {
            let values = try? folder.fileURL.resourceValues(
                forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey])
            // The first is zero on volumes that cannot purge caches to make room.
            let free = values?.volumeAvailableCapacityForImportantUsage.flatMap { $0 > 0 ? $0 : nil }
                ?? values?.volumeAvailableCapacity.map(Int64.init)
            DispatchQueue.main.async {
                self.freeSpace = free.map { L("%@ available", Format.size($0)) } ?? ""
                self.showLabel()
            }
        }
    }

    /// Say what just happened, for a moment, where the count usually is.
    func announce(_ text: String, symbol: String) {
        let attachment = NSTextAttachment()
        attachment.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .medium))
        let message = NSMutableAttributedString(attachment: attachment)
        message.append(NSAttributedString(string: "  " + text))
        let oneLine = NSMutableParagraphStyle()
        oneLine.lineBreakMode = .byTruncatingTail
        message.addAttributes(
            [.font: Style.look.font(Style.look.theme.bar.size, .medium), .foregroundColor: Style.look.ink,
             .paragraphStyle: oneLine],
            range: NSRange(location: 0, length: message.length))
        announcement = message
        Motion.crossFade(label, duration: Motion.quick)
        showLabel()
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
            .announcement: text, .priority: NSAccessibilityPriorityLevel.medium.rawValue,
        ])

        endOfAnnouncement?.cancel()
        let end = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.announcement = nil
            Motion.crossFade(self.label)
            self.showLabel()
        }
        endOfAnnouncement = end
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.4, execute: end)
    }

    override func setFrameSize(_ size: NSSize) {
        super.setFrameSize(size)
        showLabel()
        fitPaste()
        fitSlider()
    }

    private func showLabel() {
        if let announcement { return label.attributedStringValue = announcement }
        let parts = bounds.width < 640 ? [status] : [status, freeSpace]
        label.stringValue = parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    @objc private func resized() {
        if let slider { onIconSize?(slider.doubleValue.rounded()) }
    }

    /// Dropping files onto the bottom bar adds them to the shelf (revealing it if hidden).
    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        FileViewController.paths(on: sender.draggingPasteboard).isEmpty ? [] : .copy
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let paths = FileViewController.paths(on: sender.draggingPasteboard)
        guard !paths.isEmpty else { return false }
        ShelfStore.shared.add(paths)
        return true
    }
}

/// What a pane says when it has no files to show.
final class MessageView: NSStackView {
    private let symbol = NSImageView()
    private let title = NSTextField(wrappingLabelWithString: "")
    private let detail = NSTextField(wrappingLabelWithString: "")
    /// Built only when an EPERM error actually needs the settings button.
    private var button: NSButton?

    init() {
        super.init(frame: .zero)
        orientation = .vertical
        spacing = 6
        symbol.symbolConfiguration = .init(pointSize: 38, weight: .light)
        restyle()
        NotificationCenter.default.addObserver(self, selector: #selector(restyle), name: Style.changed, object: nil)
        for label in [title, detail] {
            label.alignment = .center
            label.isSelectable = false
        }
        for view in [symbol, title, detail] { addArrangedSubview(view) }
        setCustomSpacing(12, after: symbol)
        setCustomSpacing(16, after: detail)
        wantsLayer = true
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError() }

    @objc private func restyle() {
        let look = Style.look
        symbol.contentTintColor = look.inkFaint
        title.font = look.font(15, .semibold)
        detail.font = look.font(12)
        for label in [title, detail] { label.textColor = look.inkSoft }
    }

    /// Clicks go to the folder underneath, except on the button.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard let button else { return nil }
        let hit = super.hitTest(point)
        return hit === button ? hit : nil
    }

    func hide() { isHidden = true }

    func show(_ text: String, detail more: String = "", symbol name: String) {
        guard isHidden || title.stringValue != text else { return }
        symbol.image = NSImage(systemSymbolName: name, accessibilityDescription: nil)
        title.stringValue = text
        detail.stringValue = more
        detail.isHidden = more.isEmpty
        button?.isHidden = true
        isHidden = false
        Motion.arrive(self, scale: 0.96)
    }

    func show(error: Core.Failure) {
        switch error.code {
        case EPERM:
            show(L("Found can’t open this folder yet"),
                 detail: L("Give Found Full Disk Access in Privacy & Security, then try again."), symbol: "lock")
            if button == nil {
                let btn = NSButton(title: L("Open Privacy Settings…"), target: self, action: #selector(openSettings))
                addArrangedSubview(btn)
                button = btn
            }
            button?.isHidden = false
        case EACCES:
            show(L("You don’t have permission to open this folder"),
                 detail: L("Its owner can change that with Get Info in Finder."), symbol: "lock")
        default:
            show(error.localizedDescription, symbol: "exclamationmark.triangle")
        }
    }

    @objc private func openSettings() {
        NSWorkspace.shared.open(
            URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")!)
    }
}
