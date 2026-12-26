import AppKit

/// The strip below a pane: where you are, what is selected, and icon size.
final class PaneBar: NSView {
    /// With two panes, one of them is where commands go.
    enum Role { case only, active, waiting }

    let trail = PathTrail()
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
        stack = NSStackView(views: [trail, label])
        super.init(frame: .zero)
        registerForDraggedTypes([.fileURL])
        label.lineBreakMode = .byTruncatingTail
        label.wantsLayer = true
        // The path gives way first: it can fold, the count cannot. Neither may
        // push the divider between two panes.
        label.setContentCompressionResistancePriority(.dragThatCannotResizeWindow - 2, for: .horizontal)
        // Only the folder's own name stays, whatever the width.
        let name = trail.widthAnchor.constraint(greaterThanOrEqualToConstant: 64)
        name.priority = .dragThatCannotResizeWindow - 1
        name.isActive = true
        NotificationCenter.default.addObserver(
            self, selector: #selector(iconSizeChanged), name: Preferences.iconSizeChanged, object: nil)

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
    }

    /// A line along the bar of the active pane, or around it if it has round ends.
    private func showRole() {
        let (look, strip) = (Style.look, Style.look.theme.bar)
        let isRing = strip.corner > 0
        activeLine.isHidden = role != .active || isRing
        plate.outline = role == .active && isRing ? look.accent : strip.isOutlined ? look.line : nil
    }

    required init?(coder: NSCoder) { fatalError() }

    var role = Role.only {
        didSet {
            showRole()
            trail.isQuiet = role == .waiting
        }
    }
    var showsSlider = false { didSet { placeSlider() } }
    /// In a narrow pane the path needs the slider's place; pinching still works.
    private var hasRoomForSlider = true { didSet { if hasRoomForSlider != oldValue { placeSlider() } } }

    private func placeSlider() {
        if showsSlider, hasRoomForSlider {
            if slider == nil {
                let s = NSSlider(
                    value: Preferences.iconSize, minValue: Preferences.iconSizes.lowerBound,
                    maxValue: Preferences.iconSizes.upperBound, target: self, action: #selector(resized))
                s.controlSize = .small
                s.toolTip = L("Icon size")
                s.setAccessibilityLabel(L("Icon size"))
                s.widthAnchor.constraint(equalToConstant: 90).isActive = true
                stack.addArrangedSubview(s)
                s.trackFillColor = Style.look.isSystem ? nil : Style.look.accent
                slider = s
            }
            slider?.doubleValue = Preferences.iconSize
            slider?.isHidden = false
        } else {
            slider?.isHidden = true
        }
    }
    var status = "" { didSet { showLabel() } }

    var path: String {
        get { trail.path }
        set { trail.path = newValue }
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
        message.addAttributes(
            [.font: Style.look.font(Style.look.theme.bar.size, .medium), .foregroundColor: Style.look.ink],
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
        if size.width > 0 { hasRoomForSlider = size.width >= 320 }
        showLabel()
    }

    private func showLabel() {
        if let announcement { return label.attributedStringValue = announcement }
        let parts = bounds.width < 640 ? [status] : [status, freeSpace]
        label.stringValue = parts.filter { !$0.isEmpty }.joined(separator: " · ")
    }

    @objc private func resized() {
        if let slider { Preferences.iconSize = slider.doubleValue.rounded() }
    }

    @objc private func iconSizeChanged() {
        guard let slider else { return }
        if slider.doubleValue.rounded() != Preferences.iconSize { slider.doubleValue = Preferences.iconSize }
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
