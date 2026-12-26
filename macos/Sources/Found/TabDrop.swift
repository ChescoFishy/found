import AppKit

/// Lets files be dropped on a tab, as if on the folder it shows. Resting on it
/// for a moment brings the tab to the front, to go further in.
///
/// AppKit offers no way to a tab's button but puts the tab's accessory view
/// inside it, so an empty one shows the way. If that ever changes, tabs only
/// stop taking files.
final class TabDrop: NSView, NSSpringLoadingDestination {
    private weak var controller: BrowserWindowController?
    private var isTarget = false { didSet { needsDisplay = true } }

    static func attach(to controller: BrowserWindowController) {
        controller.window?.tab.accessoryView = Guide(to: TabDrop(controller))
    }

    private init(_ controller: BrowserWindowController) {
        self.controller = controller
        super.init(frame: .zero)
        autoresizingMask = [.width, .height]
        setAccessibilityElement(false)
        registerForDraggedTypes([.fileURL])
    }

    required init?(coder: NSCoder) { fatalError() }

    /// Clicks are for the tab underneath; drags don't ask this.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard isTarget else { return }
        NSColor.controlAccentColor.withAlphaComponent(0.35).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: bounds.height / 2, yRadius: bounds.height / 2).fill()
    }

    @objc private func middleClick() { controller?.window?.performClose(nil) }

    // MARK: Dropping

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        guard let pane = controller?.activePane else { return [] }
        let operation = FileViewController.operation(for: sender, onto: pane.folder)
        isTarget = !operation.isEmpty
        if isTarget { Motion.tap() }
        return operation
    }

    override func draggingExited(_ sender: NSDraggingInfo?) { isTarget = false }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        isTarget = false
        guard let pane = controller?.activePane else { return false }
        let operation = FileViewController.operation(for: sender, onto: pane.folder)
        guard !operation.isEmpty else { return false }
        let paths = FileViewController.paths(on: sender.draggingPasteboard)
        // Let the drag animation finish before a question might appear.
        DispatchQueue.main.async { pane.receive(paths, in: pane.folder, move: operation == .move) }
        return true
    }

    // MARK: Resting on it

    func springLoadingEntered(_ draggingInfo: NSDraggingInfo) -> NSSpringLoadingOptions { .enabled }
    func springLoadingHighlightChanged(_ draggingInfo: NSDraggingInfo) {}
    func springLoadingActivated(_ activated: Bool, draggingInfo: NSDraggingInfo) {
        if activated, let window = controller?.window { window.tabGroup?.selectedWindow = window }
    }

    private final class Guide: NSView {
        private let target: TabDrop

        init(to target: TabDrop) {
            self.target = target
            super.init(frame: .zero)
            widthAnchor.constraint(equalToConstant: 0).isActive = true
            heightAnchor.constraint(equalToConstant: 0).isActive = true
        }

        required init?(coder: NSCoder) { fatalError() }

        /// The button is made again whenever tabs come, go or move.
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard window != nil,
                  let button = sequence(first: self as NSView, next: \.superview)
                      .first(where: { $0.className.hasSuffix("TabButton") }),
                  target.superview !== button else { return }
            target.frame = button.bounds
            button.addSubview(target)
            let click = NSClickGestureRecognizer(target: target, action: #selector(middleClick))
            click.buttonMask = 1 << 2
            button.addGestureRecognizer(click)
        }
    }
}
