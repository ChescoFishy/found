import AppKit

/// The Settings window: one tab per `SettingsPage`, in the toolbar as in
/// Apple's own apps.
final class SettingsWindowController: NSWindowController, NSWindowDelegate {
    static let shared = SettingsWindowController()

    private init() {
        let window = NSWindow(contentViewController: SettingsTabs())
        window.styleMask = [.titled, .closable]
        window.toolbarStyle = .preference
        window.tabbingMode = .disallowed
        window.isReleasedWhenClosed = false
        super.init(window: window)
        window.delegate = self
        window.center()
        window.setFrameAutosaveName("Settings")
    }

    required init?(coder: NSCoder) { fatalError() }

    func show() { window?.makeKeyAndOrderFront(nil) }

    /// Forgetting settings can be undone right here.
    func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? { FileOperations.shared.undoManager }
}

private final class SettingsTabs: NSTabViewController {
    private static let lastPageKey = "settingsPage"

    init() {
        super.init(nibName: nil, bundle: nil)
        tabStyle = .toolbar
        transitionOptions = []
        for page in SettingsPage.all {
            let item = NSTabViewItem(viewController: PageController(page))
            item.label = page.title
            item.identifier = page.symbol
            item.image = NSImage(systemSymbolName: page.symbol, accessibilityDescription: page.title)
            addTabViewItem(item)
        }
        let last = UserDefaults.standard.integer(forKey: SettingsTabs.lastPageKey)
        if tabViewItems.indices.contains(last) { selectedTabViewItemIndex = last }
    }

    required init?(coder: NSCoder) { fatalError() }

    override func viewWillAppear() {
        super.viewWillAppear()
        fitWindow(animated: false)
    }

    override func tabView(_ tabView: NSTabView, didSelect item: NSTabViewItem?) {
        super.tabView(tabView, didSelect: item)
        UserDefaults.standard.set(selectedTabViewItemIndex, forKey: SettingsTabs.lastPageKey)
        fitWindow(animated: !Motion.isReduced)
    }

    /// Every page is as tall as it needs to be; the title stays where it is.
    private func fitWindow(animated: Bool) {
        guard tabViewItems.indices.contains(selectedTabViewItemIndex), let window = view.window,
              let page = tabViewItems[selectedTabViewItemIndex].viewController else { return }
        var frame = window.frameRect(forContentRect: NSRect(origin: .zero, size: page.view.fittingSize))
        frame.origin = NSPoint(x: window.frame.minX, y: window.frame.maxY - frame.height)
        window.setFrame(frame, display: true, animate: animated && window.isVisible)
    }

    private final class PageController: NSViewController {
        private let page: SettingsPage

        init(_ page: SettingsPage) {
            self.page = page
            super.init(nibName: nil, bundle: nil)
            // The window takes its title from here.
            title = page.title
        }

        required init?(coder: NSCoder) { fatalError() }

        override func loadView() {
            let form = SettingsForm()
            page.build(form)
            view = NSView()
            view.addSubview(form)
            NSLayoutConstraint.activate([
                view.widthAnchor.constraint(equalToConstant: 560),
                form.centerXAnchor.constraint(equalTo: view.centerXAnchor),
                form.topAnchor.constraint(equalTo: view.topAnchor, constant: 22),
                form.bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -26),
            ])
        }
    }
}
