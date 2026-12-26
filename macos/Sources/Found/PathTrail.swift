import AppKit

/// Where you are, from left to right. The folder on show stands out; the ones
/// above it are quiet, and fold into a menu when there is no room for them.
/// Every step can be clicked, and files can be dropped on it. A click on the
/// last step or next to them all turns the path into text.
final class PathTrail: NSView {
    var onGo: ((String) -> Void)?
    var onOpenTab: ((String) -> Void)?
    var onEdit: (() -> Void)?
    var onMenu: ((_ folder: String) -> NSMenu?)?
    var onDrop: ((_ paths: [String], _ folder: String, _ move: Bool) -> Void)?

    var path = "" {
        didSet { if path != oldValue { rebuild() } }
    }
    /// The folder the pane shows; the path can lead further, to what is selected.
    var folder = ""
    /// In the pane that is not where commands go.
    var isQuiet = false {
        didSet { if isQuiet != oldValue { rebuild() } }
    }

    private static let chevronWidth: CGFloat = 9

    private var steps: [Crumb] = []
    private let more = Crumb()
    private var folded: [Crumb] = []
    private var chevrons: [CGFloat] = []

    init() {
        super.init(frame: .zero)
        setContentHuggingPriority(.defaultLow - 1, for: .horizontal)
        setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel(L("Path"))
        more.show("…", symbol: nil, isCurrent: false, isQuiet: false)
        more.toolTip = L("Show the folders in between")
        more.target = self
        more.action = #selector(unfold)
        addSubview(more)
        toolTip = L("Click to type or paste a path")
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    func restyle() {
        more.show("…", symbol: nil, isCurrent: false, isQuiet: false)
        rebuild()
        needsDisplay = true
    }

    private func rebuild() {
        let places = PathTrail.places(on: path)
        while steps.count > places.count { steps.removeLast().removeFromSuperview() }
        while steps.count < places.count {
            let crumb = Crumb()
            crumb.target = self
            crumb.action = #selector(go)
            crumb.onDrop = { [weak self] in self?.onDrop?($0, $1, $2) }
            crumb.onMiddleClick = { [weak self] in self?.onOpenTab?($0) }
            addSubview(crumb)
            steps.append(crumb)
        }
        for (index, (crumb, place)) in zip(steps, places).enumerated() {
            crumb.path = place.path
            crumb.show(place.name, symbol: place.symbol, isCurrent: index == places.count - 1, isQuiet: isQuiet)
        }
        needsLayout = true
    }

    /// Starts at your home folder or the disk, whichever is closer. Reads
    /// nothing from the disk: some of these folders make macOS ask you first.
    private static func places(on path: String) -> [(path: String, name: String, symbol: String?)] {
        guard !path.isEmpty else { return [] }
        var places: [(path: String, name: String, symbol: String?)] = []
        var folder = path
        let home = NSHomeDirectory()
        while folder != "/", folder != home, folder.parentFolder != "/Volumes" {
            places.append((folder, SidebarController.quickName(for: folder), nil))
            folder = folder.parentFolder
        }
        let volume = SidebarController.mountedVolumes.first { $0.path == folder }?.name
        places.append(folder == home
            ? (home, L("Home"), "house")
            : (folder, volume ?? (folder == "/" ? "Macintosh HD" : folder.fileName),
               folder == "/" ? "internaldrive" : "externaldrive"))
        return places.reversed()
    }

    // MARK: Layout

    override func layout() {
        super.layout()
        chevrons = []
        folded = []
        guard let first = steps.first, let last = steps.last else { return more.isHidden = true }
        let gap = PathTrail.chevronWidth
        let middle = steps.dropFirst().dropLast()

        // No room for more than one step: then only where you are, as much of it as fits.
        let least = more.fullWidth + gap + last.fullWidth
        guard steps.count == 1 || bounds.width >= least else {
            (steps.dropLast() + [more]).forEach { $0.isHidden = true }
            last.isHidden = bounds.width < 24
            last.frame = NSRect(x: 0, y: (bounds.height - 20) / 2, width: min(last.fullWidth, bounds.width), height: 20)
            return needsDisplay = true
        }

        // From the end back: the nearer a folder, the more it says about where you are.
        var room = bounds.width - first.fullWidth - (steps.count > 1 ? last.fullWidth + gap : 0)
        // Not even the start fits: it folds with the rest.
        let foldsAll = steps.count > 1 && room < (middle.isEmpty ? 0 : more.fullWidth + gap)
        let whole = middle.map { $0.fullWidth + gap }.reduce(0, +)
        if whole > room { room -= more.fullWidth + gap }
        var shown: [Crumb] = []
        for crumb in middle.reversed() {
            guard whole <= bounds.width - first.fullWidth - last.fullWidth - gap || crumb.fullWidth + gap <= room else { break }
            room -= crumb.fullWidth + gap
            shown.insert(crumb, at: 0)
        }
        folded = (foldsAll ? [first] : []) + Array(middle.dropLast(shown.count))
        more.isHidden = folded.isEmpty
        folded.forEach { $0.isHidden = true }

        var x: CGFloat = 0
        let line = (foldsAll ? [] : [first]) + (folded.isEmpty ? [] : [more]) + shown + (steps.count > 1 ? [last] : [])
        for (index, crumb) in line.enumerated() {
            if index > 0 {
                chevrons.append(x)
                x += gap
            }
            crumb.isHidden = false
            let width = min(crumb.fullWidth, max(24, bounds.width - x))
            crumb.frame = NSRect(x: x, y: (bounds.height - 20) / 2, width: width, height: 20)
            x += width
        }
        needsDisplay = true
        window?.invalidateCursorRects(for: self)
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let image = Style.look.stepMark else { return }
        for x in chevrons {
            image.draw(in: NSRect(
                x: x + (PathTrail.chevronWidth - image.size.width) / 2, y: (bounds.height - image.size.height) / 2,
                width: image.size.width, height: image.size.height))
        }
    }

    // MARK: Clicks

    @objc private func go(_ crumb: Crumb) {
        if NSApp.currentEvent?.modifierFlags.contains(.command) == true {
            onOpenTab?(crumb.path)
        } else if crumb.path == folder {
            onEdit?()
        } else {
            onGo?(crumb.path.isFolder ? crumb.path : crumb.path.parentFolder)
        }
    }

    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onEdit?() }
    }

    override func resetCursorRects() {
        let end = steps.last?.frame.maxX ?? 0
        addCursorRect(NSRect(x: end, y: 0, width: max(0, bounds.width - end), height: bounds.height), cursor: .iBeam)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let point = convert(event.locationInWindow, from: nil)
        let crumb = steps.first { !$0.isHidden && $0.frame.contains(point) }
        return onMenu?(crumb?.path ?? path)
    }

    override func accessibilityCustomActions() -> [NSAccessibilityCustomAction]? {
        [NSAccessibilityCustomAction(name: L("Edit Path")) { [weak self] in
            self?.onEdit?()
            return true
        }]
    }

    @objc private func unfold() {
        let menu = NSMenu()
        for crumb in folded.reversed() {
            let item = menu.addItem(withTitle: crumb.name, action: #selector(goToFolded), keyEquivalent: "")
            item.target = self
            item.representedObject = crumb.path
            item.image = NSImage(systemSymbolName: "folder", accessibilityDescription: nil)
        }
        menu.popUp(positioning: nil, at: NSPoint(x: more.frame.minX, y: more.frame.minY), in: self)
    }

    @objc private func goToFolded(_ item: NSMenuItem) {
        guard let path = item.representedObject as? String else { return }
        NSEvent.modifierFlags.contains(.command) ? onOpenTab?(path) : onGo?(path)
    }
}

/// One step of the path: a button that lights up under the pointer or a drag.
private final class Crumb: NSButton {
    var path = ""
    var onDrop: ((_ paths: [String], _ folder: String, _ move: Bool) -> Void)?
    var onMiddleClick: ((String) -> Void)?
    private(set) var name = ""
    private(set) var fullWidth: CGFloat = 0
    private var isCurrent = false
    private var isHovered = false { didSet { needsDisplay = true } }
    private var isTarget = false { didSet { needsDisplay = true } }

    init() {
        super.init(frame: .zero)
        isBordered = false
        wantsLayer = true
        layer?.cornerRadius = 5
        layer?.cornerCurve = .continuous
        refusesFirstResponder = true
        (cell as? NSButtonCell)?.highlightsBy = []
        lineBreakMode = .byTruncatingMiddle
        registerForDraggedTypes([.fileURL])
        addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self))
    }

    required init?(coder: NSCoder) { fatalError() }

    func show(_ name: String, symbol: String?, isCurrent: Bool, isQuiet: Bool) {
        self.name = name
        self.isCurrent = isCurrent
        let strong = isCurrent && !isQuiet
        let look = Style.look
        let color = strong ? look.ink : look.inkSoft
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineBreakMode = .byTruncatingMiddle
        paragraph.alignment = .center
        // The start is always the same few places, so its symbol is enough.
        let showsName = symbol == nil || isCurrent
        attributedTitle = NSAttributedString(string: showsName ? name : "", attributes: [
            .font: strong ? look.stepFontStrong : look.stepFont,
            .foregroundColor: color, .paragraphStyle: paragraph,
        ])
        image = symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }?
            .withSymbolConfiguration(.init(pointSize: look.theme.bar.size, weight: .regular))
        contentTintColor = color
        imagePosition = symbol == nil ? .noImage : showsName ? .imageLeading : .imageOnly
        let widest: CGFloat = isCurrent ? 260 : 150
        let text = showsName ? ceil(attributedTitle.size().width) : 0
        fullWidth = min(widest, text + (image.map { $0.size.width + (showsName ? 4 : 0) } ?? 0) + 12)
        setAccessibilityLabel(name)
        toolTip = path.isEmpty ? nil : (path as NSString).abbreviatingWithTildeInPath
        isHovered = false
    }

    override func mouseEntered(with event: NSEvent) { isHovered = true }
    override func mouseExited(with event: NSEvent) { isHovered = false }
    override var isHighlighted: Bool { didSet { needsDisplay = true } }

    override func otherMouseUp(with event: NSEvent) {
        guard event.buttonNumber == 2, !path.isEmpty else { return super.otherMouseUp(with: event) }
        onMiddleClick?(path)
    }

    /// The trail has the menu, with the folder that was clicked in mind.
    override func menu(for event: NSEvent) -> NSMenu? { superview?.menu(for: event) }

    override var wantsUpdateLayer: Bool { false }

    override func draw(_ dirtyRect: NSRect) {
        let strip = Style.look.theme.bar
        let fill: NSColor? = isTarget ? Style.look.accent.withAlphaComponent(0.35)
            : isHighlighted || (isHovered && strip.hasPlates) ? Style.pressed : isHovered || strip.hasPlates ? Style.hover : nil
        if let fill {
            fill.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: strip.stepCorner, yRadius: strip.stepCorner).fill()
        }
        super.draw(dirtyRect)
    }

    // MARK: Drop target

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        guard !path.isEmpty, path.isFolder else { return [] }
        let operation = FileViewController.operation(for: sender, onto: path)
        isTarget = !operation.isEmpty
        if isTarget { Motion.tap() }
        return operation
    }

    override func draggingExited(_ sender: NSDraggingInfo?) { isTarget = false }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        isTarget = false
        let operation = FileViewController.operation(for: sender, onto: path)
        guard !operation.isEmpty else { return false }
        onDrop?(FileViewController.paths(on: sender.draggingPasteboard), path, operation == .move)
        return true
    }
}
