import AppKit

/// What the icon, list and column views have in common. Each shows what is in
/// its pane's store and leaves navigation and file changes to the pane.
class FileViewController: NSViewController {
    unowned let pane: PaneController
    /// Set while we change the selection ourselves, to ignore the echo.
    var isRestoring = false

    init(pane: PaneController) {
        self.pane = pane
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError() }

    var selection: [FileItem] { [] }
    /// Fast selection count without building a `[FileItem]` array.
    var selectionCount: Int { selection.count }
    /// How many items the selection is a part of.
    var count: Int { pane.items.count }
    /// Where new and pasted items go.
    var targetFolder: String { pane.folder }
    var focusTarget: NSView { view }

    /// A folder's contents changed; show them, keeping selection and scroll.
    func reload(_ folder: String) {}
    /// Navigate to `folder` and apply `selecting` in one step without double selection notifications.
    func reload(_ folder: String, selecting: Set<String>) {
        reload(folder)
        select(selecting, reveal: true)
    }
    /// Apply a row-level diff for `folder`, falling back to `reload` when needed.
    func apply(diff: ListDiff, in folder: String, oldCount: Int) {
        reload(folder)
    }
    /// The folder's icon size or columns changed.
    func showOptions() {}
    /// How rows, names or dates look changed for all folders.
    func showLook() {}
    func select(_ paths: Set<String>, reveal: Bool) {}
    /// Scroll until this file comes first.
    func scrollToTop(_ path: String) {}
    /// Another theme: change what cells do not change by themselves, and show
    /// them again.
    func restyle() {}
    func nameField(for item: FileItem) -> NameField? { nil }

    // MARK: What is on screen

    /// What slides when going somewhere else; the rest stays put.
    var movingPart: NSView { view }

    /// Calls `body` with each file on screen and the view that draws its icon.
    /// Whether files find their own way when the view gets wider or narrower.
    var glidesToNewWidth: Bool { false }

    func forEachVisible(_ body: (FileItem, NSView & FileFace) -> Void) {}

    /// The icons on screen, to animate them on their way somewhere else.
    func visibleIcons(of paths: Set<String>? = nil) -> [Motion.Icon] {
        var icons: [Motion.Icon] = []
        forEachVisible { item, face in
            guard paths?.contains(item.path) ?? true, let image = face.iconImage else { return }
            let frame = face.iconView.convert(face.iconView.bounds, to: nil)
            icons.append(.init(path: item.path, image: image, frame: frame))
        }
        return icons
    }

    /// Files were cut, or are no longer: show which are about to leave.
    func showCut() { forEachVisible { item, face in face.showFading(of: item) } }

    // MARK: Dragging

    /// Where the files being dragged over this view would land, if dropped now.
    private(set) var dropTarget: String? {
        didSet {
            guard dropTarget != oldValue else { return }
            if dropTarget != nil { Motion.tap() }
            dropTargetChanged()
        }
    }
    func dropTargetChanged() {}
    func dragEnded() { dropTarget = nil }

    func dropOperation(_ info: NSDraggingInfo, onto folder: String) -> NSDragOperation {
        let operation = FileViewController.operation(for: info, onto: folder)
        dropTarget = operation.isEmpty ? nil : folder
        return operation
    }

    static func operation(for info: NSDraggingInfo, onto folder: String) -> NSDragOperation {
        let paths = FileViewController.paths(on: info.draggingPasteboard)
        guard !paths.isEmpty, !paths.contains(where: { folder.isInside($0) }) else { return [] }
        let allowed = info.draggingSourceOperationMask
        if allowed == .copy { return .copy } // Option is held down
        if paths.allSatisfy({ $0.parentFolder == folder }) { return [] }
        let sameVolume = FileViewController.volume(of: paths[0]) == FileViewController.volume(of: folder)
        return sameVolume && allowed.contains(.move) ? .move : .copy
    }

    func acceptDrop(_ info: NSDraggingInfo, onto folder: String) -> Bool {
        let operation = FileViewController.operation(for: info, onto: folder)
        dragEnded()
        guard !operation.isEmpty else { return false }
        let paths = FileViewController.paths(on: info.draggingPasteboard)
        // Let the drag animation finish before a question might appear.
        DispatchQueue.main.async { [pane] in
            FileOperations.shared.transfer(paths, to: folder, move: operation == .move) { made in
                pane.show(made, in: folder)
            }
        }
        return true
    }

    static func paths(on pasteboard: NSPasteboard) -> [String] {
        let urls = pasteboard.readObjects(
            forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]
        // Not standardized: that turns /private/tmp into /tmp, and then a file
        // would no longer be recognized as the one it is.
        return (urls ?? []).map { ($0 as NSURL).filePathURL?.path ?? $0.path }
    }

    private static func volume(of path: String) -> Int? {
        try? FileManager.default.attributesOfItem(atPath: path)[.systemNumber] as? Int
    }
}

/// The parts of a file's cell that the views animate or restyle in place.
protocol FileFace {
    var iconView: NSView { get }
    var iconImage: NSImage? { get }
    func showFading(of item: FileItem)
}

/// Lets the pane see key presses and right-clicks before the table does.
class FileOutlineView: NSOutlineView {
    weak var pane: PaneController?
    private lazy var hover = RowHover(self)

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { hover.start() }
    }

    override func draggingExited(_ sender: NSDraggingInfo?) {
        super.draggingExited(sender)
        (delegate as? FileViewController)?.dragEnded()
    }

    override func keyDown(with event: NSEvent) {
        if pane?.handleKey(event) != true { super.keyDown(with: event) }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        contextMenu(for: event, pane: pane)
    }

    override func otherMouseUp(with event: NSEvent) {
        guard event.buttonNumber == 2 else { return super.otherMouseUp(with: event) }
        pane?.openTab(for: item(atRow: row(at: convert(event.locationInWindow, from: nil))) as? FileItem)
    }
}

final class FileTableView: NSTableView {
    weak var pane: PaneController?
    /// Left and right arrows move between columns.
    var onSideways: ((_ right: Bool) -> Void)?
    var onMiddleClick: ((_ row: Int) -> Void)?
    private lazy var hover = RowHover(self)

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { hover.start() }
    }

    override func otherMouseUp(with event: NSEvent) {
        guard event.buttonNumber == 2 else { return super.otherMouseUp(with: event) }
        onMiddleClick?(row(at: convert(event.locationInWindow, from: nil)))
    }

    override func draggingExited(_ sender: NSDraggingInfo?) {
        super.draggingExited(sender)
        (delegate as? FileViewController)?.dragEnded()
    }

    override func keyDown(with event: NSEvent) {
        switch event.specialKey {
        case .leftArrow?: onSideways?(false)
        case .rightArrow?: onSideways?(true)
        default: if pane?.handleKey(event) != true { super.keyDown(with: event) }
        }
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        contextMenu(for: event, pane: pane)
    }
}

extension NSScrollView {
    /// Put this height of the document right below the toolbar.
    func scrollToTop(_ y: CGFloat) {
        var bounds = contentView.bounds
        bounds.origin.y = y - contentInsets.top
        contentView.scroll(to: contentView.constrainBoundsRect(bounds).origin)
        reflectScrolledClipView(contentView)
    }
}

extension NSTableView {
    /// Right-clicking outside the selection moves the selection there first.
    fileprivate func contextMenu(for event: NSEvent, pane: PaneController?) -> NSMenu? {
        window?.makeFirstResponder(self)
        let row = row(at: convert(event.locationInWindow, from: nil))
        if row < 0 {
            deselectAll(nil)
        } else if !selectedRowIndexes.contains(row) {
            selectRowIndexes([row], byExtendingSelection: false)
        }
        return pane?.contextMenu()
    }
}

/// Lights the row under the pointer. One tracking area serves the whole table,
/// and moving to another row redraws only the two rows involved.
final class RowHover: NSObject {
    private unowned let table: NSTableView
    private weak var lit: FileRowView?
    private var isStarted = false

    init(_ table: NSTableView) { self.table = table }

    func start() {
        guard !isStarted, let clip = table.enclosingScrollView?.contentView else { return }
        isStarted = true
        table.addTrackingArea(NSTrackingArea(
            rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
            owner: self))
        // Rows slide away under a resting pointer; lighting each would flicker.
        clip.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(
            self, selector: #selector(clear), name: NSView.boundsDidChangeNotification, object: clip)
    }

    @objc func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }
    @objc func mouseExited(with event: NSEvent) { clear() }

    @objc func mouseMoved(with event: NSEvent) {
        let row = table.row(at: table.convert(event.locationInWindow, from: nil))
        let view = row < 0 ? nil : table.rowView(atRow: row, makeIfNecessary: false) as? FileRowView
        guard view !== lit else { return }
        clear()
        view?.isHovered = true
        lit = view
    }

    @objc private func clear() {
        lit?.isHovered = false
        lit = nil
    }
}

class FileRowView: MarkedRowView {
    static let identifier = NSUserInterfaceItemIdentifier("FileRow")

    var isHovered = false { didSet { if isHovered != oldValue { needsDisplay = true } } }

    static func make(in table: NSTableView) -> FileRowView {
        if let row = table.makeView(withIdentifier: identifier, owner: nil) as? FileRowView { return row }
        let row = FileRowView()
        row.identifier = identifier
        return row
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        isHovered = false
    }

    override func drawBackground(in dirtyRect: NSRect) {
        super.drawBackground(in: dirtyRect)
        let look = Style.look
        guard look.isSystem else { return drawBackground(look) }
        guard isHovered, !isSelected else { return }
        Style.hover.setFill()
        // The inset table style leaves this much on either side of its selection.
        NSBezierPath(roundedRect: bounds.insetBy(dx: 10, dy: 0), xRadius: Style.corner, yRadius: Style.corner).fill()
    }

    private func drawBackground(_ look: Look) {
        if let stripe = look.stripe, Int(frame.minY / max(frame.height, 1)) % 2 == 1 {
            stripe.setFill()
            bounds.fill(using: .sourceOver)
        }
        if look.theme.list.hasLines {
            look.line.setFill()
            NSRect(x: bounds.minX, y: bounds.maxY - 1, width: bounds.width, height: 1).fill(using: .sourceOver)
        }
        if isHovered, !isSelected { look.theme.list.mark.draw(in: bounds, gap: look.theme.list.gap, fill: look.hover, mark: nil) }
    }

    /// Stripes belong to places, not to files: a row that moves changes its own.
    override func setFrameOrigin(_ origin: NSPoint) {
        super.setFrameOrigin(origin)
        if Style.look.stripe != nil { needsDisplay = true }
    }
}

extension NSTableView {
    /// Rows, spacing and surfaces of the theme, for a table of files.
    func dress() {
        let look = Found.Style.look // Tables have a Style of their own.
        rowHeight = Preferences.rowHeight
        backgroundColor = look.isSystem ? .controlBackgroundColor : .clear
        intercellSpacing.height = look.theme.list.gap
        enclosingScrollView?.drawsBackground = look.isSystem
    }
}
