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
    private var freeSpace = ""
    private var announcement: NSAttributedString?
    private var endOfAnnouncement: DispatchWorkItem?

    init() {
        stack = NSStackView(views: [trail, label])
        super.init(frame: .zero)
        registerForDraggedTypes([.fileURL])
        label.font = PaneBar.font
        label.textColor = .secondaryLabelColor
        label.lineBreakMode = .byTruncatingTail
        label.wantsLayer = true
        // The path gives way first: it can fold, the count cannot.
        label.setContentCompressionResistancePriority(.defaultHigh, for: .horizontal)
        NotificationCenter.default.addObserver(
            self, selector: #selector(iconSizeChanged), name: Preferences.iconSizeChanged, object: nil)

        line.boxType = .separator
        activeLine.boxType = .custom
        activeLine.borderWidth = 0
        activeLine.fillColor = .controlAccentColor
        activeLine.isHidden = true
        stack.spacing = 12
        for view in [line, activeLine, stack] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 30),
            line.topAnchor.constraint(equalTo: topAnchor),
            line.leadingAnchor.constraint(equalTo: leadingAnchor),
            line.trailingAnchor.constraint(equalTo: trailingAnchor),
            activeLine.topAnchor.constraint(equalTo: topAnchor),
            activeLine.leadingAnchor.constraint(equalTo: leadingAnchor),
            activeLine.trailingAnchor.constraint(equalTo: trailingAnchor),
            activeLine.heightAnchor.constraint(equalToConstant: 2),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -14),
            stack.topAnchor.constraint(equalTo: topAnchor, constant: 1),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError() }

    private static let font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular)

    var role = Role.only {
        didSet {
            activeLine.isHidden = role != .active
            trail.isQuiet = role == .waiting
        }
    }
    var showsSlider = false {
        didSet {
            if showsSlider {
                if slider == nil {
                    let s = NSSlider(
                        value: Preferences.iconSize, minValue: Preferences.iconSizes.lowerBound,
                        maxValue: Preferences.iconSizes.upperBound, target: self, action: #selector(resized))
                    s.controlSize = .small
                    s.toolTip = L("Icon size")
                    s.setAccessibilityLabel(L("Icon size"))
                    s.widthAnchor.constraint(equalToConstant: 90).isActive = true
                    stack.addArrangedSubview(s)
                    slider = s
                }
                slider?.doubleValue = Preferences.iconSize
                slider?.isHidden = false
            } else {
                slider?.isHidden = true
            }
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
            [.font: NSFont.systemFont(ofSize: 11, weight: .medium), .foregroundColor: NSColor.labelColor],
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
        symbol.contentTintColor = .tertiaryLabelColor
        title.font = .systemFont(ofSize: 15, weight: .semibold)
        title.textColor = .secondaryLabelColor
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = .secondaryLabelColor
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
